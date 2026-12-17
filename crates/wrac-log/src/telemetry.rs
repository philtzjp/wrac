use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Duration;

use sentry::integrations::tracing::{BreadcrumbLayer, ErrorLayer, LogLayer, SpanLayer};
use sentry::protocol::{Context, Event, Value};
use tracing::Level;
use tracing_subscriber::Layer;
use tracing_subscriber::filter::filter_fn;

use crate::subscriber::{BoxedLayer, ServiceIdentity};

const AUDIO_METRICS_INTERVAL: Duration = Duration::from_secs(10);
const FLUSH_TIMEOUT: Duration = Duration::from_secs(5);
const TELEMETRY_EXCLUDED_TARGETS: &[&str] = &["wry", "sentry", "ureq", "rustls"];
const SENSITIVE_KEY_PATTERNS: &[&str] = &[
    "license",
    "token",
    "secret",
    "password",
    "authorization",
    "api_key",
    "cookie",
];
const REDACTED_VALUE: &str = "[Filtered]";

const COMPILE_TIME_SENTRY_DSN: Option<&str> = option_env!("WRAC_SENTRY_DSN");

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
    let runtime_dsn = std::env::var("WRAC_SENTRY_DSN").ok();
    layers_with_config(
        identity,
        telemetry_disabled_by_environment(),
        COMPILE_TIME_SENTRY_DSN,
        runtime_dsn.as_deref(),
    )
}

fn layers_with_config(
    identity: ServiceIdentity<'_>,
    disabled: bool,
    compile_time_dsn: Option<&str>,
    runtime_dsn: Option<&str>,
) -> Vec<BoxedLayer> {
    if disabled {
        eprintln!("[wrac_log] Sentry is disabled by WRAC_TELEMETRY_DISABLED");
        return Vec::new();
    }
    let dsn = match resolve_dsn(compile_time_dsn, runtime_dsn) {
        Ok(Some(dsn)) => dsn,
        Ok(None) => {
            eprintln!("[wrac_log] Sentry is disabled because WRAC_SENTRY_DSN is not configured");
            return Vec::new();
        }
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

    sentry_layers()
}

fn resolve_dsn(
    compile_time_dsn: Option<&str>,
    runtime_dsn: Option<&str>,
) -> Result<Option<sentry::types::Dsn>, sentry::types::ParseDsnError> {
    let Some(raw) = runtime_dsn.or(compile_time_dsn) else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed.parse::<sentry::types::Dsn>().map(Some)
}

fn sentry_layers() -> Vec<BoxedLayer> {
    vec![
        SpanLayer::new()
            .with_filter(filter_fn(|metadata| {
                metadata.is_span() && is_plugin_target(metadata) && *metadata.level() <= Level::INFO
            }))
            .boxed(),
        LogLayer::new()
            .with_filter(filter_fn(|metadata| {
                metadata.is_event()
                    && is_plugin_target(metadata)
                    && *metadata.level() <= SENTRY_LOG_LEVEL
            }))
            .boxed(),
        BreadcrumbLayer::new()
            .with_filter(filter_fn(|metadata| {
                metadata.is_event()
                    && is_plugin_target(metadata)
                    && matches!(*metadata.level(), Level::WARN | Level::INFO)
            }))
            .boxed(),
        ErrorLayer::new()
            .with_filter(filter_fn(|metadata| {
                metadata.is_event()
                    && is_plugin_target(metadata)
                    && *metadata.level() == Level::ERROR
            }))
            .boxed(),
    ]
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
    options.before_send = Some(std::sync::Arc::new(|event| Some(scrub_event(event))));
    options
}

fn scrub_event(mut event: Event<'static>) -> Event<'static> {
    event.server_name = None;
    event.user = None;

    for (key, value) in &mut event.tags {
        if is_sensitive_key(key) {
            *value = REDACTED_VALUE.to_string();
        }
    }

    scrub_value_map(&mut event.extra);

    for context in event.contexts.values_mut() {
        if let Context::Other(map) = context {
            scrub_value_map(map);
        }
    }

    event
}

fn scrub_value_map(map: &mut BTreeMap<String, Value>) {
    for (key, value) in map.iter_mut() {
        if is_sensitive_key(key) {
            *value = Value::String(REDACTED_VALUE.to_string());
        } else {
            scrub_nested_value(value);
        }
    }
}

fn scrub_nested_value(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, entry) in map.iter_mut() {
                if is_sensitive_key(key) {
                    *entry = Value::String(REDACTED_VALUE.to_string());
                } else {
                    scrub_nested_value(entry);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                scrub_nested_value(item);
            }
        }
        _ => {}
    }
}

fn is_sensitive_key(key: &str) -> bool {
    let normalized = key.to_ascii_lowercase().replace('-', "_");
    SENSITIVE_KEY_PATTERNS
        .iter()
        .any(|pattern| normalized.contains(pattern))
}

fn is_plugin_target(metadata: &tracing::Metadata<'_>) -> bool {
    is_plugin_target_name(metadata.target())
}

fn is_plugin_target_name(target: &str) -> bool {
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
        .map(|value| is_disabled_flag(&value))
        .unwrap_or(false)
}

fn is_disabled_flag(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.eq_ignore_ascii_case("true") || trimmed == "1"
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_DSN: &str = "https://public@example.ingest.sentry.io/1";

    #[test]
    fn resolve_dsn_fails_open_when_absent_empty_or_invalid() {
        assert_eq!(resolve_dsn(None, None).unwrap(), None);
        assert_eq!(resolve_dsn(Some(""), None).unwrap(), None);
        assert_eq!(resolve_dsn(Some("   "), None).unwrap(), None);
        assert_eq!(resolve_dsn(Some(SAMPLE_DSN), Some("  ")).unwrap(), None);
        assert!(resolve_dsn(Some("not-a-valid-dsn"), None).is_err());
        assert!(resolve_dsn(None, Some("not-a-valid-dsn")).is_err());
        assert!(resolve_dsn(Some(SAMPLE_DSN), None).unwrap().is_some());
        assert!(resolve_dsn(None, Some(SAMPLE_DSN)).unwrap().is_some());
    }

    #[test]
    fn layers_with_config_returns_empty_when_disabled_or_missing_dsn() {
        let identity = ServiceIdentity {
            vendor: "Philtz",
            app_name: "TestPlugin",
            version: Some("0.1.0"),
        };

        assert!(layers_with_config(identity, true, Some(SAMPLE_DSN), None).is_empty());
        assert!(layers_with_config(identity, false, None, None).is_empty());
        assert!(layers_with_config(identity, false, Some("   "), None).is_empty());
        assert!(layers_with_config(identity, false, Some("invalid-dsn"), None).is_empty());
    }

    #[test]
    fn scrub_event_clears_server_name_user_and_sensitive_keys() {
        let mut event = Event::new();
        event.server_name = Some(Cow::Borrowed("studio-macbook.local"));
        event.user = Some(sentry::protocol::User {
            id: Some("user-1".to_string()),
            email: Some("user@example.com".to_string()),
            ..Default::default()
        });
        event.tags.insert("plugin".to_string(), "Roomy".to_string());
        event
            .tags
            .insert("license_key".to_string(), "LIC-12345".to_string());
        event
            .tags
            .insert("X-API-Key".to_string(), "key-abc".to_string());
        event
            .tags
            .insert("authorization".to_string(), "Bearer xyz".to_string());

        event
            .extra
            .insert("safe".to_string(), Value::String("ok".to_string()));
        event
            .extra
            .insert("access_token".to_string(), Value::String("tok".to_string()));
        event.extra.insert(
            "client_secret".to_string(),
            Value::String("sec".to_string()),
        );
        event
            .extra
            .insert("password".to_string(), Value::String("pw".to_string()));
        event
            .extra
            .insert("set-cookie".to_string(), Value::String("sid=1".to_string()));
        let mut nested = sentry::protocol::value::Map::new();
        nested.insert(
            "license".to_string(),
            Value::String("nested-lic".to_string()),
        );
        nested.insert("version".to_string(), Value::String("1.0.0".to_string()));
        event
            .extra
            .insert("payload".to_string(), Value::Object(nested));

        let mut ctx_map = BTreeMap::new();
        ctx_map.insert(
            "api_key".to_string(),
            Value::String("ctx-secret".to_string()),
        );
        ctx_map.insert("stage".to_string(), Value::String("init".to_string()));
        event
            .contexts
            .insert("Rust Tracing Fields".to_string(), Context::Other(ctx_map));

        let scrubbed = scrub_event(event);

        assert_eq!(scrubbed.server_name, None);
        assert_eq!(scrubbed.user, None);
        assert_eq!(
            scrubbed.tags.get("plugin").map(String::as_str),
            Some("Roomy")
        );
        assert_eq!(
            scrubbed.tags.get("license_key").map(String::as_str),
            Some(REDACTED_VALUE)
        );
        assert_eq!(
            scrubbed.tags.get("X-API-Key").map(String::as_str),
            Some(REDACTED_VALUE)
        );
        assert_eq!(
            scrubbed.tags.get("authorization").map(String::as_str),
            Some(REDACTED_VALUE)
        );
        assert_eq!(
            scrubbed.extra.get("safe"),
            Some(&Value::String("ok".to_string()))
        );
        assert_eq!(
            scrubbed.extra.get("access_token"),
            Some(&Value::String(REDACTED_VALUE.to_string()))
        );
        assert_eq!(
            scrubbed.extra.get("client_secret"),
            Some(&Value::String(REDACTED_VALUE.to_string()))
        );
        assert_eq!(
            scrubbed.extra.get("password"),
            Some(&Value::String(REDACTED_VALUE.to_string()))
        );
        assert_eq!(
            scrubbed.extra.get("set-cookie"),
            Some(&Value::String(REDACTED_VALUE.to_string()))
        );
        let Some(Value::Object(nested_after)) = scrubbed.extra.get("payload") else {
            panic!("expected nested object");
        };
        assert_eq!(
            nested_after.get("license"),
            Some(&Value::String(REDACTED_VALUE.to_string()))
        );
        assert_eq!(
            nested_after.get("version"),
            Some(&Value::String("1.0.0".to_string()))
        );
        let Some(Context::Other(ctx_after)) = scrubbed.contexts.get("Rust Tracing Fields") else {
            panic!("expected custom context");
        };
        assert_eq!(
            ctx_after.get("api_key"),
            Some(&Value::String(REDACTED_VALUE.to_string()))
        );
        assert_eq!(
            ctx_after.get("stage"),
            Some(&Value::String("init".to_string()))
        );
    }

    #[test]
    fn target_filter_excludes_transport_and_webview_crates() {
        assert!(!is_plugin_target_name("wry"));
        assert!(!is_plugin_target_name("wry::webview"));
        assert!(!is_plugin_target_name("sentry"));
        assert!(!is_plugin_target_name("sentry::transport"));
        assert!(!is_plugin_target_name("ureq::stream"));
        assert!(!is_plugin_target_name("rustls::client"));
        assert!(is_plugin_target_name("wrac_clap_adapter::abi"));
        assert!(is_plugin_target_name("roomy::audio"));
    }

    #[test]
    fn disabled_flag_recognizes_truthy_values() {
        assert!(is_disabled_flag("1"));
        assert!(is_disabled_flag("true"));
        assert!(is_disabled_flag(" TRUE "));
        assert!(!is_disabled_flag("0"));
        assert!(!is_disabled_flag("false"));
        assert!(!is_disabled_flag(""));
    }
}
