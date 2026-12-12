# Architecture

The Rust engine owns physical outputs. The React interface edits configuration and reads snapshots through Tauri IPC.

```text
Art-Net UDP ─┐
             ├─> AutomationCore -> OutputCoordinator -> serialized TCP -> Global Caché
MIDI/midir ──┘          │                    │
                       │                    └─ getstate/setstate confirmation
                       └─ bounded snapshots -> Tauri IPC -> React
```

- `integrations/artnet` parses ArtDmx, tracks sequences, applies source policies, and runs the UDP service.
- `integrations/midi` handles incoming CC and Note messages and MIDI Learn.
- `integrations/global_cache` handles typed protocol framing, AMXB discovery, and serialized TCP sessions.
- `engine/automation_core` applies rules, startup behavior, freshness, and ternary OR.
- `engine/output_coordinator` controls modes, eligibility, dwell, deduplication, override, and recovery.
- `engine/automation_runtime` manages asynchronous sessions, revalidation, and metrics.
- `config/repository` stores versioned JSON with atomic writes and backups.
- `safety` maintains the fail-closed manual-rearm latch.

The process starts Disarmed. Automatic commands require an armed engine and an eligible, commissioned relay with validated capabilities. Mode or configuration changes invalidate pending commands. Writes require exact connector and state confirmation. MIDI Learn stops the captured event from reaching the rule engine.
