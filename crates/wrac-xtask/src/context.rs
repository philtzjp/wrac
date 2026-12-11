use std::path::PathBuf;

use cargo_metadata::MetadataCommand;

use crate::metadata::{PluginMetadata, PluginProductMetadata};
use crate::profile::BuildProfile;
use crate::targets::Platform;
use crate::{Result, XtaskConfig};

#[derive(Debug, Clone)]
pub(crate) struct PluginPackage {
    pub(crate) package_name: String,
    pub(crate) artifact_namespace: String,
    pub(crate) manifest_path: PathBuf,
    pub(crate) package_dir: PathBuf,
    pub(crate) plugin_root: PathBuf,
}

pub(crate) struct Context {
    pub(crate) root: PathBuf,
    pub(crate) package_name: String,
    pub(crate) package_dir: PathBuf,
    pub(crate) plugin_root: PathBuf,
    pub(crate) manifest_path: PathBuf,
    pub(crate) platform: Platform,
    pub(crate) target_dir: PathBuf,
    pub(crate) wrapper_dir: PathBuf,
    pub(crate) metadata: PluginMetadata,
    pub(crate) include_standalone_by_default: bool,
    pub(crate) macos_entitlements: Option<PathBuf>,
}

impl Context {
    pub(crate) fn new(config: &XtaskConfig, package_name: &str) -> Result<Self> {
        let package = find_package(config, package_name)?;
        // CARGO_TARGET_DIR may be redirected to a shared cache in workspaces or CI.
        // Using the same target root as cargo keeps post-build library detection consistent.
        let target_root = std::env::var_os("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| config.root.join("target"));
        // Each plugin owns its own Cargo and CMake output tree. Wrapper builds create
        // format-specific projects with fixed target names, so sharing one target/wrac
        // directory across plugins would make artifacts overwrite or cross-contaminate.
        let target_dir = target_root
            .join(&config.target_namespace)
            .join(&package.artifact_namespace);
        // CLAP_WRAPPER_DIR lets wrapper developers point xtask at another clap_wrapper_builder checkout.
        let wrapper_dir = std::env::var_os("CLAP_WRAPPER_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| config.wrapper_dir.clone());
        // Plugin identity is sourced from [package.metadata.wrac] in src-plugin/Cargo.toml.
        // Maintaining separate bundle names or wrapper arguments in xtask risks stale build artifacts on rename.
        let metadata = PluginMetadata::read(&package.manifest_path)?;

        Ok(Self {
            root: config.root.clone(),
            package_name: package.package_name,
            package_dir: package.package_dir,
            plugin_root: package.plugin_root,
            manifest_path: package.manifest_path,
            platform: Platform::detect()?,
            target_dir,
            wrapper_dir,
            metadata,
            include_standalone_by_default: config.include_standalone_by_default,
            macos_entitlements: config.macos_entitlements.clone(),
        })
    }

    pub(crate) fn gui_dir(&self) -> PathBuf {
        resolve_gui_dir(&self.package_dir, &self.plugin_root)
    }

    pub(crate) fn resolved_macos_entitlements(&self) -> Option<PathBuf> {
        resolve_macos_entitlements(&self.root, self.macos_entitlements.as_deref())
    }

    pub(crate) fn plugin_manifest(&self) -> PathBuf {
        self.manifest_path.clone()
    }

    pub(crate) fn cargo_profile_dir(&self, profile: BuildProfile) -> PathBuf {
        self.target_dir.join(profile.cargo_dir())
    }

    pub(crate) fn wrac_dir(&self) -> PathBuf {
        self.target_dir.join("wrac")
    }

    pub(crate) fn plugins_dir(&self, profile: BuildProfile) -> PathBuf {
        self.wrac_dir().join("plugins").join(profile.artifact_dir())
    }

    pub(crate) fn cmake_dir(&self, purpose: &str, profile: BuildProfile) -> PathBuf {
        // Keep the wrapper build directory short and stable.
        // The old hash-based path avoided Windows path length limits but changed between runs, which broke launch.json paths and made debugging harder.
        self.wrac_dir()
            .join("cmake")
            .join(format!("{purpose}-{}", profile.cmake_suffix()))
    }

    pub(crate) fn standalone_dir(&self, profile: BuildProfile) -> PathBuf {
        self.wrac_dir()
            .join("standalone")
            .join(profile.artifact_dir())
    }

    pub(crate) fn clap_bundle(&self, profile: BuildProfile) -> PathBuf {
        self.plugins_dir(profile)
            .join(self.metadata.clap_bundle_name())
    }

    pub(crate) fn vst3_bundle(&self, profile: BuildProfile) -> PathBuf {
        self.plugins_dir(profile)
            .join(self.metadata.vst3_bundle_name())
    }

    pub(crate) fn aax_bundle(&self, profile: BuildProfile) -> PathBuf {
        self.plugins_dir(profile)
            .join(self.metadata.aax_bundle_name())
    }

    pub(crate) fn au_bundles(&self, profile: BuildProfile) -> Vec<PathBuf> {
        vec![self.au_bundle(profile)]
    }

    pub(crate) fn au_bundle(&self, profile: BuildProfile) -> PathBuf {
        // AUv2 keeps multiple AudioComponents inside one component bundle.
        // The wrapper reads per-product type/subtype metadata from the CLAP
        // factory's AUv2 extension, so xtask tracks the artifact at bundle level.
        self.plugins_dir(profile)
            .join(self.metadata.au_bundle_name())
    }

    pub(crate) fn standalone_artifacts(&self, profile: BuildProfile) -> Vec<PathBuf> {
        self.metadata
            .plugins
            .iter()
            .map(|plugin| self.standalone_artifact_for(profile, plugin))
            .collect()
    }

    pub(crate) fn standalone_artifact_for(
        &self,
        profile: BuildProfile,
        plugin: &PluginProductMetadata,
    ) -> PathBuf {
        // Standalone app names are product metadata so multi-product templates
        // can expose distinct launchable artifacts without deriving names from
        // bundle-level metadata.
        let filename = match self.platform {
            Platform::Macos => format!("{}.app", plugin.standalone_name),
            Platform::Windows => format!("{}.exe", plugin.standalone_name),
            Platform::Linux => plugin.standalone_name.clone(),
        };
        self.standalone_dir(profile).join(filename)
    }

    pub(crate) fn dynamic_library(&self, profile: BuildProfile) -> PathBuf {
        self.cargo_profile_dir(profile).join(
            self.platform
                .dynamic_library_name(&self.metadata.package_name),
        )
    }
}

pub(crate) fn available_packages(config: &XtaskConfig) -> Result<Vec<PluginPackage>> {
    let metadata = MetadataCommand::new()
        .manifest_path(config.root.join("Cargo.toml"))
        .exec()?;

    let mut packages = Vec::new();
    for package in metadata.workspace_packages() {
        if package.metadata.get("wrac").is_none() {
            continue;
        }
        let manifest_path = package.manifest_path.clone().into_std_path_buf();
        let package_dir = manifest_path
            .parent()
            .ok_or_else(|| {
                format!(
                    "failed to derive package dir from manifest path: {}",
                    manifest_path.display()
                )
            })?
            .to_path_buf();
        let plugin_root = package_dir
            .parent()
            .ok_or_else(|| {
                format!(
                    "failed to derive plugin root from manifest path: {}",
                    manifest_path.display()
                )
            })?
            .to_path_buf();
        let artifact_namespace = plugin_root
            .file_name()
            .ok_or_else(|| {
                format!(
                    "failed to derive artifact namespace from plugin root: {}",
                    plugin_root.display()
                )
            })?
            .to_string_lossy()
            .into_owned();
        packages.push(PluginPackage {
            package_name: package.name.clone(),
            artifact_namespace,
            manifest_path,
            package_dir,
            plugin_root,
        });
    }
    packages.sort_by(|a, b| a.package_name.cmp(&b.package_name));
    Ok(packages)
}

fn find_package(config: &XtaskConfig, package_name: &str) -> Result<PluginPackage> {
    let packages = available_packages(config)?;
    for package in &packages {
        if package.package_name == package_name {
            return Ok(package.clone());
        }
    }
    let available = packages
        .iter()
        .map(|package| package.package_name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    if available.is_empty() {
        Err(format!("unknown WRAC plugin package: {package_name}").into())
    } else {
        Err(format!("unknown WRAC plugin package: {package_name}. Available: {available}").into())
    }
}

const DEFAULT_MACOS_ENTITLEMENTS_REL_PATH: &str = "tools/signing/macos-plugin.entitlements";

fn resolve_gui_dir(package_dir: &std::path::Path, plugin_root: &std::path::Path) -> PathBuf {
    let candidates = [
        plugin_root.join("gui"),
        package_dir.join("src-gui"),
        plugin_root.join("src-gui"),
    ];
    for candidate in candidates {
        if candidate.join("package.json").exists() {
            return candidate;
        }
    }
    // Some product repos keep the frontend package at the plugin root while
    // the Rust crate lives in src-plugin. Build that package so release
    // artifacts do not depend on checked-in dist files.
    plugin_root.to_path_buf()
}

fn resolve_macos_entitlements(
    root: &std::path::Path,
    configured: Option<&std::path::Path>,
) -> Option<PathBuf> {
    if let Some(path) = configured {
        return Some(path.to_path_buf());
    }
    let default_path = root.join(DEFAULT_MACOS_ENTITLEMENTS_REL_PATH);
    if default_path.is_file() {
        Some(default_path)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::tempdir;

    use super::*;

    #[test]
    fn xtask_config_new_sets_safe_defaults() {
        let config = XtaskConfig::new(PathBuf::from("/repo"), PathBuf::from("/repo/wrapper"));
        assert_eq!(config.root, PathBuf::from("/repo"));
        assert_eq!(config.wrapper_dir, PathBuf::from("/repo/wrapper"));
        assert_eq!(config.target_namespace, "wrac-plugins");
        assert!(!config.include_standalone_by_default);
        assert!(config.macos_entitlements.is_none());
    }

    #[test]
    fn resolve_gui_dir_supports_gui_and_src_gui_and_plugin_root_layouts() {
        let dir = tempdir().unwrap();
        let plugin_root = dir.path().join("apps/demo");
        let package_dir = plugin_root.join("plugin");
        fs::create_dir_all(&package_dir).unwrap();

        // Fallback to plugin_root when no nested gui/src-gui package.json exists.
        assert_eq!(resolve_gui_dir(&package_dir, &plugin_root), plugin_root);

        // plugin_root/src-gui layout.
        let root_src_gui = plugin_root.join("src-gui");
        fs::create_dir_all(&root_src_gui).unwrap();
        fs::write(root_src_gui.join("package.json"), "{}").unwrap();
        assert_eq!(resolve_gui_dir(&package_dir, &plugin_root), root_src_gui);

        // package_dir/src-gui takes precedence over plugin_root/src-gui.
        let pkg_src_gui = package_dir.join("src-gui");
        fs::create_dir_all(&pkg_src_gui).unwrap();
        fs::write(pkg_src_gui.join("package.json"), "{}").unwrap();
        assert_eq!(resolve_gui_dir(&package_dir, &plugin_root), pkg_src_gui);

        // plugin_root/gui layout takes precedence when present.
        let root_gui = plugin_root.join("gui");
        fs::create_dir_all(&root_gui).unwrap();
        fs::write(root_gui.join("package.json"), "{}").unwrap();
        assert_eq!(resolve_gui_dir(&package_dir, &plugin_root), root_gui);
    }

    #[test]
    fn resolve_macos_entitlements_prefers_configured_then_default_file() {
        let dir = tempdir().unwrap();
        assert_eq!(resolve_macos_entitlements(dir.path(), None), None);

        let default_file = dir.path().join(DEFAULT_MACOS_ENTITLEMENTS_REL_PATH);
        fs::create_dir_all(default_file.parent().unwrap()).unwrap();
        fs::write(&default_file, "<plist/>").unwrap();
        assert_eq!(
            resolve_macos_entitlements(dir.path(), None),
            Some(default_file)
        );

        let custom = dir.path().join("custom.entitlements");
        assert_eq!(
            resolve_macos_entitlements(dir.path(), Some(&custom)),
            Some(custom)
        );
    }
}
