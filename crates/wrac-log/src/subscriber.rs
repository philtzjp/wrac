use std::fs::File;
use std::io::Write;
use std::sync::Mutex;

use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer, Registry};

const EXPORT_TRANSPORT_TARGETS: &[&str] = &["reqwest", "hyper", "hyper_util", "h2", "tower"];

pub(crate) type BoxedLayer = Box<dyn Layer<Registry> + Send + Sync>;

#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(feature = "otel"), allow(dead_code))]
pub(crate) struct ServiceIdentity<'a> {
    pub(crate) vendor: &'a str,
    pub(crate) app_name: &'a str,
    pub(crate) version: Option<&'a str>,
}

#[cfg(debug_assertions)]
impl ServiceIdentity<'static> {
    pub(crate) const TEST: Self = Self {
        vendor: crate::DEFAULT_LOG_VENDOR,
        app_name: "wrac-test",
        version: None,
    };
}

pub(crate) struct LogWriter {
    file: Option<File>,
}

impl LogWriter {
    pub(crate) fn stderr_only() -> Self {
        Self { file: None }
    }

    pub(crate) fn file_and_stderr(file: File) -> Self {
        Self { file: Some(file) }
    }
}

impl Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        std::io::stderr().write_all(buf)?;
        if let Some(file) = &mut self.file {
            file.write_all(buf)?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        std::io::stderr().flush()?;
        if let Some(file) = &mut self.file {
            file.flush()?;
        }
        Ok(())
    }
}

pub(crate) fn install(writer: LogWriter, filter_directives: &str, identity: ServiceIdentity<'_>) {
    let file_layer = tracing_subscriber::fmt::layer()
        .with_ansi(false)
        .with_writer(Mutex::new(writer))
        .with_filter(env_filter(&file_filter_directives(filter_directives)))
        .boxed();

    let mut layers: Vec<BoxedLayer> = vec![file_layer];
    layers.extend(telemetry_layers(filter_directives, identity));

    if let Err(error) = Registry::default().with(layers).try_init() {
        eprintln!("[wrac_log] failed to install the tracing subscriber: {error}");
    }
}

fn file_filter_directives(filter_directives: &str) -> String {
    let mut directives = filter_directives.to_string();
    for target in EXPORT_TRANSPORT_TARGETS {
        directives.push_str(&format!(",{target}=warn"));
    }
    directives
}

pub(crate) fn env_filter(filter_directives: &str) -> EnvFilter {
    EnvFilter::builder().parse_lossy(filter_directives)
}

#[cfg(feature = "otel")]
fn telemetry_layers(filter_directives: &str, identity: ServiceIdentity<'_>) -> Vec<BoxedLayer> {
    crate::otel::layers(filter_directives, identity)
}

#[cfg(not(feature = "otel"))]
fn telemetry_layers(filter_directives: &str, identity: ServiceIdentity<'_>) -> Vec<BoxedLayer> {
    let _ = (filter_directives, identity);
    Vec::new()
}
