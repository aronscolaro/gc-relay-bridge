import { Check, Music2, Radio, RefreshCw, X } from "lucide-react";
import { useEffect, useState } from "react";
import {
  armMidiLearn,
  cancelMidiLearn,
  confirmMidiLearn,
  connectMidiPort,
  getMidiSnapshot,
  listMidiPorts,
  retryMidiLearn,
} from "../../lib/bridge";
import type {
  MidiLearnCandidate,
  MidiMessageKind,
  MidiPortDescriptor,
  MidiRuntimeSnapshot,
} from "../../types/midi";

const kindLabels: Record<MidiMessageKind, string> = {
  controlChange: "Control Change",
  noteOn: "Note On",
  noteOff: "Note Off",
};

export function MidiPage() {
  const [ports, setPorts] = useState<MidiPortDescriptor[]>([]);
  const [selectedPortId, setSelectedPortId] = useState("");
  const [snapshot, setSnapshot] = useState<MidiRuntimeSnapshot | null>(null);
  const [confirmed, setConfirmed] = useState<MidiLearnCandidate | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refreshPorts = () => {
    setError(null);
    listMidiPorts()
      .then((nextPorts) => {
        setPorts(nextPorts);
        if (nextPorts[0] && !nextPorts.some((port) => port.id === selectedPortId)) {
          setSelectedPortId(nextPorts[0].id);
        }
      })
      .catch((cause) => setError(cause instanceof Error ? cause.message : String(cause)));
  };

  useEffect(() => {
    refreshPorts();
    // Port discovery is explicit after initial load to avoid changing the operator selection.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const timer = window.setInterval(() => {
      getMidiSnapshot()
        .then(setSnapshot)
        .catch((cause) => setError(cause instanceof Error ? cause.message : String(cause)));
    }, 100);
    return () => window.clearInterval(timer);
  }, []);

  const connect = () => {
    if (!selectedPortId) {
      return;
    }
    setError(null);
    connectMidiPort(selectedPortId)
      .then(setSnapshot)
      .catch((cause) => setError(cause instanceof Error ? cause.message : String(cause)));
  };

  const arm = () => {
    setConfirmed(null);
    armMidiLearn()
      .then(setSnapshot)
      .catch((cause) => setError(cause instanceof Error ? cause.message : String(cause)));
  };

  const confirm = () => {
    confirmMidiLearn()
      .then((candidate) => {
        setConfirmed(candidate);
        return getMidiSnapshot();
      })
      .then(setSnapshot)
      .catch((cause) => setError(cause instanceof Error ? cause.message : String(cause)));
  };

  const candidate = snapshot?.learn.candidate;
  const connected = snapshot?.connectionStatus === "connected";
  const seconds = Math.max(0, Math.ceil((snapshot?.learn.remainingMs ?? 0) / 1_000));

  return (
    <div className="page midi-page">
      <header className="page-heading">
        <div>
          <span className="eyebrow">Entrada e aprendizado</span>
          <h1>MIDI</h1>
          <p>Capture a CC or Note message in Learn mode without triggering a relay.</p>
        </div>
        <button className="button" type="button" onClick={refreshPorts}>
          <RefreshCw aria-hidden="true" />
          Refresh ports
        </button>
      </header>

      {error ? <div className="inline-alert inline-alert--error">{error}</div> : null}
      {snapshot?.preview ? (
        <div className="preview-ribbon">
          Browser preview · the MIDI port and messages are simulated.
        </div>
      ) : null}

      <div className="midi-layout">
        <section className="midi-connection-panel">
          <div className="panel-heading">
            <div>
              <span className="eyebrow">1 · Port de entrada</span>
              <h2>MIDI connection</h2>
            </div>
            <Music2 aria-hidden="true" />
          </div>
          <label className="form-field">
            <span>Port</span>
            <select
              value={selectedPortId}
              onChange={(event) => setSelectedPortId(event.target.value)}
            >
              {ports.length === 0 ? <option value="">No ports found</option> : null}
              {ports.map((port) => (
                <option key={port.id} value={port.id}>
                  {port.name}
                  {port.duplicateName ? " · nome duplicado" : ""}
                </option>
              ))}
            </select>
          </label>
          <button
            className="button button--primary button--full"
            type="button"
            disabled={!selectedPortId}
            onClick={connect}
          >
            Connect input
          </button>
          <dl className="midi-stats">
            <div>
              <dt>Status</dt>
              <dd className={connected ? "accent-value" : ""}>
                {connected ? "Conectada" : "Desconectada"}
              </dd>
            </div>
            <div>
              <dt>Active port</dt>
              <dd>{snapshot?.selectedPort?.name ?? "None"}</dd>
            </div>
            <div>
              <dt>Eligible messages</dt>
              <dd>{snapshot?.forwardedMessages ?? 0}</dd>
            </div>
            <div>
              <dt>Ignored messages</dt>
              <dd>{snapshot?.ignoredMessages ?? 0}</dd>
            </div>
          </dl>
        </section>

        <section className="midi-learn-panel">
          <div className="panel-heading">
            <div>
              <span className="eyebrow">2 · Control identity</span>
              <h2>MIDI Learn</h2>
            </div>
            <Radio aria-hidden="true" />
          </div>

          {snapshot?.learn.phase === "idle" && !confirmed ? (
            <div className="midi-learn-empty">
              <Radio aria-hidden="true" />
              <strong>Ready to learn</strong>
              <span>
                Confirm the first CC 0–119 or Note On captured. Learn ignores Clock, SysEx,
                transport, and Active Sensing.
              </span>
              <button
                className="button button--primary"
                type="button"
                disabled={!connected}
                onClick={arm}
              >
                Start Learn · 15 s
              </button>
            </div>
          ) : null}

          {snapshot?.learn.phase === "armed" ? (
            <div className="midi-learn-waiting" aria-live="polite">
              <span className="learn-pulse" aria-hidden="true" />
              <strong>Waiting for MIDI input</strong>
              <b>{seconds} s</b>
              <p>Move a knob or fader, or press a note.</p>
              <button
                className="button"
                type="button"
                onClick={() => cancelMidiLearn().then(setSnapshot)}
              >
                <X aria-hidden="true" />
                Cancel
              </button>
            </div>
          ) : null}

          {candidate ? (
            <div className="midi-candidate">
              <span className="eyebrow">Candidate captured · event not forwarded</span>
              <h3>{kindLabels[candidate.event.kind]}</h3>
              <dl>
                <div>
                  <dt>Port</dt>
                  <dd>{candidate.port.name}</dd>
                </div>
                <div>
                  <dt>Channel</dt>
                  <dd>{candidate.event.channel}</dd>
                </div>
                <div>
                  <dt>{candidate.event.kind === "controlChange" ? "Controller" : "Note"}</dt>
                  <dd>{candidate.event.number}</dd>
                </div>
                <div>
                  <dt>Received value</dt>
                  <dd>{candidate.event.value}</dd>
                </div>
              </dl>
              <div className="candidate-actions">
                <button
                  className="button"
                  type="button"
                  onClick={() => retryMidiLearn().then(setSnapshot)}
                >
                  <RefreshCw aria-hidden="true" />
                  Try again
                </button>
                <button className="button button--primary" type="button" onClick={confirm}>
                  <Check aria-hidden="true" />
                  Confirm control
                </button>
              </div>
            </div>
          ) : null}

          {snapshot?.learn.phase === "timedOut" ? (
            <div className="midi-learn-empty">
              <strong>Timed out</strong>
              <span>No eligible message was captured.</span>
              <button
                className="button button--primary"
                type="button"
                onClick={() => retryMidiLearn().then(setSnapshot)}
              >
                Try again
              </button>
            </div>
          ) : null}

          {confirmed ? (
            <div className="midi-confirmed">
              <Check aria-hidden="true" />
              <div>
                <strong>Control confirmed</strong>
                <span>
                  {kindLabels[confirmed.event.kind]} · canal {confirmed.event.channel} ·{" "}
                  {confirmed.event.number}
                </span>
              </div>
              <button className="button" type="button" onClick={arm}>
                Learn another control
              </button>
            </div>
          ) : null}
        </section>

        <section className="midi-monitor-panel">
          <div className="panel-heading">
            <div>
              <span className="eyebrow">Monitor</span>
              <h2>Recent messages</h2>
            </div>
          </div>
          <div className="midi-message-list">
            {(snapshot?.recentMessages ?? []).length === 0 ? (
              <p className="empty-copy">No eligible messages received.</p>
            ) : null}
            {(snapshot?.recentMessages ?? []).slice(0, 12).map((message, index) => (
              <div key={`${message.receivedAgoMs}-${index}`}>
                <span>{kindLabels[message.event.kind]}</span>
                <strong>Ch {message.event.channel}</strong>
                <b>{message.event.number}</b>
                <em>{message.event.value}</em>
                <small>{message.capturedByLearn ? "captured" : "monitored"}</small>
              </div>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
}
