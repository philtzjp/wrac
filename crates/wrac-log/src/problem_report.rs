use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::file_logger::{RecentLogFilesOptions, collect_recent_log_files, current_log_dir};

const SESSION_MARKER_FILE_NAME: &str = "session.marker";
const REPORT_MAX_LOG_FILES: usize = 5;
const REPORT_MAX_LOG_BYTES: u64 = 20 * 1024 * 1024;
const REPORT_SEND_TIMEOUT: Duration = Duration::from_secs(30);
const COMMENT_MAX_CHARS: usize = 4000;

static PREVIOUS_SESSION_ENDED_ABNORMALLY: OnceLock<bool> = OnceLock::new();
static SESSION_ACTIVE: AtomicBool = AtomicBool::new(false);

#[derive(Debug)]
pub enum ProblemReportError {
    TelemetryUnavailable,
    LogFilesUnavailable(std::io::Error),
    SendTimedOut,
}

impl fmt::Display for ProblemReportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TelemetryUnavailable => {
                write!(formatter, "problem reports cannot be sent from this build")
            }
            Self::LogFilesUnavailable(error) => {
                write!(formatter, "failed to read the log files: {error}")
            }
            Self::SendTimedOut => write!(formatter, "the report could not be sent in time"),
        }
    }
}

impl std::error::Error for ProblemReportError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProblemReportStatus {
    pub available: bool,
    pub previous_session_ended_abnormally: bool,
}

pub fn problem_report_status() -> ProblemReportStatus {
    ProblemReportStatus {
        available: crate::telemetry::is_enabled() && current_log_dir().is_some(),
        previous_session_ended_abnormally: previous_session_ended_abnormally(),
    }
}

pub fn previous_session_ended_abnormally() -> bool {
    PREVIOUS_SESSION_ENDED_ABNORMALLY
        .get()
        .copied()
        .unwrap_or(false)
}

pub fn begin_plugin_session() {
    let Some(marker_path) = session_marker_path() else {
        return;
    };
    PREVIOUS_SESSION_ENDED_ABNORMALLY.get_or_init(|| marker_path.exists());
    if SESSION_ACTIVE.swap(true, Ordering::AcqRel) {
        return;
    }
    if let Err(error) = std::fs::write(&marker_path, std::process::id().to_string()) {
        log::warn!(
            "failed to write the session marker {}: {error}",
            marker_path.display()
        );
    }
}

pub fn end_plugin_session() {
    if !SESSION_ACTIVE.swap(false, Ordering::AcqRel) {
        return;
    }
    let Some(marker_path) = session_marker_path() else {
        return;
    };
    if let Err(error) = std::fs::remove_file(&marker_path)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        log::warn!(
            "failed to remove the session marker {}: {error}",
            marker_path.display()
        );
    }
}

pub fn send_problem_report(comment: &str) -> Result<String, ProblemReportError> {
    if !crate::telemetry::is_enabled() {
        return Err(ProblemReportError::TelemetryUnavailable);
    }
    let log_files = collect_recent_log_files(RecentLogFilesOptions {
        max_files: REPORT_MAX_LOG_FILES,
        max_total_bytes: REPORT_MAX_LOG_BYTES,
    })
    .map_err(ProblemReportError::LogFilesUnavailable)?;
    let attachments = log_files
        .iter()
        .map(|path| log_attachment(path))
        .collect::<Result<Vec<_>, _>>()
        .map_err(ProblemReportError::LogFilesUnavailable)?;

    let comment = truncated_comment(comment);
    let previous_session_ended_abnormally = previous_session_ended_abnormally();
    let event_id = sentry::with_scope(
        |scope| {
            scope.set_tag("report", "user");
            scope.set_tag(
                "previous_session_ended_abnormally",
                previous_session_ended_abnormally.to_string(),
            );
            scope.set_extra("comment", comment.clone().into());
            for attachment in attachments {
                scope.add_attachment(attachment);
            }
        },
        || {
            let message = if comment.is_empty() {
                "Problem report".to_string()
            } else {
                format!("Problem report: {comment}")
            };
            sentry::capture_message(&message, sentry::Level::Info)
        },
    );

    if !crate::telemetry::flush(REPORT_SEND_TIMEOUT) {
        return Err(ProblemReportError::SendTimedOut);
    }
    log::info!("problem report sent event_id={event_id}");
    Ok(event_id.to_string())
}

fn log_attachment(path: &Path) -> std::io::Result<sentry::protocol::Attachment> {
    let buffer = std::fs::read(path)?;
    let filename = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "log.txt".to_string());
    Ok(sentry::protocol::Attachment {
        buffer,
        filename,
        content_type: Some("text/plain".to_string()),
        ..Default::default()
    })
}

fn truncated_comment(comment: &str) -> String {
    comment.trim().chars().take(COMMENT_MAX_CHARS).collect()
}

fn session_marker_path() -> Option<PathBuf> {
    Some(current_log_dir()?.join(SESSION_MARKER_FILE_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_comment_trims_and_limits_length() {
        assert_eq!(truncated_comment("  hello \n"), "hello");
        let long_comment = "a".repeat(COMMENT_MAX_CHARS + 10);
        assert_eq!(
            truncated_comment(&long_comment).chars().count(),
            COMMENT_MAX_CHARS
        );
    }
}
