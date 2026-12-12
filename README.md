# GC Relay Bridge

A local desktop application that controls relays on compatible Global Caché IP2CC and GC-100 controllers using Art-Net or MIDI.

## Features

- Device, relay output, and rule configuration for Art-Net and MIDI events.
- A 512-channel Art-Net monitor, MIDI Learn, and live diagnostics.
- Local configuration with import, export, and backup.
- Disarmed, Commissioning, and Armed modes. The application starts Disarmed.

This repository contains the source code. See the [user guide](docs/user-guide.md) and [commissioning guide](docs/commissioning.md) to configure the interface, controller address, and relays.

## Development

Install Node.js 22+, pnpm 11+, and stable Rust with `rustfmt` and `clippy`. On macOS, also install the Xcode Command Line Tools.

```sh
pnpm install --frozen-lockfile
pnpm dev
pnpm tauri dev
```

`pnpm dev` runs the simulated browser preview. `pnpm tauri dev` runs the native application.

```sh
pnpm check
pnpm build
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features -- -D warnings
cargo test --locked --manifest-path src-tauri/Cargo.toml
```

## Packaging

Build an unsigned development bundle on macOS with `pnpm tauri build --bundles app`. Build the per-user Windows x64 installer on native Windows with `pnpm tauri build --bundles nsis`. See [packaging and distribution](docs/release.md) for platform-specific validation and signing details.

## Source layout

- `src/` contains the React interface and IPC bridge.
- `src-tauri/src/` contains the Rust engine, configuration, adapters, and simulators.
- `docs/` covers architecture, operations, and protocols.

The Rust engine controls physical outputs. Commission each relay before arming and use low-voltage loads appropriate for dry contacts.

## License

This project is licensed under the [GNU General Public License v3.0 only](LICENSE). See [NOTICE](NOTICE) for development attribution. When redistributing a version, preserve the notices and provide its corresponding source under GPLv3.
