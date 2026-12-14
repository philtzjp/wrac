use std::fmt;
use std::sync::OnceLock;
use std::time::Duration;

use opentelemetry::KeyValue;
use opentelemetry::metrics::{ObservableCounter, ObservableGauge};
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge;
use opentelemetry_otlp::{ExporterBuildError, LogExporter, MetricExporter, SpanExporter};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::logs::SdkLoggerProvider;
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider};
use opentelemetry_sdk::trace::SdkTracerProvider;
use tracing_subscriber::Layer;

use crate::subscriber::{BoxedLayer, ServiceIdentity, env_filter};

const METRIC_EXPORT_INTERVAL: Duration = Duration::from_secs(5);
const DEFAULT_OTLP_ENDPOINT: &str = "http://localhost:4318";
const TELEMETRY_INTERNAL_TARGETS: &[&str] = &[
    "opentelemetry",
    "opentelemetry_sdk",
    "opentelemetry_otlp",
    "opentelemetry_http",
    "opentelemetry_appender_tracing",
    "tracing_opentelemetry",
    "reqwest",
    "hyper",
    "hyper_util",
    "h2",
    "tower",
];

static PROVIDERS: OnceLock<TelemetryProviders> = OnceLock::new();

struct TelemetryProviders {
    tracer_provider: SdkTracerProvider,
    logger_provider: SdkLoggerProvider,
    meter_provider: SdkMeterProvider,
    _audio_instruments: AudioInstruments,
}

struct AudioInstruments {
    _calls: ObservableCounter<u64>,
    _frames: ObservableCounter<u64>,
    _busy_time: ObservableCounter<f64>,
    _peak_load: ObservableGauge<f64>,
}

#[derive(Debug)]
pub(crate) enum TelemetryError {
    Exporter(ExporterBuildError),
}

impl fmt::Display for TelemetryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exporter(error) => write!(formatter, "failed to build an OTLP exporter: {error}"),
        }
    }
}

impl From<ExporterBuildError> for TelemetryError {
    fn from(error: ExporterBuildError) -> Self {
        Self::Exporter(error)
    }
}

pub(crate) fn layers(filter_directives: &str, identity: ServiceIdentity<'_>) -> Vec<BoxedLayer> {
    if telemetry_disabled_by_environment() {
        eprintln!("[wrac_log] OpenTelemetry export is disabled by OTEL_SDK_DISABLED");
        return Vec::new();
    }
    let providers = match build_providers(identity) {
        Ok(providers) => PROVIDERS.get_or_init(|| providers),
        Err(error) => {
            eprintln!("[wrac_log] OpenTelemetry export is unavailable: {error}");
            return Vec::new();
        }
    };
    opentelemetry::global::set_tracer_provider(providers.tracer_provider.clone());
    opentelemetry::global::set_meter_provider(providers.meter_provider.clone());
    crate::audio_metrics::enable_audio_metrics();
    eprintln!(
        "[wrac_log] OpenTelemetry export endpoint={}",
        otlp_endpoint()
    );

    let tracer = providers
        .tracer_provider
        .tracer(identity.app_name.to_string());
    vec![
        tracing_opentelemetry::layer()
            .with_tracer(tracer)
            .with_filter(telemetry_filter(filter_directives))
            .boxed(),
        OpenTelemetryTracingBridge::new(&providers.logger_provider)
            .with_filter(telemetry_filter(filter_directives))
            .boxed(),
    ]
}

pub(crate) fn flush() {
    let Some(providers) = PROVIDERS.get() else {
        return;
    };
    if let Err(error) = providers.tracer_provider.force_flush() {
        eprintln!("[wrac_log] failed to flush spans: {error}");
    }
    if let Err(error) = providers.logger_provider.force_flush() {
        eprintln!("[wrac_log] failed to flush logs: {error}");
    }
    if let Err(error) = providers.meter_provider.force_flush() {
        eprintln!("[wrac_log] failed to flush metrics: {error}");
    }
}

fn build_providers(identity: ServiceIdentity<'_>) -> Result<TelemetryProviders, TelemetryError> {
    let resource = service_resource(identity);

    let tracer_provider = SdkTracerProvider::builder()
        .with_batch_exporter(SpanExporter::builder().with_http().build()?)
        .with_resource(resource.clone())
        .build();
    let logger_provider = SdkLoggerProvider::builder()
        .with_batch_exporter(LogExporter::builder().with_http().build()?)
        .with_resource(resource.clone())
        .build();
    let metric_reader = PeriodicReader::builder(MetricExporter::builder().with_http().build()?)
        .with_interval(METRIC_EXPORT_INTERVAL)
        .build();
    let meter_provider = SdkMeterProvider::builder()
        .with_reader(metric_reader)
        .with_resource(resource)
        .build();
    let audio_instruments = register_audio_instruments(&meter_provider);

    Ok(TelemetryProviders {
        tracer_provider,
        logger_provider,
        meter_provider,
        _audio_instruments: audio_instruments,
    })
}

fn register_audio_instruments(meter_provider: &SdkMeterProvider) -> AudioInstruments {
    use opentelemetry::metrics::MeterProvider as _;

    let meter = meter_provider.meter("wrac");
    AudioInstruments {
        _calls: meter
            .u64_observable_counter("wrac.audio.process.calls")
            .with_description("Number of audio process callbacks")
            .with_callback(|observer| {
                observer.observe(crate::audio_metrics::audio_process_totals().calls, &[]);
            })
            .build(),
        _frames: meter
            .u64_observable_counter("wrac.audio.process.frames")
            .with_description("Number of audio frames processed")
            .with_callback(|observer| {
                observer.observe(crate::audio_metrics::audio_process_totals().frames, &[]);
            })
            .build(),
        _busy_time: meter
            .f64_observable_counter("wrac.audio.process.busy_time")
            .with_unit("s")
            .with_description("Time spent inside audio process callbacks")
            .with_callback(|observer| {
                observer.observe(
                    crate::audio_metrics::audio_process_totals().busy_seconds,
                    &[],
                );
            })
            .build(),
        _peak_load: meter
            .f64_observable_gauge("wrac.audio.process.load.peak")
            .with_unit("1")
            .with_description(
                "Highest ratio of process time to block duration since the previous export",
            )
            .with_callback(|observer| {
                observer.observe(crate::audio_metrics::take_audio_process_peak_load(), &[]);
            })
            .build(),
    }
}

fn service_resource(identity: ServiceIdentity<'_>) -> Resource {
    let mut attributes = vec![
        KeyValue::new("service.namespace", identity.vendor.to_string()),
        KeyValue::new("process.pid", i64::from(std::process::id())),
    ];
    if let Some(version) = identity.version {
        attributes.push(KeyValue::new("service.version", version.to_string()));
    }
    if let Some(executable_name) = host_executable_name() {
        attributes.push(KeyValue::new("process.executable.name", executable_name));
    }
    Resource::builder()
        .with_service_name(identity.app_name.to_string())
        .with_attributes(attributes)
        .build()
}

fn host_executable_name() -> Option<String> {
    let executable = std::env::current_exe().ok()?;
    Some(executable.file_stem()?.to_string_lossy().into_owned())
}

fn telemetry_filter(filter_directives: &str) -> tracing_subscriber::EnvFilter {
    let mut directives = filter_directives.to_string();
    for target in TELEMETRY_INTERNAL_TARGETS {
        directives.push_str(&format!(",{target}=off"));
    }
    env_filter(&directives)
}

fn telemetry_disabled_by_environment() -> bool {
    std::env::var("OTEL_SDK_DISABLED")
        .map(|value| value.trim().eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

fn otlp_endpoint() -> String {
    std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT")
        .unwrap_or_else(|_| DEFAULT_OTLP_ENDPOINT.to_string())
}
