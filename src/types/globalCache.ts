export interface GlobalCacheModuleResult {
  module: number;
  ports: number;
  deviceType: string;
  subtype: string | null;
}

export interface GlobalCacheRelayResult {
  module: number;
  port: number;
  state: boolean;
}

export interface GlobalCacheTestResult {
  resolvedAddress: string;
  version: string;
  modules: GlobalCacheModuleResult[];
  relays: GlobalCacheRelayResult[];
  preview: boolean;
}
