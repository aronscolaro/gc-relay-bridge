import type { GlobalMode } from "./runtime";

export type SignalLossPolicy = "HOLD_LAST" | "OFF" | "ON";
export type RecoveryPolicy = "RECONCILE_IMMEDIATELY" | "REQUIRE_MANUAL_REARM";
export type StartupPolicy = "WAIT_FOR_FIRST_EVENT" | "ASSUME_INACTIVE";
export type ArtNetSourcePolicy = "AUTO_LOCK" | "HTP_MERGE";

export interface GlobalCacheDeviceConfig {
  id: string;
  name: string;
  host: string;
  port: number;
  enabled: boolean;
  discoveryUuid: string | null;
}

export interface ArtNetRuleConfig {
  kind: "art-net-level";
  id: string;
  enabled: boolean;
  interface_id: string;
  port_address: number;
  channel_1_based: number;
  on_threshold: number;
  off_threshold: number;
  debounce_ms: number;
  source_policy: ArtNetSourcePolicy;
  startup_policy: StartupPolicy;
}

export interface MidiCcRuleConfig {
  kind: "midi-cc-level";
  id: string;
  enabled: boolean;
  port_fingerprint: string;
  channel_1_based: number;
  controller: number;
  on_threshold: number;
  off_threshold: number;
  debounce_ms: number;
  startup_policy: StartupPolicy;
}

export interface MidiNoteRuleConfig {
  kind: "midi-note-level";
  id: string;
  enabled: boolean;
  port_fingerprint: string;
  channel_1_based: number;
  note: number;
  startup_policy: StartupPolicy;
}

export type RuleConfig = ArtNetRuleConfig | MidiCcRuleConfig | MidiNoteRuleConfig;

export interface RelayOutputConfig {
  id: string;
  name: string;
  deviceId: string;
  module: number;
  port: number;
  enabled: boolean;
  signalLossPolicy: SignalLossPolicy;
  signalLossTimeoutMs: number;
  recoveryPolicy: RecoveryPolicy;
  minimumDwellMs: number;
  commissioned: boolean;
  rules: RuleConfig[];
}

export interface AppConfig {
  schemaVersion: number;
  locale: string;
  network: {
    selectedIpv4InterfaceId: string | null;
    artnetSourceAllowlist: string[];
  };
  artnet: {
    bindPort: number;
    acceptLegacyDirectedBroadcast: boolean;
    displayUniverseOneBased: boolean;
  };
  midi: {
    preferredInputFingerprints: string[];
  };
  devices: GlobalCacheDeviceConfig[];
  outputs: RelayOutputConfig[];
  runtimePreferences: {
    autoArm: boolean;
    startWithUser: boolean;
    closeToTray: boolean;
  };
}

export interface ConfigurationSnapshot {
  config: AppConfig;
  mode: GlobalMode;
  modeEpoch: number;
  configGeneration: number;
  dataDirectory: string;
  configRecoverySource: "primary" | "backup" | "default" | "failClosed";
  safetyRecoverySource: "primary" | "backup" | "default" | "failClosed";
  recoveryPendingOutputIds: string[];
}

export interface ConfigImportPreview {
  devicesBefore: number;
  devicesAfter: number;
  outputsBefore: number;
  outputsAfter: number;
  rulesBefore: number;
  rulesAfter: number;
  requiresDisarmedCommit: boolean;
}
