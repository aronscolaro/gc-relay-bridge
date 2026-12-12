import { Download, Network, Save, Upload } from "lucide-react";
import { useEffect, useState } from "react";
import {
  commitConfiguration,
  commitConfigurationImport,
  exportConfiguration,
  getConfigurationSnapshot,
  listArtNetInterfaces,
  previewConfigurationImport,
} from "../../lib/bridge";
import type { ArtNetNetworkInterface } from "../../types/artnet";
import type { AppConfig, ConfigImportPreview, ConfigurationSnapshot } from "../../types/config";

export function SettingsPage() {
  const [snapshot, setSnapshot] = useState<ConfigurationSnapshot | null>(null);
  const [draft, setDraft] = useState<AppConfig | null>(null);
  const [interfaces, setInterfaces] = useState<ArtNetNetworkInterface[]>([]);
  const [importRaw, setImportRaw] = useState("");
  const [preview, setPreview] = useState<ConfigImportPreview | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void Promise.all([getConfigurationSnapshot(), listArtNetInterfaces()])
      .then(([configuration, availableInterfaces]) => {
        setSnapshot(configuration);
        setDraft(configuration.config);
        setInterfaces(availableInterfaces);
      })
      .catch((cause) => setError(cause instanceof Error ? cause.message : String(cause)));
  }, []);

  const disarmed = snapshot?.mode === "DISARMED";

  async function save() {
    if (!draft) return;
    setError(null);
    try {
      const next = await commitConfiguration(draft);
      setSnapshot(next);
      setDraft(next.config);
      setMessage("Configuration validated and saved atomically.");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  }

  async function downloadExport() {
    const raw = await exportConfiguration();
    const blob = new Blob([raw], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = "gc-relay-bridge-config.json";
    anchor.click();
    URL.revokeObjectURL(url);
  }

  async function inspectImport() {
    setError(null);
    try {
      setPreview(await previewConfigurationImport(importRaw));
    } catch (cause) {
      setPreview(null);
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  }

  async function applyImport() {
    setError(null);
    try {
      const next = await commitConfigurationImport(importRaw);
      setSnapshot(next);
      setDraft(next.config);
      setPreview(null);
      setImportRaw("");
      setMessage("Import validated and applied in Disarmed mode.");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  }

  if (!snapshot || !draft) {
    return <div className="page">Loading settings…</div>;
  }

  return (
    <div className="page settings-page">
      <header className="page-heading">
        <div>
          <span className="eyebrow">Storage and runtime</span>
          <h1>Settings</h1>
          <p>Select a network interface, change local preferences, and manage JSON backups.</p>
        </div>
        <span className="safe-mode-note">{snapshot.dataDirectory}</span>
      </header>

      {!disarmed ? (
        <div className="inline-alert">Disarm the system before saving changes.</div>
      ) : null}
      {error ? <div className="inline-alert">{error}</div> : null}
      {message ? <div className="preview-ribbon">{message}</div> : null}

      <div className="settings-grid">
        <section className="output-editor">
          <div className="panel-heading">
            <div>
              <span className="eyebrow">Rede</span>
              <h2>Art-Net interface</h2>
            </div>
            <Network aria-hidden="true" />
          </div>
          <label className="form-field">
            <span>Saved IPv4 interface</span>
            <select
              value={draft.network.selectedIpv4InterfaceId ?? ""}
              disabled={!disarmed}
              onChange={(event) =>
                setDraft({
                  ...draft,
                  network: {
                    ...draft.network,
                    selectedIpv4InterfaceId: event.target.value || null,
                  },
                })
              }
            >
              <option value="">None · Art-Net engine stopped</option>
              {interfaces.map((networkInterface) => (
                <option key={networkInterface.id} value={networkInterface.id}>
                  {networkInterface.name} · {networkInterface.ipv4}
                  {networkInterface.loopback ? " · loopback" : ""}
                </option>
              ))}
            </select>
          </label>
          <label className="commission-check">
            <input
              type="checkbox"
              checked={draft.runtimePreferences.startWithUser}
              disabled={!disarmed}
              onChange={(event) =>
                setDraft({
                  ...draft,
                  runtimePreferences: {
                    ...draft.runtimePreferences,
                    startWithUser: event.target.checked,
                  },
                })
              }
            />
            <span>Start GC Relay Bridge when the user signs in.</span>
          </label>
          <label className="commission-check">
            <input
              type="checkbox"
              checked={draft.runtimePreferences.closeToTray}
              disabled={!disarmed}
              onChange={(event) =>
                setDraft({
                  ...draft,
                  runtimePreferences: {
                    ...draft.runtimePreferences,
                    closeToTray: event.target.checked,
                  },
                })
              }
            />
            <span>Keep the engine running in the tray when the window closes.</span>
          </label>
          <button
            className="button button--primary"
            type="button"
            disabled={!disarmed}
            onClick={save}
          >
            <Save aria-hidden="true" />
            Validate and save
          </button>
        </section>

        <section className="output-editor">
          <div className="panel-heading">
            <div>
              <span className="eyebrow">Portable backup</span>
              <h2>Import and export</h2>
            </div>
          </div>
          <button className="button" type="button" onClick={downloadExport}>
            <Download aria-hidden="true" />
            Export JSON
          </button>
          <label className="form-field">
            <span>JSON to import</span>
            <textarea
              rows={10}
              value={importRaw}
              disabled={!disarmed}
              onChange={(event) => {
                setImportRaw(event.target.value);
                setPreview(null);
              }}
              placeholder="Paste an exported configuration here…"
            />
          </label>
          <div className="button-row">
            <button
              className="button"
              type="button"
              disabled={!disarmed || !importRaw.trim()}
              onClick={inspectImport}
            >
              <Upload aria-hidden="true" />
              Validate import
            </button>
            <button
              className="button button--primary"
              type="button"
              disabled={!disarmed || !preview}
              onClick={applyImport}
            >
              Aplicar
            </button>
          </div>
          {preview ? (
            <div className="read-only-test-note">
              Devices {preview.devicesBefore} → {preview.devicesAfter}; outputs{" "}
              {preview.outputsBefore} → {preview.outputsAfter}; regras {preview.rulesBefore} →{" "}
              {preview.rulesAfter}.
            </div>
          ) : null}
        </section>
      </div>
    </div>
  );
}
