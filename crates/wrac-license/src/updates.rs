use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use directories::BaseDirs;

use crate::config::{
    UPDATE_CACHE_TTL_SECONDS, UPDATE_HTTP_TIMEOUT_SECONDS, UPDATE_RETRY_INTERVAL_SECONDS,
    plugin_versions_url,
};
use crate::types::{
    PluginUpdateChecker, PluginUpdateSnapshot, PluginVersionEntry, PluginVersionsResponse,
    StoredPluginVersionsCache, UpdateCacheState,
};

const VENDOR_DIRECTORY: &str = "Philtz";
const CACHE_FILE_NAME: &str = "plugin-versions.json";
const MAX_RESPONSE_BYTES: u64 = 64 * 1024;

static SHARED_CHECKER: OnceLock<Arc<PluginUpdateChecker>> = OnceLock::new();

fn now_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn update_cache_file_path() -> Option<PathBuf> {
    let base_directories = BaseDirs::new()?;
    Some(
        base_directories
            .config_local_dir()
            .join(VENDOR_DIRECTORY)
            .join(CACHE_FILE_NAME),
    )
}

fn load_cache(path: &Path) -> Option<StoredPluginVersionsCache> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        Err(error) => {
            log::debug!("could not read plugin version cache: {error}");
            return None;
        }
    };
    match serde_json::from_str::<StoredPluginVersionsCache>(&contents) {
        Ok(cache) => Some(cache),
        Err(error) => {
            log::debug!("ignoring corrupt plugin version cache: {error}");
            None
        }
    }
}

fn save_cache(path: &Path, cache: &StoredPluginVersionsCache) {
    let Some(directory) = path.parent() else {
        return;
    };
    if let Err(error) = fs::create_dir_all(directory) {
        log::debug!("could not create plugin version cache directory: {error}");
        return;
    }
    let Ok(contents) = serde_json::to_string_pretty(cache) else {
        return;
    };
    let temporary_path = path.with_extension("json.tmp");
    if let Err(error) = fs::write(&temporary_path, contents) {
        log::debug!("could not write temporary plugin version cache: {error}");
        return;
    }
    if let Err(error) = fs::rename(&temporary_path, path) {
        log::debug!("could not replace plugin version cache: {error}");
    }
}

fn is_cache_fresh(cache: &StoredPluginVersionsCache, now_unix: u64) -> bool {
    now_unix.saturating_sub(cache.fetched_at) < UPDATE_CACHE_TTL_SECONDS
}

fn should_refresh(state: &UpdateCacheState, now_unix: u64) -> bool {
    if state.refreshing {
        return false;
    }
    if state
        .cache
        .as_ref()
        .is_some_and(|cache| is_cache_fresh(cache, now_unix))
    {
        return false;
    }
    let retry_interval = Duration::from_secs(UPDATE_RETRY_INTERVAL_SECONDS);
    if state
        .last_attempt
        .is_some_and(|attempt| attempt.elapsed() < retry_interval)
    {
        return false;
    }
    true
}

fn normalize_entry(entry: PluginVersionEntry) -> Option<PluginVersionEntry> {
    let latest_version = entry.latest_version.trim().to_string();
    let url = entry.url.trim().to_string();
    if latest_version.is_empty() || url.is_empty() {
        return None;
    }
    Some(PluginVersionEntry {
        latest_version,
        url,
    })
}

fn parse_versions_response(body: &str) -> Option<HashMap<String, PluginVersionEntry>> {
    let parsed = serde_json::from_str::<PluginVersionsResponse>(body).ok()?;
    let plugins = parsed
        .plugins
        .into_iter()
        .filter_map(|(plugin_id, entry)| normalize_entry(entry).map(|clean| (plugin_id, clean)))
        .collect();
    Some(plugins)
}

fn fetch_versions(endpoint_url: &str) -> Option<HashMap<String, PluginVersionEntry>> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(UPDATE_HTTP_TIMEOUT_SECONDS)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut response = match agent
        .get(endpoint_url)
        .header("accept", "application/json")
        .call()
    {
        Ok(response) => response,
        Err(error) => {
            log::debug!("plugin version check failed: {error}");
            return None;
        }
    };
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        log::debug!("plugin version check returned status {status}");
        return None;
    }
    let body = match response
        .body_mut()
        .with_config()
        .limit(MAX_RESPONSE_BYTES)
        .read_to_string()
    {
        Ok(body) => body,
        Err(error) => {
            log::debug!("could not read plugin version response: {error}");
            return None;
        }
    };
    let parsed = parse_versions_response(&body);
    if parsed.is_none() {
        log::debug!("plugin version response could not be parsed");
    }
    parsed
}

impl PluginUpdateChecker {
    pub fn shared() -> Arc<Self> {
        SHARED_CHECKER
            .get_or_init(|| {
                Arc::new(Self::new(
                    plugin_versions_url().to_string(),
                    update_cache_file_path(),
                ))
            })
            .clone()
    }

    pub(crate) fn new(endpoint_url: String, cache_path: Option<PathBuf>) -> Self {
        let cache = cache_path.as_deref().and_then(load_cache);
        Self {
            endpoint_url,
            cache_path,
            state: Mutex::new(UpdateCacheState {
                cache,
                refreshing: false,
                last_attempt: None,
            }),
        }
    }

    pub fn lookup(self: &Arc<Self>, plugin_id: &str) -> Option<PluginVersionEntry> {
        self.refresh_if_due();
        lock(&self.state)
            .cache
            .as_ref()
            .and_then(|cache| cache.plugins.get(plugin_id).cloned())
    }

    pub fn snapshot(self: &Arc<Self>, plugin_id: &str) -> PluginUpdateSnapshot {
        match self.lookup(plugin_id) {
            Some(entry) => PluginUpdateSnapshot {
                latest_version: Some(entry.latest_version),
                update_url: Some(entry.url),
            },
            None => PluginUpdateSnapshot {
                latest_version: None,
                update_url: None,
            },
        }
    }

    pub fn refresh_if_due(self: &Arc<Self>) {
        let now_unix = now_unix_seconds();
        {
            let mut state = lock(&self.state);
            if !should_refresh(&state, now_unix) {
                return;
            }
            state.refreshing = true;
            state.last_attempt = Some(Instant::now());
        }

        let checker = self.clone();
        let spawned = std::thread::Builder::new()
            .name("wrac-update-check".to_string())
            .spawn(move || {
                checker.perform_refresh();
            });
        if let Err(error) = spawned {
            log::debug!("could not start plugin update check thread: {error}");
            lock(&self.state).refreshing = false;
        }
    }

    fn perform_refresh(&self) {
        let fetched = fetch_versions(&self.endpoint_url);
        let next_cache = fetched.map(|plugins| StoredPluginVersionsCache {
            fetched_at: now_unix_seconds(),
            plugins,
        });
        if let (Some(path), Some(cache)) = (self.cache_path.as_deref(), next_cache.as_ref()) {
            save_cache(path, cache);
        }
        let mut state = lock(&self.state);
        if let Some(cache) = next_cache {
            state.cache = Some(cache);
        }
        state.refreshing = false;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use super::{
        is_cache_fresh, load_cache, parse_versions_response, save_cache, should_refresh,
        update_cache_file_path,
    };
    use crate::config::{UPDATE_CACHE_TTL_SECONDS, UPDATE_RETRY_INTERVAL_SECONDS};
    use crate::types::{PluginVersionEntry, StoredPluginVersionsCache, UpdateCacheState};

    const NOW: u64 = 1_800_000_000;

    fn temporary_cache_path(test_name: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!(
                "wrac-update-cache-test-{}-{test_name}",
                std::process::id()
            ))
            .join("plugin-versions.json")
    }

    #[test]
    fn cache_path_lives_under_vendor_directory() {
        let path = update_cache_file_path().expect("config dir");
        assert!(path.ends_with("Philtz/plugin-versions.json"));
    }

    #[test]
    fn parses_valid_versions_payload_and_skips_blank_entries() {
        let body = r#"{
            "plugins": {
                "roomy": { "latestVersion": "0.13.3", "url": "https://philtz.com/products/pzde-00025" },
                "empty": { "latestVersion": "   ", "url": "https://philtz.com/products/pzde-00099" }
            }
        }"#;
        let parsed = parse_versions_response(body).expect("valid payload");
        assert_eq!(parsed.len(), 1);
        assert_eq!(
            parsed.get("roomy"),
            Some(&PluginVersionEntry {
                latest_version: "0.13.3".to_string(),
                url: "https://philtz.com/products/pzde-00025".to_string(),
            })
        );
        assert!(parse_versions_response("{not json").is_none());
    }

    #[test]
    fn round_trips_cache_file_and_ignores_corrupt_data() {
        let path = temporary_cache_path("round-trip");
        let _ = std::fs::remove_file(&path);
        assert!(load_cache(&path).is_none());

        let mut plugins = HashMap::new();
        plugins.insert(
            "shaperd".to_string(),
            PluginVersionEntry {
                latest_version: "1.2.0".to_string(),
                url: "https://philtz.com/products/pzde-00024".to_string(),
            },
        );
        let cache = StoredPluginVersionsCache {
            fetched_at: NOW,
            plugins,
        };
        save_cache(&path, &cache);
        assert_eq!(load_cache(&path), Some(cache));

        std::fs::write(&path, "{broken").expect("write corrupt");
        assert!(load_cache(&path).is_none());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn respects_twenty_four_hour_ttl_and_retry_interval() {
        let fresh_cache = StoredPluginVersionsCache {
            fetched_at: NOW - UPDATE_CACHE_TTL_SECONDS + 1,
            plugins: HashMap::new(),
        };
        assert!(is_cache_fresh(&fresh_cache, NOW));
        assert!(!should_refresh(
            &UpdateCacheState {
                cache: Some(fresh_cache),
                refreshing: false,
                last_attempt: None,
            },
            NOW
        ));

        let stale_cache = StoredPluginVersionsCache {
            fetched_at: NOW - UPDATE_CACHE_TTL_SECONDS,
            plugins: HashMap::new(),
        };
        assert!(!is_cache_fresh(&stale_cache, NOW));
        assert!(should_refresh(
            &UpdateCacheState {
                cache: Some(stale_cache.clone()),
                refreshing: false,
                last_attempt: None,
            },
            NOW
        ));
        assert!(!should_refresh(
            &UpdateCacheState {
                cache: Some(stale_cache.clone()),
                refreshing: false,
                last_attempt: Some(Instant::now()),
            },
            NOW
        ));
        assert!(should_refresh(
            &UpdateCacheState {
                cache: Some(stale_cache),
                refreshing: false,
                last_attempt: Instant::now()
                    .checked_sub(Duration::from_secs(UPDATE_RETRY_INTERVAL_SECONDS + 1)),
            },
            NOW
        ));
    }
}
