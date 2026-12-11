use std::ffi::{CStr, c_void};

/// CLAP extensions the adapter does not model, such as ARA's `org.ara-audio.ara.pluginextension/2`.
///
/// The product returns a pointer to its own C struct of callbacks, or null when it does not
/// implement `id`. `plugin` is this instance's `clap_plugin` pointer, which those callbacks
/// receive back, so the product can route them to its instance.
pub trait PluginRawExtensions: Send + Sync + 'static {
    /// Called from CLAP `plugin.get_extension` for ids the adapter does not know. `[thread-safe]`
    fn extension(&self, plugin: *const c_void, id: &CStr) -> *const c_void;
}
