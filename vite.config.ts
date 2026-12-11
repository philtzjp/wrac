import { philtz } from "@startingpoint/config";
import { defineConfig } from "vite-plus";

export default defineConfig(
  philtz({
    staged: {
      "*.{ts,tsx,js,json,jsonc}": "vp check --fix",
      "*.rs": "rustfmt",
    },
    run: {
      tasks: {
        "rust:fmt": { command: "cargo fmt --all -- --check", cache: false },
        "rust:clippy": {
          command: "cargo clippy --workspace --all-targets -- -D warnings",
          cache: false,
        },
        "rust:test": { command: "cargo test --workspace", cache: false },
        verify: {
          command: [],
          dependsOn: ["check", "rust:fmt", "rust:clippy", "rust:test"],
        },
      },
    },
  }),
);
