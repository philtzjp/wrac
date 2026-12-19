/// Plugins that the license server knows about.
///
/// The server's `plugin_id` is mapped explicitly instead of being derived from the
/// CLAP descriptor ID (`com.philtz.<name>`). Descriptor IDs are host-recall identity and
/// must never change; license IDs are a server contract. Keeping the two separate means
/// neither can silently change the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LicensedPlugin {
    Koetakt,
    Numsec,
    Roomy,
    Shaperd,
    Singrain,
    Unproxi,
}
