import { Pencil, Plus, ShieldAlert, Trash2, X, Zap } from "lucide-react";
import { useEffect, useState, type FormEvent } from "react";
import {
  commitConfiguration,
  getConfigurationSnapshot,
  listArtNetInterfaces,
  listMidiPorts,
} from "../../lib/bridge";
import type { ArtNetNetworkInterface } from "../../types/artnet";
import type {
  ArtNetSourcePolicy,
  ConfigurationSnapshot,
  RelayOutputConfig,
  RuleConfig,
  StartupPolicy,
} from "../../types/config";
import type { MidiPortDescriptor } from "../../types/midi";
import type { GlobalCacheDeviceSnapshot, GlobalMode } from "../../types/runtime";

type RuleKind = "artnet" | "midiCc" | "midiNote";

interface RuleDraft {
  id: string;
  kind: RuleKind;
  interfaceId: string;
  portAddress: number;
  channel: number;
  portFingerprint: string;
  number: number;
  onThreshold: number;
  offThreshold: number;
  debounceMs: number;
  sourcePolicy: ArtNetSourcePolicy;
  startupPolicy: StartupPolicy;
}

function newId(prefix: string) {
  return `${prefix}-${crypto.randomUUID?.() ?? Date.now()}`;
}

function createRuleDraft(kind: RuleKind = "artnet"): RuleDraft {
  return {
    id: newId("rule"),
    kind,
    interfaceId: "selected-interface",
    portAddress: 1,
    channel: 1,
    portFingerprint: "selected-midi-port",
    number: kind === "midiNote" ? 60 : 21,
    onThreshold: kind === "midiCc" ? 64 : 128,
    offThreshold: kind === "midiCc" ? 63 : 127,
    debounceMs: 0,
    sourcePolicy: "AUTO_LOCK",
    startupPolicy: "WAIT_FOR_FIRST_EVENT",
  };
}

function toRuleConfig(draft: RuleDraft): RuleConfig {
  if (draft.kind === "artnet") {
    return {
      kind: "art-net-level",
      id: draft.id,
      enabled: true,
      interface_id: draft.interfaceId.trim(),
      port_address: draft.portAddress,
      channel_1_based: draft.channel,
      on_threshold: draft.onThreshold,
      off_threshold: draft.offThreshold,
      debounce_ms: draft.debounceMs,
      source_policy: draft.sourcePolicy,
      startup_policy: draft.startupPolicy,
    };
  }
  if (draft.kind === "midiCc") {
    return {
      kind: "midi-cc-level",
      id: draft.id,
      enabled: true,
      port_fingerprint: draft.portFingerprint.trim(),
      channel_1_based: draft.channel,
      controller: draft.number,
      on_threshold: draft.onThreshold,
      off_threshold: draft.offThreshold,
      debounce_ms: draft.debounceMs,
      startup_policy: draft.startupPolicy,
    };
  }
  return {
    kind: "midi-note-level",
    id: draft.id,
    enabled: true,
    port_fingerprint: draft.portFingerprint.trim(),
    channel_1_based: draft.channel,
    note: draft.number,
    startup_policy: draft.startupPolicy,
  };
}

function fromRuleConfig(rule: RuleConfig): RuleDraft {
  if (rule.kind === "art-net-level") {
    return {
      id: rule.id,
      kind: "artnet",
      interfaceId: rule.interface_id,
      portAddress: rule.port_address,
      channel: rule.channel_1_based,
      portFingerprint: "selected-midi-port",
      number: 21,
      onThreshold: rule.on_threshold,
      offThreshold: rule.off_threshold,
      debounceMs: rule.debounce_ms,
      sourcePolicy: rule.source_policy,
      startupPolicy: rule.startup_policy,
    };
  }
  if (rule.kind === "midi-cc-level") {
    return {
      id: rule.id,
      kind: "midiCc",
      interfaceId: "selected-interface",
      portAddress: 1,
      channel: rule.channel_1_based,
      portFingerprint: rule.port_fingerprint,
      number: rule.controller,
      onThreshold: rule.on_threshold,
      offThreshold: rule.off_threshold,
      debounceMs: rule.debounce_ms,
      sourcePolicy: "AUTO_LOCK",
      startupPolicy: rule.startup_policy,
    };
  }
  return {
    id: rule.id,
    kind: "midiNote",
    interfaceId: "selected-interface",
    portAddress: 1,
    channel: rule.channel_1_based,
    portFingerprint: rule.port_fingerprint,
    number: rule.note,
    onThreshold: 128,
    offThreshold: 127,
    debounceMs: 0,
    sourcePolicy: "AUTO_LOCK",
    startupPolicy: rule.startup_policy,
  };
}

function ruleDescription(rule: RuleConfig) {
  if (rule.kind === "art-net-level") {
    return `Art-Net · PA ${rule.port_address} · canal ${rule.channel_1_based} · ${rule.off_threshold}/${rule.on_threshold}`;
  }
  if (rule.kind === "midi-cc-level") {
    return `MIDI · canal ${rule.channel_1_based} · CC ${rule.controller} · ${rule.off_threshold}/${rule.on_threshold}`;
  }
  return `MIDI · canal ${rule.channel_1_based} · Note ${rule.note}`;
}

interface OutputsPageProps {
  mode: GlobalMode;
  devices: GlobalCacheDeviceSnapshot[];
}

export function OutputsPage({ mode, devices }: OutputsPageProps) {
  const [configuration, setConfiguration] = useState<ConfigurationSnapshot | null>(null);
  const [editingOutputId, setEditingOutputId] = useState<string | null>(null);
  const [name, setName] = useState("Relé 1");
  const [deviceId, setDeviceId] = useState("");
  const [module, setModule] = useState(1);
  const [port, setPort] = useState(1);
  const [signalLossPolicy, setSignalLossPolicy] =
    useState<RelayOutputConfig["signalLossPolicy"]>("HOLD_LAST");
  const [recoveryPolicy, setRecoveryPolicy] =
    useState<RelayOutputConfig["recoveryPolicy"]>("RECONCILE_IMMEDIATELY");
  const [signalLossTimeoutMs, setSignalLossTimeoutMs] = useState(5_000);
  const [minimumDwellMs, setMinimumDwellMs] = useState(0);
  const [commissioned, setCommissioned] = useState(false);
  const [rules, setRules] = useState<RuleDraft[]>([createRuleDraft()]);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const [interfaces, setInterfaces] = useState<ArtNetNetworkInterface[]>([]);
  const [midiPorts, setMidiPorts] = useState<MidiPortDescriptor[]>([]);

  const reload = () =>
    Promise.all([getConfigurationSnapshot(), listArtNetInterfaces(), listMidiPorts()])
      .then(([next, availableInterfaces, availableMidiPorts]) => {
        setConfiguration(next);
        setInterfaces(availableInterfaces);
        setMidiPorts(availableMidiPorts);
        if (!deviceId && next.config.devices[0]) {
          setDeviceId(next.config.devices[0].id);
        }
        setRules((current) =>
          current.map((rule) => ({
            ...rule,
            interfaceId:
              rule.interfaceId === "selected-interface"
                ? (next.config.network.selectedIpv4InterfaceId ??
                  availableInterfaces[0]?.id ??
                  rule.interfaceId)
                : rule.interfaceId,
            portFingerprint:
              rule.portFingerprint === "selected-midi-port"
                ? (availableMidiPorts[0]?.id ?? rule.portFingerprint)
                : rule.portFingerprint,
          })),
        );
      })
      .catch((cause) => setError(cause instanceof Error ? cause.message : String(cause)));

  useEffect(() => {
    void reload();
    // Initial load only; commits update the local snapshot directly.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const disarmed = mode === "DISARMED";
  const selectedDevice = devices.find((device) => device.id === deviceId);
  const availableRelays = selectedDevice?.relays ?? [];
  const currentRelayAvailable = availableRelays.some(
    (relay) => relay.module === module && relay.port === port,
  );

  const updateRule = (id: string, patch: Partial<RuleDraft>) => {
    setRules((current) => current.map((rule) => (rule.id === id ? { ...rule, ...patch } : rule)));
  };

  function resetEditor() {
    const firstDevice = configuration?.config.devices[0];
    const firstRuntimeDevice = devices.find((device) => device.id === firstDevice?.id);
    const firstRelay = firstRuntimeDevice?.relays[0];
    setEditingOutputId(null);
    setName("Relé 1");
    setDeviceId(firstDevice?.id ?? "");
    setModule(firstRelay?.module ?? 1);
    setPort(firstRelay?.port ?? 1);
    setSignalLossPolicy("HOLD_LAST");
    setRecoveryPolicy("RECONCILE_IMMEDIATELY");
    setSignalLossTimeoutMs(5_000);
    setMinimumDwellMs(0);
    setCommissioned(false);
    setRules([createRuleDraft()]);
    setError(null);
    setSaved(false);
  }

  function editOutput(output: RelayOutputConfig) {
    setEditingOutputId(output.id);
    setName(output.name);
    setDeviceId(output.deviceId);
    setModule(output.module);
    setPort(output.port);
    setSignalLossPolicy(output.signalLossPolicy);
    setRecoveryPolicy(output.recoveryPolicy);
    setSignalLossTimeoutMs(output.signalLossTimeoutMs);
    setMinimumDwellMs(output.minimumDwellMs);
    setCommissioned(output.commissioned);
    setRules(output.rules.length ? output.rules.map(fromRuleConfig) : [createRuleDraft()]);
    setError(null);
    setSaved(false);
  }

  async function saveOutput(event: FormEvent) {
    event.preventDefault();
    if (!configuration) {
      return;
    }
    setError(null);
    setSaved(false);
    const output: RelayOutputConfig = {
      id: editingOutputId ?? newId("output"),
      name: name.trim(),
      deviceId,
      module,
      port,
      enabled: true,
      signalLossPolicy,
      signalLossTimeoutMs,
      recoveryPolicy,
      minimumDwellMs,
      commissioned,
      rules: rules.map(toRuleConfig),
    };
    try {
      const outputs = editingOutputId
        ? configuration.config.outputs.map((current) =>
            current.id === editingOutputId ? output : current,
          )
        : [...configuration.config.outputs, output];
      const next = await commitConfiguration({
        ...configuration.config,
        outputs,
      });
      setConfiguration(next);
      setSaved(true);
      setEditingOutputId(output.id);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  }

  async function removeOutput(outputId: string) {
    if (!configuration || !disarmed) {
      return;
    }
    try {
      const next = await commitConfiguration({
        ...configuration.config,
        outputs: configuration.config.outputs.filter((output) => output.id !== outputId),
      });
      setConfiguration(next);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  }

  return (
    <div className="page outputs-page">
      <header className="page-heading">
        <div>
          <span className="eyebrow">Configuração transacional</span>
          <h1>Saídas e regras</h1>
          <p>
            Cada relé físico possui uma única saída canônica e pode receber várias regras combinadas
            por OR.
          </p>
        </div>
        <div className="heading-actions">
          <span className="safe-mode-note">geração {configuration?.configGeneration ?? 0}</span>
          <button className="button" type="button" onClick={resetEditor} disabled={!disarmed}>
            <Plus aria-hidden="true" />
            Nova saída
          </button>
        </div>
      </header>

      {!disarmed ? (
        <div className="inline-alert">
          <ShieldAlert aria-hidden="true" />
          <span>Desarme o sistema antes de alterar dispositivo, relé, threshold ou política.</span>
        </div>
      ) : null}
      {error ? <div className="inline-alert">{error}</div> : null}
      {saved ? (
        <div className="preview-ribbon">
          Configuração validada, gravada atomicamente e aplicada sem atuação.
        </div>
      ) : null}

      <div className="outputs-layout">
        <form className="output-editor" onSubmit={saveOutput}>
          <div className="panel-heading">
            <div>
              <span className="eyebrow">{editingOutputId ? "Editar saída" : "Nova saída"}</span>
              <h2>Relé físico e segurança</h2>
            </div>
            {editingOutputId ? (
              <button className="button" type="button" onClick={resetEditor} disabled={!disarmed}>
                <X aria-hidden="true" />
                Cancelar edição
              </button>
            ) : (
              <Zap aria-hidden="true" />
            )}
          </div>

          {configuration?.config.devices.length === 0 ? (
            <div className="read-only-test-note">
              Cadastre e teste primeiro um Global Caché na área correspondente.
            </div>
          ) : null}

          <div className="output-form-grid">
            <label className="form-field output-field--wide">
              <span>Nome amigável</span>
              <input
                value={name}
                onChange={(event) => setName(event.target.value)}
                disabled={!disarmed}
                required
              />
            </label>
            <label className="form-field output-field--wide">
              <span>Global Caché</span>
              <select
                value={deviceId}
                onChange={(event) => {
                  const nextDeviceId = event.target.value;
                  const nextRelay = devices.find((device) => device.id === nextDeviceId)?.relays[0];
                  setDeviceId(nextDeviceId);
                  if (nextRelay) {
                    setModule(nextRelay.module);
                    setPort(nextRelay.port);
                  }
                }}
                disabled={!disarmed}
                required
              >
                <option value="">Selecione…</option>
                {(configuration?.config.devices ?? []).map((device) => (
                  <option key={device.id} value={device.id}>
                    {device.name} · {device.host}:{device.port}
                  </option>
                ))}
              </select>
            </label>
            {availableRelays.length ? (
              <label className="form-field output-field--wide">
                <span>Relé validado</span>
                <select
                  value={`${module}:${port}`}
                  onChange={(event) => {
                    const [nextModule, nextPort] = event.target.value.split(":").map(Number);
                    setModule(nextModule);
                    setPort(nextPort);
                  }}
                  disabled={!disarmed}
                >
                  {!currentRelayAvailable ? (
                    <option value={`${module}:${port}`} disabled>
                      Relé atual {module}:{port} é inválido — selecione outro
                    </option>
                  ) : null}
                  {availableRelays.map((relay) => (
                    <option
                      key={`${relay.module}:${relay.port}`}
                      value={`${relay.module}:${relay.port}`}
                    >
                      Módulo {relay.module} · Relé {relay.port} ·{" "}
                      {relay.state === null ? "?" : relay.state ? "On" : "Off"}
                    </option>
                  ))}
                </select>
              </label>
            ) : (
              <>
                <label className="form-field">
                  <span>Módulo</span>
                  <input
                    type="number"
                    min="1"
                    value={module}
                    onChange={(event) => setModule(event.target.valueAsNumber)}
                    disabled={!disarmed}
                  />
                </label>
                <label className="form-field">
                  <span>Relé</span>
                  <input
                    type="number"
                    min="1"
                    value={port}
                    onChange={(event) => setPort(event.target.valueAsNumber)}
                    disabled={!disarmed}
                  />
                </label>
              </>
            )}
            <label className="form-field">
              <span>Perda de sinal</span>
              <select
                value={signalLossPolicy}
                onChange={(event) =>
                  setSignalLossPolicy(event.target.value as RelayOutputConfig["signalLossPolicy"])
                }
                disabled={!disarmed}
              >
                <option value="HOLD_LAST">Manter último</option>
                <option value="OFF">Desligar</option>
                <option value="ON">Ligar</option>
              </select>
            </label>
            <label className="form-field">
              <span>Recuperação</span>
              <select
                value={recoveryPolicy}
                onChange={(event) =>
                  setRecoveryPolicy(event.target.value as RelayOutputConfig["recoveryPolicy"])
                }
                disabled={!disarmed}
              >
                <option value="RECONCILE_IMMEDIATELY">Reconciliar imediatamente</option>
                <option value="REQUIRE_MANUAL_REARM">Exigir reconhecimento</option>
              </select>
            </label>
            <label className="form-field">
              <span>Timeout de perda (ms)</span>
              <input
                type="number"
                min="250"
                max="120000"
                value={signalLossTimeoutMs}
                onChange={(event) => setSignalLossTimeoutMs(event.target.valueAsNumber)}
                disabled={!disarmed}
              />
            </label>
            <label className="form-field">
              <span>Dwell mínimo (ms)</span>
              <input
                type="number"
                min="0"
                value={minimumDwellMs}
                onChange={(event) => setMinimumDwellMs(event.target.valueAsNumber)}
                disabled={!disarmed}
              />
            </label>
          </div>

          <div className="rule-editor-heading">
            <div>
              <span className="eyebrow">Triggers</span>
              <h3>Regras combinadas por OR</h3>
            </div>
            <button
              className="button"
              type="button"
              disabled={!disarmed}
              onClick={() => setRules((current) => [...current, createRuleDraft()])}
            >
              <Plus aria-hidden="true" />
              Adicionar regra
            </button>
          </div>

          <div className="rule-draft-list">
            {rules.map((rule, index) => (
              <div className="rule-draft" key={rule.id}>
                <div className="rule-draft-title">
                  <strong>Regra {index + 1}</strong>
                  <button
                    type="button"
                    aria-label={`Remover regra ${index + 1}`}
                    disabled={!disarmed || rules.length === 1}
                    onClick={() =>
                      setRules((current) => current.filter((item) => item.id !== rule.id))
                    }
                  >
                    <Trash2 aria-hidden="true" />
                  </button>
                </div>
                <label className="form-field">
                  <span>Tipo</span>
                  <select
                    value={rule.kind}
                    onChange={(event) => {
                      const kind = event.target.value as RuleKind;
                      updateRule(rule.id, {
                        kind,
                        number: kind === "midiNote" ? 60 : 21,
                        onThreshold: kind === "midiCc" ? 64 : 128,
                        offThreshold: kind === "midiCc" ? 63 : 127,
                      });
                    }}
                    disabled={!disarmed}
                  >
                    <option value="artnet">Art-Net nível</option>
                    <option value="midiCc">MIDI CC</option>
                    <option value="midiNote">MIDI Note</option>
                  </select>
                </label>

                {rule.kind === "artnet" ? (
                  <>
                    <label className="form-field">
                      <span>Interface ID</span>
                      <select
                        value={rule.interfaceId}
                        onChange={(event) =>
                          updateRule(rule.id, {
                            interfaceId: event.target.value,
                          })
                        }
                        disabled={!disarmed}
                      >
                        <option value="">Selecione…</option>
                        {interfaces.map((networkInterface) => (
                          <option key={networkInterface.id} value={networkInterface.id}>
                            {networkInterface.name} · {networkInterface.ipv4}
                          </option>
                        ))}
                      </select>
                    </label>
                    <label className="form-field">
                      <span>Port-Address</span>
                      <input
                        type="number"
                        min="0"
                        max="32767"
                        value={rule.portAddress}
                        onChange={(event) =>
                          updateRule(rule.id, {
                            portAddress: event.target.valueAsNumber,
                          })
                        }
                        disabled={!disarmed}
                      />
                    </label>
                  </>
                ) : (
                  <label className="form-field output-field--wide">
                    <span>Fingerprint da porta MIDI</span>
                    <select
                      value={rule.portFingerprint}
                      onChange={(event) =>
                        updateRule(rule.id, {
                          portFingerprint: event.target.value,
                        })
                      }
                      disabled={!disarmed}
                    >
                      <option value="">Selecione…</option>
                      {midiPorts.map((midiPort) => (
                        <option key={midiPort.id} value={midiPort.id}>
                          {midiPort.name}
                          {midiPort.duplicateName ? ` · ${midiPort.id}` : ""}
                        </option>
                      ))}
                    </select>
                  </label>
                )}

                <label className="form-field">
                  <span>{rule.kind === "artnet" ? "Canal 1–512" : "Canal MIDI"}</span>
                  <input
                    type="number"
                    min="1"
                    max={rule.kind === "artnet" ? 512 : 16}
                    value={rule.channel}
                    onChange={(event) =>
                      updateRule(rule.id, {
                        channel: event.target.valueAsNumber,
                      })
                    }
                    disabled={!disarmed}
                  />
                </label>
                {rule.kind !== "artnet" ? (
                  <label className="form-field">
                    <span>{rule.kind === "midiCc" ? "CC 0–119" : "Note 0–127"}</span>
                    <input
                      type="number"
                      min="0"
                      max={rule.kind === "midiCc" ? 119 : 127}
                      value={rule.number}
                      onChange={(event) =>
                        updateRule(rule.id, {
                          number: event.target.valueAsNumber,
                        })
                      }
                      disabled={!disarmed}
                    />
                  </label>
                ) : null}
                {rule.kind !== "midiNote" ? (
                  <>
                    <label className="form-field">
                      <span>Off threshold</span>
                      <input
                        type="number"
                        min="0"
                        max={rule.kind === "midiCc" ? 126 : 254}
                        value={rule.offThreshold}
                        onChange={(event) =>
                          updateRule(rule.id, {
                            offThreshold: event.target.valueAsNumber,
                          })
                        }
                        disabled={!disarmed}
                      />
                    </label>
                    <label className="form-field">
                      <span>On threshold</span>
                      <input
                        type="number"
                        min="1"
                        max={rule.kind === "midiCc" ? 127 : 255}
                        value={rule.onThreshold}
                        onChange={(event) =>
                          updateRule(rule.id, {
                            onThreshold: event.target.valueAsNumber,
                          })
                        }
                        disabled={!disarmed}
                      />
                    </label>
                  </>
                ) : null}
                <label className="form-field">
                  <span>Inicialização</span>
                  <select
                    value={rule.startupPolicy}
                    onChange={(event) =>
                      updateRule(rule.id, {
                        startupPolicy: event.target.value as StartupPolicy,
                      })
                    }
                    disabled={!disarmed}
                  >
                    <option value="WAIT_FOR_FIRST_EVENT">Aguardar primeiro evento</option>
                    <option value="ASSUME_INACTIVE">Assumir inativo</option>
                  </select>
                </label>
                {rule.kind === "artnet" ? (
                  <label className="form-field">
                    <span>Política de fonte</span>
                    <select
                      value={rule.sourcePolicy}
                      onChange={(event) =>
                        updateRule(rule.id, {
                          sourcePolicy: event.target.value as ArtNetSourcePolicy,
                        })
                      }
                      disabled={!disarmed}
                    >
                      <option value="AUTO_LOCK">Auto Lock</option>
                      <option value="HTP_MERGE">HTP · até 2 fontes</option>
                    </select>
                  </label>
                ) : null}
                {rule.kind !== "midiNote" ? (
                  <label className="form-field">
                    <span>Debounce (ms)</span>
                    <input
                      type="number"
                      min="0"
                      max="60000"
                      value={rule.debounceMs}
                      onChange={(event) =>
                        updateRule(rule.id, {
                          debounceMs: event.target.valueAsNumber,
                        })
                      }
                      disabled={!disarmed}
                    />
                  </label>
                ) : null}
              </div>
            ))}
          </div>

          <label className="commission-check">
            <input
              type="checkbox"
              checked={commissioned}
              onChange={(event) => setCommissioned(event.target.checked)}
              disabled={!disarmed}
            />
            <span>
              Confirmo que revisei perda/recuperação e desejo marcar esta saída como comissionada.
            </span>
          </label>

          <button
            className="button button--primary button--full"
            type="submit"
            disabled={!disarmed || !deviceId || (configuration?.config.devices.length ?? 0) === 0}
          >
            {editingOutputId ? "Salvar alterações da saída" : "Validar e gravar saída"}
          </button>
        </form>

        <section className="output-list-panel">
          <div className="panel-heading">
            <div>
              <span className="eyebrow">Configuração aplicada</span>
              <h2>Saídas existentes</h2>
            </div>
          </div>
          {(configuration?.config.outputs ?? []).length === 0 ? (
            <div className="empty-inspection">
              <Zap aria-hidden="true" />
              <strong>Nenhuma saída configurada</strong>
              <span>Crie a primeira saída e adicione um ou mais triggers Art-Net ou MIDI.</span>
            </div>
          ) : (
            <div className="configured-output-list">
              {configuration?.config.outputs.map((output) => {
                const runtimeDevice = devices.find((device) => device.id === output.deviceId);
                const connectorValid =
                  !runtimeDevice?.relays.length ||
                  runtimeDevice.relays.some(
                    (relay) => relay.module === output.module && relay.port === output.port,
                  );
                return (
                  <article key={output.id}>
                    <header>
                      <div>
                        <strong>{output.name}</strong>
                        <span>
                          Módulo {output.module} · Relé {output.port}
                        </span>
                      </div>
                      <div className="configured-output-actions">
                        <button
                          type="button"
                          aria-label={`Editar ${output.name}`}
                          disabled={!disarmed}
                          onClick={() => editOutput(output)}
                        >
                          <Pencil aria-hidden="true" />
                        </button>
                        <button
                          type="button"
                          aria-label={`Remover ${output.name}`}
                          disabled={!disarmed}
                          onClick={() => removeOutput(output.id)}
                        >
                          <Trash2 aria-hidden="true" />
                        </button>
                      </div>
                    </header>
                    {!connectorValid ? (
                      <div className="output-connector-warning">
                        Relé {output.module}:{output.port} não existe no device online. Edite esta
                        saída.
                      </div>
                    ) : null}
                    <div className="output-policy-strip">
                      <span>{output.signalLossPolicy}</span>
                      <span>{output.recoveryPolicy}</span>
                      <span>{output.commissioned ? "Comissionada" : "Draft"}</span>
                    </div>
                    <ul>
                      {output.rules.map((rule) => (
                        <li key={rule.id}>{ruleDescription(rule)}</li>
                      ))}
                    </ul>
                  </article>
                );
              })}
            </div>
          )}
        </section>
      </div>
    </div>
  );
}
