/// Feature flags for experimental/beta features
#[derive(Debug, Clone)]
pub struct FeatureFlags {
    /// Enable metadata update APIs
    /// Set ENABLE_METADATA_UPDATE_APIS=true to enable
    pub metadata_update_apis: bool,
}

impl FeatureFlags {
    pub fn from_env() -> Self {
        Self {
            metadata_update_apis: std::env::var("ENABLE_METADATA_UPDATE_APIS")
                .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
                .unwrap_or(false),
        }
    }
}

impl Default for FeatureFlags {
    fn default() -> Self {
        Self {
            metadata_update_apis: false,
        }
    }
}
