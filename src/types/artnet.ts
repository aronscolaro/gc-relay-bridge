export interface ArtNetNetworkInterface {
  id: string;
  name: string;
  ipv4: string;
  netmask: string;
  broadcast: string | null;
  loopback: boolean;
}

export interface ArtNetChannelSnapshot {
  channel: number;
  value: number | null;
  lastDelta: number;
  changedAgoMs: number | null;
  sampledAgoMs: number | null;
}

export interface ArtNetSourceSnapshot {
  ipv4: string;
  physical: number;
  sequence: number;
  packetAgeMs: number;
  stale: boolean;
}

export interface ArtNetMonitorMetrics {
  datagramsTotal: number;
  bytesTotal: number;
  acceptedDmx: number;
  invalidDatagrams: number;
  unsupportedPackets: number;
  polls: number;
  duplicateSequences: number;
  oldSequences: number;
  sequenceGaps: number;
  missedSequences: number;
}

export interface ArtNetMonitorSnapshot {
  running: boolean;
  interfaceIpv4: string | null;
  portAddress: number;
  net: number;
  subNet: number;
  universe: number;
  rateHz: number;
  channels: ArtNetChannelSnapshot[];
  movingChannels: number[];
  source: ArtNetSourceSnapshot | null;
  metrics: ArtNetMonitorMetrics;
  lastError: string | null;
  pollReplyStatus: "disabledMissingOemCode" | string;
  preview?: boolean;
}
