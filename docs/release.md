# Packaging and distribution

## Windows x64

Build on native Windows. The per-user NSIS installer includes offline WebView2.

```powershell
pnpm install --frozen-lockfile
pnpm check
cargo test --locked --manifest-path src-tauri/Cargo.toml
pnpm tauri build --bundles nsis
```

Before distributing a production installer, verify offline install and uninstall on clean Windows, check the private-network firewall policy, and complete hardware validation and a sustained run. Sign and timestamp with Authenticode and publish a SHA-256 checksum.

## macOS

Run `pnpm tauri build --bundles app` for an unsigned development bundle. Public distribution requires architecture testing, Developer ID signing, Hardened Runtime, notarization, and a Gatekeeper check.

## Active outputs

Quit leaves relay states as they are. While Armed, Quit brings the window to the foreground and requires disarming before exiting. Closing the window can keep the engine running in the tray.
