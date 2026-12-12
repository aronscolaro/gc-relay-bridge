import { invoke } from "@tauri-apps/api/core";
import type { ArtNetMonitorSnapshot, ArtNetNetworkInterface } from "../types/artnet";
import type { AppConfig, ConfigImportPreview, ConfigurationSnapshot } from "../types/config";
import type { GlobalCacheTestResult } from "../types/globalCache";
import type { MidiLearnCandidate, MidiPortDescriptor, MidiRuntimeSnapshot } from "../types/midi";
import type { SystemSnapshot } from "../types/runtime";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

const browserPreviewSnapshot: SystemSnapshot = {
  productVersion: "0.1.1",
  mode: "DISARMED",
  modeEpoch: 0,
  configGeneration: 0,
  runtimeLabel: "Motor simulado — nenhum comando físico será enviado",
  networkInterfaceLabel: "Ethernet — 192.0.2.50",
  connectivity: {
    artnet: "connected",
    artnetLabel: "Recebendo · Port-Address 1",
    artnetRateHz: 44,
    midi: "connected",
    midiLabel: "IAC Driver Bus 1",
    globalCacheOnline: 2,
    globalCacheTotal: 2,
  },
  devices: [
    {
      id: "preview-gc",
      name: "Global Caché Preview",
      host: "192.0.2.70",
      port: 4998,
      enabled: true,
      connection: "connected",
      statusLabel: "Online · firmware 710-1001-05 · 3 relés",
      version: "710-1001-05",
      relays: [
        { module: 1, port: 1, state: false },
        { module: 1, port: 2, state: true },
        { module: 1, port: 3, state: false },
      ],
    },
  ],
  outputs: [
    {
      id: "relay-1",
      name: "Relé 1 — Luz técnica",
      sourceLabel: "Art-Net · Universo 1 · Canal 127",
      desired: true,
      confirmed: true,
      ruleState: "ASSERTED",
      ruleStateLabel: "Ativa",
      lastTransitionLabel: "Hoje 14:32:15",
      recoveryPending: false,
    },
    {
      id: "relay-2",
      name: "Relé 2 — Cortina",
      sourceLabel: "MIDI · Note 60 (C4)",
      desired: false,
      confirmed: false,
      ruleState: "UNKNOWN",
      ruleStateLabel: "Recuperação pendente",
      lastTransitionLabel: "Hoje 14:30:02",
      recoveryPending: true,
    },
    {
      id: "relay-3",
      name: "Relé 3 — Mute do sistema",
      sourceLabel: "MIDI · CC 21",
      desired: null,
      confirmed: null,
      ruleState: "UNKNOWN",
      ruleStateLabel: "Aguardando primeiro evento",
      lastTransitionLabel: "Nunca",
      recoveryPending: false,
    },
  ],
  activity: [
    {
      id: "activity-1",
      time: "14:32:15.123",
      level: "INFO",
      source: "Relé 1",
      message: "Estado confirmado: On (comando via Art-Net Universo 1 / Canal 127)",
    },
    {
      id: "activity-2",
      time: "14:30:02.541",
      level: "WARNING",
      source: "Relé 2",
      message: "Recuperação manual pendente; automação permanece suspensa para esta saída",
    },
    {
      id: "activity-3",
      time: "14:29:57.510",
      level: "INFO",
      source: "MIDI",
      message: "Nota recebida: Note On 60 (C4), velocity 127",
    },
    {
      id: "activity-4",
      time: "14:29:20.112",
      level: "INFO",
      source: "Art-Net",
      message: "Recebendo Port-Address 1 a 44 Hz",
    },
  ],
};

const browserDefaultConfig: AppConfig = {
  schemaVersion: 1,
  locale: "pt-BR",
  network: {
    selectedIpv4InterfaceId: null,
    artnetSourceAllowlist: [],
  },
  artnet: {
    bindPort: 6454,
    acceptLegacyDirectedBroadcast: true,
    displayUniverseOneBased: false,
  },
  midi: {
    preferredInputFingerprints: [],
  },
  devices: [],
  outputs: [],
  runtimePreferences: {
    autoArm: false,
    startWithUser: false,
    closeToTray: false,
  },
};

let browserConfigSnapshot: ConfigurationSnapshot = {
  config: structuredClone(browserDefaultConfig),
  mode: "DISARMED",
  modeEpoch: 0,
  configGeneration: 0,
  dataDirectory: "Prévia do navegador",
  configRecoverySource: "default",
  safetyRecoverySource: "default",
  recoveryPendingOutputIds: [],
};

const browserArtNetValues = new Map<number, number>([
  [6, 64],
  [13, 127],
  [42, 200],
  [127, 255],
  [128, 204],
  [164, 64],
]);

function browserArtNetSnapshot(): ArtNetMonitorSnapshot {
  return {
    running: true,
    interfaceIpv4: "192.0.2.50",
    portAddress: 1,
    net: 0,
    subNet: 0,
    universe: 1,
    rateHz: 44,
    channels: Array.from({ length: 512 }, (_, index) => {
      const channel = index + 1;
      const value = browserArtNetValues.get(channel) ?? 0;
      return {
        channel,
        value,
        lastDelta: value,
        changedAgoMs: value ? 23 + index : null,
        sampledAgoMs: 23,
      };
    }),
    movingChannels: [127, 128, 42],
    source: {
      ipv4: "192.0.2.100",
      physical: 0,
      sequence: 87,
      packetAgeMs: 23,
      stale: false,
    },
    metrics: {
      datagramsTotal: 18432,
      bytesTotal: 9768960,
      acceptedDmx: 18432,
      invalidDatagrams: 0,
      unsupportedPackets: 0,
      polls: 2,
      duplicateSequences: 0,
      oldSequences: 0,
      sequenceGaps: 0,
      missedSequences: 0,
    },
    lastError: null,
    pollReplyStatus: "disabledMissingOemCode",
    preview: true,
  };
}

let browserMidiConnected = false;
let browserMidiLearnStartedAt: number | null = null;
let browserMidiCandidateVisible = false;

function browserMidiSnapshot(): MidiRuntimeSnapshot {
  const elapsed = browserMidiLearnStartedAt === null ? 0 : Date.now() - browserMidiLearnStartedAt;
  const candidate = browserMidiCandidateVisible
    ? {
        port: { id: "browser-midi", name: "NOVA XD Preview Controller" },
        event: {
          kind: "controlChange" as const,
          channel: 1,
          number: 21,
          value: 96,
          active: true,
          learnEligible: true,
        },
      }
    : null;
  return {
    connectionStatus: browserMidiConnected ? "connected" : "disconnected",
    selectedPort: browserMidiConnected
      ? { id: "browser-midi", name: "NOVA XD Preview Controller" }
      : null,
    learn: {
      phase: candidate
        ? "candidate"
        : browserMidiLearnStartedAt === null
          ? "idle"
          : elapsed >= 15_000
            ? "timedOut"
            : "armed",
      remainingMs: Math.max(0, 15_000 - elapsed),
      candidate,
    },
    recentMessages: candidate
      ? [{ event: candidate.event, receivedAgoMs: 0, capturedByLearn: true }]
      : [],
    ignoredMessages: 0,
    forwardedMessages: 0,
    lastError: null,
    preview: true,
  };
}

export async function getBootstrapSnapshot(): Promise<SystemSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    return browserPreviewSnapshot;
  }

  return invoke<SystemSnapshot>("get_bootstrap_snapshot");
}

export async function getConfigurationSnapshot(): Promise<ConfigurationSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    return structuredClone(browserConfigSnapshot);
  }
  return invoke<ConfigurationSnapshot>("get_configuration_snapshot");
}

export async function commitConfiguration(config: AppConfig): Promise<ConfigurationSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    browserConfigSnapshot = {
      ...browserConfigSnapshot,
      config: structuredClone(config),
      configGeneration: browserConfigSnapshot.configGeneration + 1,
      configRecoverySource: "primary",
    };
    return structuredClone(browserConfigSnapshot);
  }
  return invoke<ConfigurationSnapshot>("commit_configuration", { config });
}

export async function setGlobalMode(
  mode: SystemSnapshot["mode"],
  confirmed: boolean,
): Promise<SystemSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    browserConfigSnapshot.mode = mode;
    browserConfigSnapshot.modeEpoch += 1;
    return {
      ...browserPreviewSnapshot,
      mode,
      modeEpoch: browserConfigSnapshot.modeEpoch,
    };
  }
  return invoke<SystemSnapshot>("set_global_mode", { mode, confirmed });
}

export async function setOutputOverride(
  outputId: string,
  manualOverride: "AUTO" | "FORCE_ON" | "FORCE_OFF",
): Promise<SystemSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    return browserPreviewSnapshot;
  }
  return invoke<SystemSnapshot>("set_output_override", { outputId, manualOverride });
}

export async function acknowledgeOutputRecovery(outputId: string): Promise<SystemSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    return browserPreviewSnapshot;
  }
  return invoke<SystemSnapshot>("acknowledge_output_recovery", { outputId });
}

export async function commissioningSetOutputState(
  outputId: string,
  target: boolean,
): Promise<SystemSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    return {
      ...browserPreviewSnapshot,
      mode: "COMMISSIONING",
      outputs: browserPreviewSnapshot.outputs.map((output) =>
        output.id === outputId ? { ...output, confirmed: target } : output,
      ),
    };
  }
  return invoke<SystemSnapshot>("commissioning_set_output_state", { outputId, target });
}

export async function exportConfiguration(): Promise<string> {
  if (!window.__TAURI_INTERNALS__) {
    return JSON.stringify(browserConfigSnapshot.config, null, 2);
  }
  return invoke<string>("export_configuration");
}

export async function createSupportPackage(includeConfig: boolean): Promise<string> {
  if (!window.__TAURI_INTERNALS__) {
    return includeConfig
      ? "Prévia: pacote incluiria diagnóstico e configuração."
      : "Prévia: pacote incluiria somente diagnóstico.";
  }
  return invoke<string>("create_support_package", { includeConfig });
}

export async function previewConfigurationImport(raw: string): Promise<ConfigImportPreview> {
  if (!window.__TAURI_INTERNALS__) {
    const parsed = JSON.parse(raw) as AppConfig;
    return {
      devicesBefore: browserConfigSnapshot.config.devices.length,
      devicesAfter: parsed.devices.length,
      outputsBefore: browserConfigSnapshot.config.outputs.length,
      outputsAfter: parsed.outputs.length,
      rulesBefore: browserConfigSnapshot.config.outputs.reduce(
        (total, output) => total + output.rules.length,
        0,
      ),
      rulesAfter: parsed.outputs.reduce((total, output) => total + output.rules.length, 0),
      requiresDisarmedCommit: true,
    };
  }
  return invoke<ConfigImportPreview>("preview_configuration_import", { raw });
}

export async function commitConfigurationImport(raw: string): Promise<ConfigurationSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    return commitConfiguration(JSON.parse(raw) as AppConfig);
  }
  return invoke<ConfigurationSnapshot>("commit_configuration_import", { raw });
}

export async function listArtNetInterfaces(): Promise<ArtNetNetworkInterface[]> {
  if (!window.__TAURI_INTERNALS__) {
    return [
      {
        id: "ethernet@192.0.2.50",
        name: "Ethernet",
        ipv4: "192.0.2.50",
        netmask: "255.255.255.0",
        broadcast: "192.0.2.255",
        loopback: false,
      },
    ];
  }
  return invoke<ArtNetNetworkInterface[]>("list_artnet_interfaces");
}

export async function startArtNetMonitor(
  interfaceIpv4: string,
  portAddress: number,
): Promise<ArtNetMonitorSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    return browserArtNetSnapshot();
  }
  return invoke<ArtNetMonitorSnapshot>("start_artnet_monitor", {
    interfaceIpv4,
    portAddress,
  });
}

export async function getArtNetMonitorSnapshot(): Promise<ArtNetMonitorSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    return browserArtNetSnapshot();
  }
  return invoke<ArtNetMonitorSnapshot>("get_artnet_monitor_snapshot");
}

export async function clearArtNetMonitorHighlights(): Promise<ArtNetMonitorSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    return browserArtNetSnapshot();
  }
  return invoke<ArtNetMonitorSnapshot>("clear_artnet_monitor_highlights");
}

export async function listMidiPorts(): Promise<MidiPortDescriptor[]> {
  if (!window.__TAURI_INTERNALS__) {
    return [
      {
        id: "browser-midi",
        name: "NOVA XD Preview Controller",
        duplicateName: false,
      },
    ];
  }
  return invoke<MidiPortDescriptor[]>("list_midi_ports");
}

export async function connectMidiPort(portId: string): Promise<MidiRuntimeSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    browserMidiConnected = portId === "browser-midi";
    return browserMidiSnapshot();
  }
  return invoke<MidiRuntimeSnapshot>("connect_midi_port", { portId });
}

export async function getMidiSnapshot(): Promise<MidiRuntimeSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    return browserMidiSnapshot();
  }
  return invoke<MidiRuntimeSnapshot>("get_midi_snapshot");
}

export async function armMidiLearn(): Promise<MidiRuntimeSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    browserMidiLearnStartedAt = Date.now();
    browserMidiCandidateVisible = false;
    window.setTimeout(() => {
      browserMidiCandidateVisible = true;
    }, 350);
    return browserMidiSnapshot();
  }
  return invoke<MidiRuntimeSnapshot>("arm_midi_learn");
}

export async function retryMidiLearn(): Promise<MidiRuntimeSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    browserMidiLearnStartedAt = Date.now();
    browserMidiCandidateVisible = false;
    window.setTimeout(() => {
      browserMidiCandidateVisible = true;
    }, 350);
    return browserMidiSnapshot();
  }
  return invoke<MidiRuntimeSnapshot>("retry_midi_learn");
}

export async function cancelMidiLearn(): Promise<MidiRuntimeSnapshot> {
  if (!window.__TAURI_INTERNALS__) {
    browserMidiLearnStartedAt = null;
    browserMidiCandidateVisible = false;
    return browserMidiSnapshot();
  }
  return invoke<MidiRuntimeSnapshot>("cancel_midi_learn");
}

export async function confirmMidiLearn(): Promise<MidiLearnCandidate> {
  if (!window.__TAURI_INTERNALS__) {
    const candidate = browserMidiSnapshot().learn.candidate;
    if (!candidate) {
      throw new Error("Nenhum candidato MIDI aguarda confirmação.");
    }
    browserMidiLearnStartedAt = null;
    browserMidiCandidateVisible = false;
    return candidate;
  }
  return invoke<MidiLearnCandidate>("confirm_midi_learn");
}

export async function testGlobalCacheEndpoint(
  host: string,
  port: number,
): Promise<GlobalCacheTestResult> {
  if (!window.__TAURI_INTERNALS__) {
    await new Promise((resolve) => window.setTimeout(resolve, 180));
    return {
      resolvedAddress: `${host}:${port}`,
      version: "710-1001-05",
      modules: [{ module: 1, ports: 3, deviceType: "RELAY", subtype: null }],
      relays: [
        { module: 1, port: 1, state: false },
        { module: 1, port: 2, state: true },
        { module: 1, port: 3, state: false },
      ],
      preview: true,
    };
  }

  const result = await invoke<Omit<GlobalCacheTestResult, "preview">>(
    "test_global_cache_endpoint",
    { host, port },
  );
  return { ...result, preview: false };
}
