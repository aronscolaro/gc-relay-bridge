import { Crosshair, Pause, RotateCcw } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  clearArtNetMonitorHighlights,
  getArtNetMonitorSnapshot,
  listArtNetInterfaces,
  startArtNetMonitor,
} from "../../lib/bridge";
import type { ArtNetMonitorSnapshot, ArtNetNetworkInterface } from "../../types/artnet";

const EMPTY_CHANNELS = Array.from({ length: 512 }, (_, index) => ({
  channel: index + 1,
  value: null,
  lastDelta: 0,
  changedAgoMs: null,
  sampledAgoMs: null,
}));

function formatAge(ageMs: number | null | undefined) {
  if (ageMs === null || ageMs === undefined) {
    return "Sem amostra";
  }
  if (ageMs < 1_000) {
    return `${ageMs} ms`;
  }
  return `${(ageMs / 1_000).toFixed(1)} s`;
}

export function ArtNetMonitorPage() {
  const [interfaces, setInterfaces] = useState<ArtNetNetworkInterface[]>([]);
  const [selectedIpv4, setSelectedIpv4] = useState("");
  const [portAddress, setPortAddress] = useState(1);
  const [snapshot, setSnapshot] = useState<ArtNetMonitorSnapshot | null>(null);
  const [identifyActive, setIdentifyActive] = useState(true);
  const [frozen, setFrozen] = useState(false);
  const [selectedChannel, setSelectedChannel] = useState(128);
  const [error, setError] = useState<string | null>(null);
  const frozenRef = useRef(false);
  const requestActiveRef = useRef(false);

  useEffect(() => {
    frozenRef.current = frozen;
  }, [frozen]);

  const start = useCallback(async (ipv4: string, address: number) => {
    if (!ipv4) {
      return;
    }
    setError(null);
    try {
      const next = await startArtNetMonitor(ipv4, address);
      setSnapshot(next);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    }
  }, []);

  useEffect(() => {
    let active = true;
    listArtNetInterfaces()
      .then((nextInterfaces) => {
        if (!active) {
          return;
        }
        setInterfaces(nextInterfaces);
        const preferred =
          nextInterfaces.find((networkInterface) => !networkInterface.loopback) ??
          nextInterfaces[0];
        if (preferred) {
          setSelectedIpv4(preferred.ipv4);
          void start(preferred.ipv4, portAddress);
        } else {
          setError("Nenhuma interface IPv4 foi encontrada neste computador.");
        }
      })
      .catch((cause) => {
        if (active) {
          setError(cause instanceof Error ? cause.message : String(cause));
        }
      });
    return () => {
      active = false;
    };
  }, [portAddress, start]);

  useEffect(() => {
    const timer = window.setInterval(() => {
      if (requestActiveRef.current) {
        return;
      }
      requestActiveRef.current = true;
      getArtNetMonitorSnapshot()
        .then((next) => {
          if (!frozenRef.current) {
            setSnapshot(next);
          }
        })
        .catch((cause) => {
          setError(cause instanceof Error ? cause.message : String(cause));
        })
        .finally(() => {
          requestActiveRef.current = false;
        });
    }, 100);
    return () => window.clearInterval(timer);
  }, []);

  const channels = snapshot?.channels ?? EMPTY_CHANNELS;
  const selected = channels[selectedChannel - 1] ?? EMPTY_CHANNELS[selectedChannel - 1];
  const selectedValue = selected.value;
  const movingChannels = useMemo(
    () =>
      (snapshot?.movingChannels ?? [])
        .map((channel) => channels[channel - 1])
        .filter((channel) => channel !== undefined),
    [channels, snapshot?.movingChannels],
  );
  const net = (portAddress >> 8) & 0x7f;
  const subNet = (portAddress >> 4) & 0x0f;
  const universe = portAddress & 0x0f;

  const handleInterfaceChange = (ipv4: string) => {
    setSelectedIpv4(ipv4);
    void start(ipv4, portAddress);
  };

  const handlePortAddressCommit = () => {
    void start(selectedIpv4, portAddress);
  };

  const handleClear = () => {
    clearArtNetMonitorHighlights()
      .then((next) => setSnapshot(next))
      .catch((cause) => setError(cause instanceof Error ? cause.message : String(cause)));
  };

  return (
    <div className="page page--artnet">
      <div className="artnet-toolbar">
        <div className="field field--wide">
          <label htmlFor="artnet-interface">Interface</label>
          <select
            id="artnet-interface"
            value={selectedIpv4}
            onChange={(event) => handleInterfaceChange(event.target.value)}
          >
            {interfaces.map((networkInterface) => (
              <option key={networkInterface.id} value={networkInterface.ipv4}>
                {networkInterface.name} — {networkInterface.ipv4}
              </option>
            ))}
          </select>
        </div>
        <div className="field">
          <label htmlFor="port-address">Port-Address</label>
          <input
            id="port-address"
            min="0"
            max="32767"
            type="number"
            value={portAddress}
            onChange={(event) => {
              const next = Number(event.target.value);
              if (Number.isInteger(next) && next >= 0 && next <= 32767) {
                setPortAddress(next);
              }
            }}
            onBlur={handlePortAddressCommit}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                handlePortAddressCommit();
              }
            }}
          />
        </div>
        <div className="field field--small">
          <label htmlFor="net">Net</label>
          <input id="net" value={net} readOnly />
        </div>
        <div className="field field--small">
          <label htmlFor="subnet">Sub-Net</label>
          <input id="subnet" value={subNet} readOnly />
        </div>
        <div className="field field--small">
          <label htmlFor="universe">Universe</label>
          <input id="universe" value={universe} readOnly />
        </div>
        <div className="live-rate">
          <span>{snapshot?.running ? "Recebendo" : "Aguardando"}</span>
          <strong>{Math.round(snapshot?.rateHz ?? 0)} Hz</strong>
        </div>
        <div className="toolbar-actions">
          <button
            className={identifyActive ? "button button--primary" : "button"}
            type="button"
            aria-pressed={identifyActive}
            onClick={() => setIdentifyActive((value) => !value)}
          >
            <Crosshair aria-hidden="true" />
            Identificar
          </button>
          <button
            className={frozen ? "button button--active" : "button"}
            type="button"
            aria-pressed={frozen}
            onClick={() => setFrozen((value) => !value)}
          >
            <Pause aria-hidden="true" />
            {frozen ? "Continuar" : "Congelar"}
          </button>
          <button className="button" type="button" onClick={handleClear}>
            <RotateCcw aria-hidden="true" />
            Limpar
          </button>
        </div>
      </div>

      {error ? <div className="inline-alert inline-alert--error">{error}</div> : null}
      {snapshot?.preview ? (
        <div className="inline-alert">
          Prévia de interface: os valores abaixo são simulados e não acionam relés.
        </div>
      ) : null}

      <div className="artnet-layout">
        <section className="channel-grid-region" aria-label="Monitor dos 512 canais">
          <div className="channel-grid">
            {channels.map((channel) => {
              const value = channel.value;
              const intensity = (value ?? 0) / 255;
              const isSelected = selectedChannel === channel.channel;
              const moving = channel.changedAgoMs !== null && channel.changedAgoMs <= 5_000;
              return (
                <button
                  className={`channel-cell ${value ? "has-value" : ""} ${moving ? "is-moving" : ""} ${isSelected ? "is-selected" : ""}`}
                  type="button"
                  key={channel.channel}
                  style={
                    value
                      ? ({
                          "--channel-intensity": Math.max(0.18, intensity * 0.72),
                        } as React.CSSProperties)
                      : undefined
                  }
                  onClick={() => setSelectedChannel(channel.channel)}
                  aria-label={`Canal ${channel.channel}, valor ${value ?? "sem amostra"}`}
                >
                  <span>{channel.channel}</span>
                  <strong>{value ?? "—"}</strong>
                </button>
              );
            })}
          </div>
        </section>

        <aside className="artnet-inspector">
          <section>
            <h2>Fonte ativa</h2>
            <dl>
              <div>
                <dt>IP</dt>
                <dd className="accent-value">{snapshot?.source?.ipv4 ?? "Aguardando"}</dd>
              </div>
              <div>
                <dt>Physical</dt>
                <dd>{snapshot?.source?.physical ?? "—"}</dd>
              </div>
              <div>
                <dt>Sequência</dt>
                <dd>{snapshot?.source?.sequence ?? "—"}</dd>
              </div>
              <div>
                <dt>Pacotes/s</dt>
                <dd>{Math.round(snapshot?.rateHz ?? 0)}</dd>
              </div>
              <div>
                <dt>Gaps / inválidos</dt>
                <dd>
                  {snapshot?.metrics.sequenceGaps ?? 0} / {snapshot?.metrics.invalidDatagrams ?? 0}
                </dd>
              </div>
              <div>
                <dt>Datagramas / ArtDmx</dt>
                <dd>
                  {snapshot?.metrics.datagramsTotal ?? 0} / {snapshot?.metrics.acceptedDmx ?? 0}
                </dd>
              </div>
              <div>
                <dt>Idade</dt>
                <dd>{formatAge(snapshot?.source?.packetAgeMs)}</dd>
              </div>
              <div>
                <dt>Política</dt>
                <dd className="accent-value">AUTO LOCK</dd>
              </div>
            </dl>
          </section>

          <section>
            <h2>Canal selecionado</h2>
            <dl>
              <div>
                <dt>Canal</dt>
                <dd>{selectedChannel}</dd>
              </div>
              <div>
                <dt>Valor raw</dt>
                <dd>{selectedValue ?? "Sem amostra"}</dd>
              </div>
              <div>
                <dt>Percentual</dt>
                <dd>
                  {selectedValue === null ? "—" : `${Math.round((selectedValue / 255) * 100)}%`}
                </dd>
              </div>
              <div>
                <dt>Última amostra</dt>
                <dd>{formatAge(selected.sampledAgoMs)}</dd>
              </div>
            </dl>
          </section>

          <section>
            <h2>Canais em movimento</h2>
            {movingChannels.length === 0 ? (
              <p className="empty-copy">Mova um fader para identificar o canal.</p>
            ) : null}
            {movingChannels.slice(0, 5).map((channel, index) => (
              <button
                className="moving-channel"
                type="button"
                key={channel.channel}
                onClick={() => setSelectedChannel(channel.channel)}
              >
                <span>{index + 1}</span>
                <div>
                  <strong>Canal {channel.channel}</strong>
                  <progress max="255" value={channel.value ?? 0} />
                </div>
                <b>{channel.value ?? "—"}</b>
              </button>
            ))}
            <button className="button button--primary button--full" type="button">
              Criar regra do canal
            </button>
          </section>
        </aside>
      </div>

      <footer className="artnet-statusbar">
        <span>Modo: {identifyActive ? "Identificar ativo" : "Monitor"}</span>
        <span>
          Port-Address {portAddress} · Net {net} · Sub-Net {subNet} · Universe {universe}
        </span>
        <span>{frozen ? "Visualização congelada; motor continua ativo" : "Snapshot a 10 Hz"}</span>
      </footer>
    </div>
  );
}
