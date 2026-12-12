# Application security

Run the application on a trusted LAN. It receives Art-Net over UDP, reads local MIDI, and controls Global Caché relays over TCP port 4998.

| Concern                                  | Control                                                                           |
| ---------------------------------------- | --------------------------------------------------------------------------------- |
| Malformed Art-Net data                   | Validate the header, version, length, and payload bounds.                         |
| Unexpected Art-Net sources               | Bind to the selected interface and support a source allowlist.                    |
| Unexpected relay commands                | Construct commands in Rust and verify exact acknowledgements.                     |
| Fragmented TCP responses                 | Frame messages by carriage return and keep one request in flight.                 |
| Duplicate mappings                       | Validate endpoint and output uniqueness.                                          |
| Stale commands                           | Recheck mode, configuration, and eligibility before writing.                      |
| Configuration or safety state corruption | Save atomically, keep a backup, and fail closed if recovery state is unavailable. |
| Renderer privileges                      | Use minimal Tauri capabilities and a restrictive content security policy.         |
| Excessive logs                           | Rotate logs and aggregate Art-Net traffic metrics.                                |

The application starts Disarmed with no default devices. The browser preview uses simulated data.
