export type GlobalMode = "DISARMED" | "COMMISSIONING" | "ARMED";
export type RuleState = "ASSERTED" | "DEASSERTED" | "UNKNOWN";
export type ConnectionState = "connected" | "disconnected" | "waiting" | "error";
export type ActivityLevel = "INFO" | "WARNING" | "ERROR";

export interface ConnectivitySnapshot {
  artnet: ConnectionState;
  artnetLabel: string;
  artnetRateHz: number;
  midi: ConnectionState;
  midiLabel: string;
  globalCacheOnline: number;
  globalCacheTotal: number;
}

export interface RelayOutputSnapshot {
  id: string;
  name: string;
  sourceLabel: string;
  desired: boolean | null;
  confirmed: boolean | null;
  ruleState: RuleState;
  ruleStateLabel: string;
  lastTransitionLabel: string;
  recoveryPending: boolean;
}

export interface GlobalCacheRelaySnapshot {
  module: number;
  port: number;
  state: boolean | null;
}

export interface GlobalCacheDeviceSnapshot {
  id: string;
  name: string;
  host: string;
  port: number;
  enabled: boolean;
  connection: ConnectionState;
  statusLabel: string;
  version: string | null;
  relays: GlobalCacheRelaySnapshot[];
}

export interface ActivityEntry {
  id: string;
  time: string;
  level: ActivityLevel;
  source: string;
  message: string;
}

export interface SystemSnapshot {
  productVersion: string;
  mode: GlobalMode;
  modeEpoch: number;
  configGeneration: number;
  runtimeLabel: string;
  networkInterfaceLabel: string;
  connectivity: ConnectivitySnapshot;
  devices: GlobalCacheDeviceSnapshot[];
  outputs: RelayOutputSnapshot[];
  activity: ActivityEntry[];
}
