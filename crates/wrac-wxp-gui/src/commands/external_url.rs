use std::process::Command;

use serde_json::json;
use wxp::WxpCommandHandler;

pub fn register_external_url_commands(command_handler: &WxpCommandHandler) {
    command_handler.register_sync("open_external_url", |ctx| {
        let url = ctx
            .arg::<String>("url")
            .map_err(|error| error.to_string())?;
        open_external_url(&url)?;
        Ok::<_, String>(json!({ "ok": true }))
    });
}

fn validate_external_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://")
        || url
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err("unsupported external url".to_string());
    }
    Ok(())
}

fn open_external_url(url: &str) -> Result<(), String> {
    validate_external_url(url)?;
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|error| format!("failed to open url: {error}"))?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map_err(|error| format!("failed to open url: {error}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Err("opening external urls is unsupported on this platform".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::validate_external_url;

    #[test]
    fn allows_https_urls_and_rejects_other_schemes_or_control_chars() {
        assert!(validate_external_url("https://philtz.com/products/roomy#manual").is_ok());
        assert!(validate_external_url("http://philtz.com").is_err());
        assert!(validate_external_url("file:///etc/passwd").is_err());
        assert!(validate_external_url("https://philtz.com/foo bar").is_err());
        assert!(validate_external_url("https://philtz.com/\n").is_err());
    }
}
