import { Archive, RefreshCw } from "lucide-react";
import { useEffect, useState } from "react";
import {
  createSupportPackage,
  getArtNetMonitorSnapshot,
  getBootstrapSnapshot,
  getConfigurationSnapshot,
  getMidiSnapshot,
} from "../../lib/bridge";
import type { ArtNetMonitorSnapshot } from "../../types/artnet";
import type { ConfigurationSnapshot } from "../../types/config";
import type { MidiRuntimeSnapshot } from "../../types/midi";
import type { SystemSnapshot } from "../../types/runtime";

export function DiagnosticsPage() {
  const [system, setSystem] = useState<SystemSnapshot | null>(null);
  const [artnet, setArtNet] = useState<ArtNetMonitorSnapshot | null>(null);
  const [midi, setMidi] = useState<MidiRuntimeSnapshot | null>(null);
  const [configuration, setConfiguration] = useState<ConfigurationSnapshot | null>(null);
  const [includeConfig, setIncludeConfig] = useState(true);
  const [packagePath, setPackagePath] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = () =>
    Promise.all([
      getBootstrapSnapshot(),
      getArtNetMonitorSnapshot(),
      getMidiSnapshot(),
      getConfigurationSnapshot(),
    ])
      .then(([nextSystem, nextArtNet, nextMidi, nextConfiguration]) => {
        setSystem(nextSystem);
        setArtNet(nextArtNet);
        setMidi(nextMidi);
        setConfiguration(nextConfiguration);
      })
      .catch((cause) => setError(cause instanceof Error ? cause.message : String(cause)));

  useEffect(() => {
    void refresh();
    const timer = window.setInterval(() => void refresh(), 1_000);
    return () => window.clearInterval(timer);
  }, []);

  async function createPackage() {
    setError(null);
    try {
      setPackagePath(await createSupportPackage(includeConfig));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  }

  return (
    <div className="page diagnostics-page">
      <header className="page-heading">
        <div>
          <span className="eyebrow">Local health</span>
          <h1>Diagnostics</h1>
          <p>Application metrics, recovery state, and a support package without credentials.</p>
        </div>
        <button className="button" type="button" onClick={() => void refresh()}>
          <RefreshCw aria-hidden="true" />
          Atualizar
        </button>
      </header>
      {error ? <div className="inline-alert">{error}</div> : null}

      <div className="diagnostic-cards">
        <article>
          <span>Global Caché</span>
          <strong>
            {system?.connectivity.globalCacheOnline ?? 0}/
            {system?.connectivity.globalCacheTotal ?? 0}
          </strong>
          <small>ready sessions</small>
        </article>
        <article>
          <span>Art-Net</span>
          <strong>{artnet?.rateHz.toFixed(0) ?? "0"} Hz</strong>
          <small>
            {artnet?.metrics.acceptedDmx ?? 0} valid · {artnet?.metrics.invalidDatagrams ?? 0}{" "}
            invalid
          </small>
        </article>
        <article>
          <span>MIDI</span>
          <strong>{midi?.connectionStatus ?? "disconnected"}</strong>
          <small>{midi?.forwardedMessages ?? 0} forwarded events</small>
        </article>
        <article>
          <span>Recovery</span>
          <strong>{configuration?.recoveryPendingOutputIds.length ?? 0}</strong>
          <small>
            config {configuration?.configRecoverySource ?? "—"} · safety{" "}
            {configuration?.safetyRecoverySource ?? "—"}
          </small>
        </article>
      </div>

      <section className="output-editor support-panel">
        <div className="panel-heading">
          <div>
            <span className="eyebrow">Atendimento</span>
            <h2>Support ZIP</h2>
          </div>
          <Archive aria-hidden="true" />
        </div>
        <label className="commission-check">
          <input
            type="checkbox"
            checked={includeConfig}
            onChange={(event) => setIncludeConfig(event.target.checked)}
          />
          <span>Include the JSON configuration. The separate safety state stays local.</span>
        </label>
        <button className="button button--primary" type="button" onClick={createPackage}>
          Create support package
        </button>
        {packagePath ? <div className="read-only-test-note">{packagePath}</div> : null}
      </section>
    </div>
  );
}
