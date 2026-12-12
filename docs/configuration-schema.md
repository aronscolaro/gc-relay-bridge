# Configuration schema

Schema version: `1`. See `src-tauri/src/config/mod.rs` for the field definitions. Operational configuration and safety state are stored separately.

## AppConfig

```text
AppConfig
  schemaVersion = 1
  locale = "en-US"
  network
    selectedIpv4InterfaceId?
    artnetSourceAllowlist[]
  artnet
    bindPort = 6454
    acceptLegacyDirectedBroadcast = true
    displayUniverseOneBased = false
  midi
    preferredInputFingerprints[]
  devices[]
  outputs[]
  runtimePreferences
    autoArm = false
    startWithUser = false
    closeToTray = false
```

## GlobalCacheDeviceConfig

```text
id
name
host
port = 4998
enabled
discoveryUuid?
```

Each normalized host and port pair must be unique. A discovery UUID must be unique when present. Enter a valid host and nonzero port. The runtime also checks whether separate hostnames resolve to the same endpoint.

## RelayOutputConfig

```text
id
name
deviceId
module
port
enabled
signalLossPolicy = HOLD_LAST | OFF | ON
signalLossTimeoutMs = 5000
recoveryPolicy = RECONCILE_IMMEDIATELY | REQUIRE_MANUAL_REARM
minimumDwellMs
commissioned
rules[]
```

A device, module, and port identify at most one configured output.

## Rules

`RuleConfig` records its type in the `kind` field. Supported kinds are `art-net-level`, `midi-cc-level`, and `midi-note-level`.

- Art-Net channels are 1–512. Port-Address uses the raw protocol value.
- MIDI channels are 1–16, CC numbers are 0–119, and notes are 0–127.
- A rule's off threshold must be lower than its on threshold.

## SafetyState

```text
SafetyState
  schemaVersion = 1
  recoveryPendingOutputIds[]
```

Configuration import and export leave safety state separate. Changing modes or restarting does not clear pending recovery. Acknowledge recovery explicitly or remove the output while Disarmed. The engine persists the latch before a failsafe write subject to manual rearm and fails closed when both the file and backup are corrupt.
