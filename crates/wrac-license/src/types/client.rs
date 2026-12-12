/// Blocking HTTP client for the license server. Call it only from worker threads.
pub(crate) struct LicenseServerClient {
    pub(crate) base_url: &'static str,
    pub(crate) agent: ureq::Agent,
}
