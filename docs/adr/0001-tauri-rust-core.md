# ADR 0001 — Tauri desktop application with a Rust control engine

## Decision

Use Tauri 2 with a React and TypeScript interface and a Rust backend. The backend owns device I/O, rules, configuration, and state transitions. The interface reads bounded snapshots and requests changes through explicit IPC commands.

## Rationale

This structure separates hardware control from rendering, keeps protocol and relay policy tests independent of the desktop shell, and leaves platform packaging to Tauri.

## Consequences

Development requires Rust and Node.js. Native builds and installation checks run on the target operating systems. The browser preview uses simulated input and output state for UI development.
