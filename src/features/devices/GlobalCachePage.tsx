import { useEffect, useState, type FormEvent } from "react";
import { Cable, Check, Info, Network, Pencil, Plus, Search, ShieldAlert } from "lucide-react";
import { StatusDot } from "../../components/StatusDot";
import {
  commitConfiguration,
  getConfigurationSnapshot,
  testGlobalCacheEndpoint,
} from "../../lib/bridge";
import type { ConfigurationSnapshot } from "../../types/config";
import type { GlobalCacheTestResult } from "../../types/globalCache";
import type { GlobalCacheDeviceSnapshot, GlobalMode } from "../../types/runtime";

type TestState =
  | { status: "idle" }
  | { status: "testing" }
  | { status: "success"; result: GlobalCacheTestResult }
  | { status: "error"; message: string };

interface GlobalCachePageProps {
  mode: GlobalMode;
  devices: GlobalCacheDeviceSnapshot[];
}

export function GlobalCachePage({ mode, devices }: GlobalCachePageProps) {
  const [configuration, setConfiguration] = useState<ConfigurationSnapshot | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [name, setName] = useState("Primary Global Caché");
  const [host, setHost] = useState("");
  const [port, setPort] = useState(4998);
  const [enabled, setEnabled] = useState(true);
  const [testState, setTestState] = useState<TestState>({ status: "idle" });
  const [saveState, setSaveState] = useState<"idle" | "saving" | "saved">("idle");

  useEffect(() => {
    void getConfigurationSnapshot()
      .then(setConfiguration)
      .catch((cause: unknown) =>
        setTestState({
          status: "error",
          message: cause instanceof Error ? cause.message : String(cause),
        }),
      );
  }, []);

  const disarmed = mode === "DISARMED";
  const result = testState.status === "success" ? testState.result : null;

  function resetForm() {
    setEditingId(null);
    setName("Primary Global Caché");
    setHost("");
    setPort(4998);
    setEnabled(true);
    setTestState({ status: "idle" });
    setSaveState("idle");
  }

  function editDevice(deviceId: string) {
    const device = configuration?.config.devices.find((item) => item.id === deviceId);
    if (!device) {
      return;
    }
    setEditingId(device.id);
    setName(device.name);
    setHost(device.host);
    setPort(device.port);
    setEnabled(device.enabled);
    setTestState({ status: "idle" });
    setSaveState("idle");
  }

  async function testConnection(event: FormEvent) {
    event.preventDefault();
    setTestState({ status: "testing" });
    setSaveState("idle");
    try {
      const inspection = await testGlobalCacheEndpoint(host, port);
      setTestState({ status: "success", result: inspection });
    } catch (cause: unknown) {
      setTestState({
        status: "error",
        message: cause instanceof Error ? cause.message : String(cause),
      });
    }
  }

  async function saveDevice() {
    if (!configuration || !disarmed || !result) {
      return;
    }
    setSaveState("saving");
    try {
      const existing = editingId
        ? configuration.config.devices.find((device) => device.id === editingId)
        : undefined;
      const device = {
        id: existing?.id ?? `gc-${crypto.randomUUID?.() ?? Date.now()}`,
        name: name.trim(),
        host: host.trim(),
        port,
        enabled,
        discoveryUuid: existing?.discoveryUuid ?? null,
      };
      const next = await commitConfiguration({
        ...configuration.config,
        devices: existing
          ? configuration.config.devices.map((item) => (item.id === existing.id ? device : item))
          : [...configuration.config.devices, device],
      });
      setConfiguration(next);
      setEditingId(device.id);
      setSaveState("saved");
    } catch (cause) {
      setSaveState("idle");
      setTestState({
        status: "error",
        message: cause instanceof Error ? cause.message : String(cause),
      });
    }
  }

  return (
    <div className="page page--devices">
      <div className="page-heading">
        <div>
          <h1>Global Caché</h1>
          <p>Add and edit IP2CC or GC-100 controllers and check their connection status.</p>
        </div>
        <div className="heading-actions">
          <button className="button" type="button" onClick={resetForm} disabled={!disarmed}>
            <Plus aria-hidden="true" />
            New device
          </button>
          <button className="button" type="button" disabled title="AMXB discovery in development">
            <Search aria-hidden="true" />
            Discover on network
          </button>
        </div>
      </div>

      {!disarmed ? (
        <div className="inline-alert">
          <ShieldAlert aria-hidden="true" />
          <span>Disarm the system before adding or editing a device.</span>
        </div>
      ) : null}

      <section className="configured-device-panel">
        <div className="panel-heading">
          <div>
            <span className="eyebrow">Devices configurados</span>
            <h2>Live status</h2>
          </div>
        </div>
        {devices.length ? (
          <div className="configured-device-list">
            {devices.map((device) => (
              <article key={device.id}>
                <header>
                  <div>
                    <strong>{device.name}</strong>
                    <span>
                      {device.host}:{device.port}
                    </span>
                  </div>
                  <button
                    type="button"
                    className="button"
                    onClick={() => editDevice(device.id)}
                    disabled={!disarmed}
                  >
                    <Pencil aria-hidden="true" />
                    Edit
                  </button>
                </header>
                <div className="device-live-status">
                  <StatusDot state={device.connection} />
                  <span>{device.statusLabel}</span>
                </div>
                {device.relays.length ? (
                  <div className="device-relay-chips">
                    {device.relays.map((relay) => (
                      <span key={`${relay.module}:${relay.port}`}>
                        {relay.module}:{relay.port} ·{" "}
                        {relay.state === null ? "?" : relay.state ? "On" : "Off"}
                      </span>
                    ))}
                  </div>
                ) : null}
              </article>
            ))}
          </div>
        ) : (
          <div className="empty-inspection">
            <Network aria-hidden="true" />
            <strong>No devices configured</strong>
            <span>Test the endpoint and add the first Global Caché controller.</span>
          </div>
        )}
      </section>

      <div className="device-layout">
        <section className="device-editor" aria-labelledby="device-editor-title">
          <div className="panel-heading">
            <div>
              <span className="eyebrow">{editingId ? "Edit device" : "New device"}</span>
              <h2 id="device-editor-title">TCP connection</h2>
            </div>
            <Cable aria-hidden="true" />
          </div>

          <form onSubmit={testConnection}>
            <label className="form-field">
              <span>Name</span>
              <input
                value={name}
                onChange={(event) => {
                  setName(event.target.value);
                  setSaveState("idle");
                }}
                disabled={!disarmed}
                required
              />
            </label>
            <div className="form-grid">
              <label className="form-field">
                <span>IPv4 address or hostname</span>
                <input
                  value={host}
                  onChange={(event) => {
                    setHost(event.target.value);
                    setTestState({ status: "idle" });
                    setSaveState("idle");
                  }}
                  autoCapitalize="none"
                  spellCheck={false}
                  disabled={!disarmed}
                  required
                />
              </label>
              <label className="form-field form-field--port">
                <span>Port</span>
                <input
                  type="number"
                  min={1}
                  max={65535}
                  value={port}
                  onChange={(event) => {
                    setPort(event.target.valueAsNumber);
                    setTestState({ status: "idle" });
                    setSaveState("idle");
                  }}
                  disabled={!disarmed}
                  required
                />
              </label>
            </div>
            <label className="commission-check">
              <input
                type="checkbox"
                checked={enabled}
                onChange={(event) => setEnabled(event.target.checked)}
                disabled={!disarmed}
              />
              <span>Enable the device for connection and automation.</span>
            </label>

            <div className="read-only-test-note">
              <Info aria-hidden="true" />
              <span>
                The test runs <code>getversion</code>, <code>getdevices</code>, and{" "}
                <code>getstate</code>. The test leaves relay states unchanged.
              </span>
            </div>

            <button
              className="button button--primary button--full"
              type="submit"
              disabled={!disarmed || !host.trim() || testState.status === "testing"}
            >
              <Network aria-hidden="true" />
              {testState.status === "testing" ? "Testing…" : "Test connection and capabilities"}
            </button>
          </form>

          {testState.status === "error" ? (
            <div className="inline-alert inline-alert--error" role="alert">
              <ShieldAlert aria-hidden="true" />
              <span>{testState.message}</span>
            </div>
          ) : null}
        </section>

        <section className="device-inspection" aria-labelledby="device-inspection-title">
          <div className="panel-heading">
            <div>
              <span className="eyebrow">Resultado seguro</span>
              <h2 id="device-inspection-title">Device identity and ports</h2>
            </div>
          </div>

          {result ? (
            <>
              {result.preview ? (
                <div className="preview-ribbon">Browser preview · simulated data</div>
              ) : null}
              <dl className="inspection-summary">
                <div>
                  <dt>Name</dt>
                  <dd>{name}</dd>
                </div>
                <div>
                  <dt>Resolved address</dt>
                  <dd>{result.resolvedAddress}</dd>
                </div>
                <div>
                  <dt>Version</dt>
                  <dd>{result.version}</dd>
                </div>
                <div>
                  <dt>Relay capability</dt>
                  <dd>{result.relays.length} relays</dd>
                </div>
              </dl>

              <div className="relay-capability-list">
                {result.relays.map((relay) => (
                  <div key={`${relay.module}:${relay.port}`}>
                    <span>
                      Module {relay.module} · Relay {relay.port}
                    </span>
                    <strong>{relay.state ? "On" : "Off"}</strong>
                  </div>
                ))}
              </div>
              <p className="inspection-footnote">
                Saving keeps the device ID and updates its relay outputs.
              </p>
              <button
                className="button button--primary button--full"
                type="button"
                onClick={() => void saveDevice()}
                disabled={!disarmed || saveState === "saving"}
              >
                <Check aria-hidden="true" />
                {saveState === "saving"
                  ? "Saving…"
                  : saveState === "saved"
                    ? "Configuration saved"
                    : editingId
                      ? "Save changes"
                      : "Add to configuration"}
              </button>
            </>
          ) : (
            <div className="empty-inspection">
              <Network aria-hidden="true" />
              <strong>Waiting for a connection test</strong>
              <span>Test the endpoint before saving.</span>
            </div>
          )}
        </section>
      </div>

      <aside className="electrical-warning">
        <ShieldAlert aria-hidden="true" />
        <div>
          <strong>Low-voltage dry contact</strong>
          <span>
            Keep mains voltage away from these contacts. For larger loads or mains voltage, use an
            external relay or contactor specified by a qualified professional.
          </span>
        </div>
      </aside>
    </div>
  );
}
