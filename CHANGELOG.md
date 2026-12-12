# Changelog

## 0.1.1

- Fixed Windows persistence for `config.json` and `safety-state.json` by opening the backup with write access before syncing.
- Verified removal of temporary files after atomic saves.
- Configuration edits avoid rewriting the autostart setting when it has not changed.

## 0.1.0-dev

- Added the Tauri, React, TypeScript, and Rust application foundation.
- Added Art-Net and MIDI rules with ternary OR, hysteresis, debounce, and startup and failsafe policies.
- Added a Global Caché client with capability validation, relay confirmation, and support for the IP2CC `setstate` echo.
- Added the 512-channel Art-Net monitor, MIDI Learn, relay settings, and manual commissioning tests.
- Added atomic configuration, backups, import/export, and fail-closed safety state.
- Added the live dashboard, support ZIPs, rotating logs, single-instance behavior, tray support, and autostart.
- Added simulators and automated tests that run without hardware.
