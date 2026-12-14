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

## Design notes

### `wrac-clap-adapter`

Defines the traits each product crate implements and maps them to the CLAP ABI. Conversion to VST3 / AU / AAX is the responsibility of `clap-wrapper`.

When a CLAP plugin runs through `clap-wrapper` in a VST3 / AU / AAX host, the host may break CLAP's thread annotations (`[main-thread]`, `[audio-thread]`, `[thread-safe]`) and call-order guarantees, for example by calling `[main-thread]` queries from another thread. The adapter handles these cases with locks and panic catching, without exposing `unsafe` to product code.

The design for a safe, low-level CLAP wrapper is inspired by `clack`, in particular its approach to extension boundaries and audio buffer access. The crate does not derive from `clack`'s code; it is an independent implementation built directly on `clap-sys`.

Known limitations:

- `audio-ports`: exposes current port metadata only; dynamic port rescan notifications are not supported
- `configurable-audio-ports`: only layout negotiation while inactive is supported
- `params`: value rescan after state restore is supported, but a dynamic rescan API for the parameter schema itself is not provided
- Output event batching helpers are minimal (sample-accurate event ordering is the product's responsibility)
- The `audio-ports-activation` extension is not implemented
- Typed factories other than plugin factory and AUv2 wrapper info are not implemented

### `wrac-wxp-gui`

Converts the host window handle from `wrac-clap-adapter` into `raw-window-handle` types for wxp, and holds the WebView runtime on the host UI thread.

- `set_parent()` fixes the UI thread, and the GUI runtime is created on that thread when `show()` is called
- A single host UI thread per process is assumed; hosts that use multiple UI threads are unsupported and fail
- Floating windows are not handled

The crates are an implementation example, not a general-purpose framework, and do not provide API backwards compatibility or migration support.

## Verification

```sh
vp install
vp run verify
```

## License

MIT. See [LICENSE](./LICENSE).
