use std::borrow::Cow;
use std::sync::OnceLock;
use std::time::Duration;

use tracing::Level;
use tracing_subscriber::Layer;

use crate::subscriber::{BoxedLayer, ServiceIdentity};

const AUDIO_METRICS_INTERVAL: Duration = Duration::from_secs(10);
const FLUSH_TIMEOUT: Duration = Duration::from_secs(5);
const TELEMETRY_EXCLUDED_TARGETS: &[&str] = &["wry", "sentry", "ureq", "rustls"];

#[cfg(debug_assertions)]
const SENTRY_DSN: Option<&str> = option_env!("WRAC_SENTRY_DSN");
#[cfg(not(debug_assertions))]
const SENTRY_DSN: Option<&str> = Some(env!(
    "WRAC_SENTRY_DSN",
    "WRAC_SENTRY_DSN must be set for release builds"
));

#[cfg(debug_assertions)]
const ENVIRONMENT: &str = "development";
#[cfg(not(debug_assertions))]
const ENVIRONMENT: &str = "production";

#[cfg(debug_assertions)]
const TRACES_SAMPLE_RATE: f32 = 1.0;
#[cfg(not(debug_assertions))]
const TRACES_SAMPLE_RATE: f32 = 0.1;

#[cfg(debug_assertions)]
const SENTRY_LOG_LEVEL: Level = Level::INFO;
#[cfg(not(debug_assertions))]
const SENTRY_LOG_LEVEL: Level = Level::WARN;

static SENTRY_GUARD: OnceLock<sentry::ClientInitGuard> = OnceLock::new();
static AUDIO_METRICS_WORKER: OnceLock<()> = OnceLock::new();

pub(crate) fn layers(identity: ServiceIdentity<'_>) -> Vec<BoxedLayer> {
    if telemetry_disabled_by_environment() {
        eprintln!("[wrac_log] Sentry is disabled by WRAC_TELEMETRY_DISABLED");
        return Vec::new();
    }
    let Some(dsn) = SENTRY_DSN.filter(|dsn| !dsn.trim().is_empty()) else {
        eprintln!(
            "[wrac_log] Sentry is disabled because WRAC_SENTRY_DSN was not set at build time"
        );
        return Vec::new();
    };
    let dsn = match dsn.parse::<sentry::types::Dsn>() {
        Ok(dsn) => dsn,
        Err(error) => {
            eprintln!("[wrac_log] Sentry is disabled because WRAC_SENTRY_DSN is invalid: {error}");
            return Vec::new();
        }
    };

    let guard = SENTRY_GUARD.get_or_init(|| sentry::init(client_options(dsn, identity)));
    if !guard.is_enabled() {
        eprintln!("[wrac_log] Sentry client could not be enabled");
        return Vec::new();
    }
    sentry::configure_scope(|scope| {
        scope.set_tag("plugin", identity.app_name);
        scope.set_tag("vendor", identity.vendor);
        if let Some(executable_name) = host_executable_name() {
            scope.set_tag("host.executable", executable_name);
        }
    });
    crate::audio_metrics::enable_audio_metrics();
    start_audio_metrics_worker();
    eprintln!("[wrac_log] Sentry is enabled environment={ENVIRONMENT}");

    vec![sentry_layer()]
}

#[allow(deprecated)]
fn sentry_layer() -> BoxedLayer {
    sentry::integrations::tracing::layer()
        .event_filter(|metadata| {
            if !is_plugin_target(metadata) {
                return sentry::integrations::tracing::EventFilter::Ignore;
            }
            let level = *metadata.level();
            let mut filter = sentry::integrations::tracing::EventFilter::Ignore;
            if level <= SENTRY_LOG_LEVEL {
                filter |= sentry::integrations::tracing::EventFilter::Log;
            }
            if level == Level::ERROR {
                filter |= sentry::integrations::tracing::EventFilter::Event;
            } else if level <= Level::INFO {
                filter |= sentry::integrations::tracing::EventFilter::Breadcrumb;
            }
            filter
        })
        .span_filter(|metadata| is_plugin_target(metadata) && *metadata.level() <= Level::INFO)
        .boxed()
}

pub(crate) fn is_enabled() -> bool {
    SENTRY_GUARD.get().is_some_and(|guard| guard.is_enabled())
}

pub(crate) fn set_tag(key: &str, value: &str) {
    if is_enabled() {
        sentry::configure_scope(|scope| scope.set_tag(key, value));
    }
}

pub(crate) fn flush(timeout: Duration) -> bool {
    match SENTRY_GUARD.get() {
        Some(guard) => guard.flush(Some(timeout)),
        None => true,
    }
}

pub(crate) fn flush_default() {
    if !flush(FLUSH_TIMEOUT) {
        eprintln!("[wrac_log] Sentry did not finish sending within {FLUSH_TIMEOUT:?}");
    }
}

fn client_options(dsn: sentry::types::Dsn, identity: ServiceIdentity<'_>) -> sentry::ClientOptions {
    let release = identity
        .version
        .map(|version| Cow::Owned(format!("{}@{version}", identity.app_name)));
    let mut options = sentry::ClientOptions::default().traces_sample_rate(TRACES_SAMPLE_RATE);
    options.dsn = Some(dsn);
    options.release = release;
    options.environment = Some(Cow::Borrowed(ENVIRONMENT));
    options.send_default_pii = false;
    options.auto_session_tracking = false;
    options.before_send = Some(std::sync::Arc::new(|mut event| {
        event.server_name = None;
        Some(event)
    }));
    options
}

fn is_plugin_target(metadata: &tracing::Metadata<'_>) -> bool {
    let target = metadata.target();
    !TELEMETRY_EXCLUDED_TARGETS
        .iter()
        .any(|excluded| target == *excluded || target.starts_with(&format!("{excluded}::")))
}

fn start_audio_metrics_worker() {
    AUDIO_METRICS_WORKER.get_or_init(|| {
        let spawn_result = std::thread::Builder::new()
            .name("wrac-audio-metrics".to_string())
            .spawn(|| {
                let mut previous = crate::audio_metrics::audio_process_totals();
                loop {
                    std::thread::sleep(AUDIO_METRICS_INTERVAL);
                    let current = crate::audio_metrics::audio_process_totals();
                    let calls = current.calls.saturating_sub(previous.calls);
                    let peak_load = crate::audio_metrics::take_audio_process_peak_load();
                    if calls > 0 {
                        sentry::metrics::counter("wrac.audio.process.calls", calls as f64)
                            .capture();
                        sentry::metrics::counter(
                            "wrac.audio.process.frames",
                            current.frames.saturating_sub(previous.frames) as f64,
                        )
                        .capture();
                        sentry::metrics::distribution(
                            "wrac.audio.process.busy_time",
                            current.busy_seconds - previous.busy_seconds,
                        )
                        .unit("second")
                        .capture();
                        sentry::metrics::gauge("wrac.audio.process.load.peak", peak_load)
                            .unit("ratio")
                            .capture();
                    }
                    previous = current;
                }
            });
        if let Err(error) = spawn_result {
            eprintln!("[wrac_log] failed to start the audio metrics worker: {error}");
        }
    });
}

fn host_executable_name() -> Option<String> {
    let executable = std::env::current_exe().ok()?;
    Some(executable.file_stem()?.to_string_lossy().into_owned())
}

fn telemetry_disabled_by_environment() -> bool {
    std::env::var("WRAC_TELEMETRY_DISABLED")
        .map(|value| value.trim().eq_ignore_ascii_case("true") || value.trim() == "1")
        .unwrap_or(false)
}
