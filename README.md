# wrac

Shared Rust crates and build task tooling for WRAC-based audio plugins (CLAP, VST3, AUv2, AAX, Standalone, and wxp WebView GUIs).

## Crates

| Crate               | Description                                                                                               |
| ------------------- | --------------------------------------------------------------------------------------------------------- |
| `wrac-build`        | Build script helpers for bundling frontend `dist/` output into a ZIP for release embedding                |
| `wrac-clap-adapter` | Defensive CLAP adapter with VST3, AUv2, AAX, and raw extension / factory support                          |
| `wrac-host-context` | Host and wrapper-format detection for WRAC plugins                                                        |
| `wrac-log`          | File logger and lock-free realtime audio-thread ring buffer macros (`rtinfo!`, `rtwarn!`, etc.)           |
| `wrac-wxp-gui`      | `wxp` WebView GUI runtime, resize, native cursor, and clipboard bridge commands                           |
| `wrac-xtask`        | Reusable `xtask` library for building, packaging, installing, validating, signing, and notarizing plugins |

## Usage

Reference the crates from your workspace `Cargo.toml` using a Cargo git tag dependency:

```toml
[workspace.dependencies]
wrac-build = { git = "https://github.com/philtzjp/wrac.git", tag = "v0.1.0" }
wrac-clap-adapter = { git = "https://github.com/philtzjp/wrac.git", tag = "v0.1.0" }
wrac-host-context = { git = "https://github.com/philtzjp/wrac.git", tag = "v0.1.0" }
wrac-log = { git = "https://github.com/philtzjp/wrac.git", tag = "v0.1.0" }
wrac-wxp-gui = { git = "https://github.com/philtzjp/wrac.git", tag = "v0.1.0" }
wrac-xtask = { git = "https://github.com/philtzjp/wrac.git", tag = "v0.1.0" }
```

### `wrac-log`

Initialize logging from your plugin crate with an explicit vendor directory name for release builds:

```rust
wrac_log::init!("MyVendor", descriptor.name);
```

### `wrac-xtask`

Create a thin `xtask` binary crate in your plugin repository:

```rust
use std::path::PathBuf;
use wrac_xtask::{XtaskConfig, run};

fn main() -> wrac_xtask::Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask must live directly under the repository root")
        .to_path_buf();
    let config = XtaskConfig::new(root.clone(), root.join("tools/clap-wrapper-builder"));
    run(config)
}
```

## Verification

```sh
vp install
vp run verify
```

## License

MIT. See [LICENSE](./LICENSE).
