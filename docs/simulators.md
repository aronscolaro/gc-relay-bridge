# Development simulators

The simulators exercise the engine without physical AV equipment.

## Global Caché

`src-tauri/src/simulators/global_cache.rs` provides IP2CC and GC-100 profiles, relay discovery, and the four supported commands. It can fragment or group replies, delay them, close connections, report changed capabilities, and emulate relay state after reboot. It listens on loopback and an ephemeral port by default.

## Art-Net and MIDI

`src-tauri/src/simulators/artnet.rs` generates ArtDmx for any of the 512 channels. It handles 15-bit Port-Address, Physical and Sequence fields, and sequence wrap from 255 to 1.

`src-tauri/src/simulators/midi.rs` generates CC, Note On, Note Off, Clock, and Active Sensing. Real-time events yield no relay trigger.

Run `cargo test --locked --manifest-path src-tauri/Cargo.toml`. Checks cover UDP and MIDI input, thresholds and hysteresis, ternary OR, modes and dwell, reconnects, TCP fragmentation, and 10,000 stable frames without a redundant relay write.
