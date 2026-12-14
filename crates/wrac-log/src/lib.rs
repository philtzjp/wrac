//! Logging utilities for WRAC plugins.
//!
//! Regular logs are written through the `log` facade. Realtime audio threads must use
//! the `rt*` macros, which write into a fixed-size global buffer drained later from a
//! non-realtime worker.

mod audio_metrics;
mod file_logger;
mod problem_report;
mod rt;
mod subscriber;
mod telemetry;

pub use audio_metrics::{
    AudioProcessTotals, audio_metrics_enabled, audio_process_totals, record_audio_process,
    take_audio_process_peak_load,
};
pub use file_logger::{
    DEFAULT_LOG_VENDOR, RecentLogFilesOptions, collect_recent_log_files, current_log_dir,
    current_log_file, init_impl, init_test, init_with_vendor_impl, init_with_version_impl,
};
pub use problem_report::{
    ProblemReportError, ProblemReportStatus, begin_plugin_session, end_plugin_session,
    previous_session_ended_abnormally, problem_report_status, send_problem_report,
};

/// Sends buffered errors, spans, logs, and metrics to Sentry.
pub fn flush_telemetry() {
    telemetry::flush_default();
}

/// Attaches a tag to every event sent to Sentry from this plugin binary.
pub fn set_telemetry_tag(key: &str, value: &str) {
    telemetry::set_tag(key, value);
}
#[doc(hidden)]
pub use rt::write_rt_log as __write_rt_log;
pub use rt::{RtDrainConfig, drain_rt_logs_once, init_rt_log_drain_once};

/// Initializes logging for a WRAC plugin.
///
/// This macro must be called from the plugin crate so `CARGO_MANIFEST_DIR` points at
/// the caller. In debug builds, the default log directory is resolved as
/// `{plugin_crate}/../.log`; calling the implementation function directly from this
/// crate would resolve that path relative to `wrac_log` instead.
///
/// Initialization is process-wide and idempotent. The first call wins.
///
/// Output destination priority:
/// 1. `WRAC_LOG_DIR`
/// 2. Debug builds: `{plugin_crate}/../.log`
/// 3. Release builds: the platform user log directory under `{vendor}/{app_name}`
///    (defaulting `vendor` to [`DEFAULT_LOG_VENDOR`] when the single-argument form is used)
/// 4. `stderr` when no file destination can be resolved
///
/// When writing to a file, the current session is written to
/// `{app_name} Latest.log`; any previous latest log is archived with a timestamp and
/// old archives are rotated.
#[macro_export]
macro_rules! init {
    ($app_name:expr) => {
        $crate::init_with_version_impl(
            option_env!("CARGO_MANIFEST_DIR"),
            option_env!("CARGO_PKG_VERSION"),
            $crate::DEFAULT_LOG_VENDOR,
            $app_name,
        )
    };
    ($vendor:expr, $app_name:expr) => {
        $crate::init_with_version_impl(
            option_env!("CARGO_MANIFEST_DIR"),
            option_env!("CARGO_PKG_VERSION"),
            $vendor,
            $app_name,
        )
    };
}

#[macro_export]
macro_rules! rttrace {
    (target: $target:expr, $($arg:tt)+) => {{
        $crate::__write_rt_log(log::Level::Trace, $target, format_args!($($arg)+));
    }};
    ($($arg:tt)+) => {{
        $crate::__write_rt_log(log::Level::Trace, module_path!(), format_args!($($arg)+));
    }};
}

#[macro_export]
macro_rules! rtdebug {
    (target: $target:expr, $($arg:tt)+) => {{
        $crate::__write_rt_log(log::Level::Debug, $target, format_args!($($arg)+));
    }};
    ($($arg:tt)+) => {{
        $crate::__write_rt_log(log::Level::Debug, module_path!(), format_args!($($arg)+));
    }};
}

#[macro_export]
macro_rules! rtinfo {
    (target: $target:expr, $($arg:tt)+) => {{
        $crate::__write_rt_log(log::Level::Info, $target, format_args!($($arg)+));
    }};
    ($($arg:tt)+) => {{
        $crate::__write_rt_log(log::Level::Info, module_path!(), format_args!($($arg)+));
    }};
}

#[macro_export]
macro_rules! rtwarn {
    (target: $target:expr, $($arg:tt)+) => {{
        $crate::__write_rt_log(log::Level::Warn, $target, format_args!($($arg)+));
    }};
    ($($arg:tt)+) => {{
        $crate::__write_rt_log(log::Level::Warn, module_path!(), format_args!($($arg)+));
    }};
}

#[macro_export]
macro_rules! rterror {
    (target: $target:expr, $($arg:tt)+) => {{
        $crate::__write_rt_log(log::Level::Error, $target, format_args!($($arg)+));
    }};
    ($($arg:tt)+) => {{
        $crate::__write_rt_log(log::Level::Error, module_path!(), format_args!($($arg)+));
    }};
}
