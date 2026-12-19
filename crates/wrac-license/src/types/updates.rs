use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::task::Waker;
use std::time::Instant;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginVersionEntry {
    pub latest_version: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PluginVersionsResponse {
    pub(crate) plugins: HashMap<String, PluginVersionEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StoredPluginVersionsCache {
    pub(crate) fetched_at: u64,
    pub(crate) plugins: HashMap<String, PluginVersionEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUpdateSnapshot {
    pub latest_version: Option<String>,
    pub update_url: Option<String>,
}

pub(crate) struct UpdateCacheState {
    pub(crate) cache: Option<StoredPluginVersionsCache>,
    pub(crate) refreshing: bool,
    pub(crate) last_attempt: Option<Instant>,
    pub(crate) wakers: Vec<Waker>,
}

pub struct PluginUpdateChecker {
    pub(crate) endpoint_url: String,
    pub(crate) cache_path: Option<PathBuf>,
    pub(crate) state: Mutex<UpdateCacheState>,
}

pub struct UpdateRefreshFuture {
    pub(crate) checker: Arc<PluginUpdateChecker>,
}
