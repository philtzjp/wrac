use serde_json::json;
use wxp::WxpCommandHandler;

/// Registers the commands behind the shared "Report a problem" form.
///
/// `get_problem_report_status` tells the frontend whether reports can be sent and whether
/// the previous session ended while a plugin instance was still alive.
/// `send_problem_report` uploads the recent log files with the user's comment. The upload
/// runs on a worker thread so the GUI run loop stays responsive.
pub fn register_problem_report_commands(command_handler: &WxpCommandHandler) {
    command_handler.register_sync("get_problem_report_status", |_| {
        let status = wrac_log::problem_report_status();
        Ok::<_, String>(json!({
            "available": status.available,
            "previousSessionEndedAbnormally": status.previous_session_ended_abnormally,
        }))
    });

    command_handler.register_async("send_problem_report", |ctx| {
        let comment = ctx
            .arg::<String>("comment")
            .map_err(|error| error.to_string());
        async move {
            let comment = comment?;
            let (sender, receiver) = futures_channel::oneshot::channel();
            std::thread::Builder::new()
                .name("wrac-problem-report".to_string())
                .spawn(move || {
                    let _ = sender.send(wrac_log::send_problem_report(&comment));
                })
                .map_err(|error| format!("failed to start the report upload: {error}"))?;
            let result = receiver
                .await
                .map_err(|_| "the report upload stopped unexpectedly".to_string())?;
            result
                .map(|event_id| json!({ "eventId": event_id }))
                .map_err(|error| error.to_string())
        }
    });
}
