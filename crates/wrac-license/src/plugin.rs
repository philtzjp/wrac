use crate::types::LicensedPlugin;

impl LicensedPlugin {
    /// `plugin_id` sent to the license server and expected in tokens.
    pub fn license_id(self) -> &'static str {
        match self {
            Self::Koetakt => "koetakt",
            Self::Numsec => "numsec",
            Self::Roomy => "roomy",
            Self::Shaperd => "shaperd",
            Self::Singrain => "singrain",
            Self::Unproxi => "unproxi",
        }
    }

    /// `aud` claim the token must carry for this plugin.
    pub fn audience(self) -> String {
        format!("wrac:{}", self.license_id())
    }
}

#[cfg(test)]
mod tests {
    use super::LicensedPlugin;

    #[test]
    fn license_ids_match_the_server_contract() {
        assert_eq!(LicensedPlugin::Koetakt.license_id(), "koetakt");
        assert_eq!(LicensedPlugin::Koetakt.audience(), "wrac:koetakt");
        assert_eq!(LicensedPlugin::Numsec.license_id(), "numsec");
        assert_eq!(LicensedPlugin::Roomy.license_id(), "roomy");
        assert_eq!(LicensedPlugin::Shaperd.license_id(), "shaperd");
        assert_eq!(LicensedPlugin::Singrain.license_id(), "singrain");
        assert_eq!(LicensedPlugin::Singrain.audience(), "wrac:singrain");
        assert_eq!(LicensedPlugin::Unproxi.license_id(), "unproxi");
        assert_eq!(LicensedPlugin::Unproxi.audience(), "wrac:unproxi");
    }
}
