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
          <p>Capture CC ou Note sem disparar nenhum relé durante o Learn.</p>
        </div>
        <button className="button" type="button" onClick={refreshPorts}>
          <RefreshCw aria-hidden="true" />
          Atualizar portas
        </button>
      </header>

      {error ? <div className="inline-alert inline-alert--error">{error}</div> : null}
      {snapshot?.preview ? (
        <div className="preview-ribbon">
          Prévia do navegador · a porta e as mensagens MIDI abaixo são simuladas.
        </div>
      ) : null}

      <div className="midi-layout">
        <section className="midi-connection-panel">
          <div className="panel-heading">
            <div>
              <span className="eyebrow">1 · Porta de entrada</span>
              <h2>Conexão MIDI</h2>
            </div>
            <Music2 aria-hidden="true" />
          </div>
          <label className="form-field">
            <span>Porta</span>
            <select
              value={selectedPortId}
              onChange={(event) => setSelectedPortId(event.target.value)}
            >
              {ports.length === 0 ? <option value="">Nenhuma porta encontrada</option> : null}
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
            Conectar entrada
          </button>
          <dl className="midi-stats">
            <div>
              <dt>Status</dt>
              <dd className={connected ? "accent-value" : ""}>
                {connected ? "Conectada" : "Desconectada"}
              </dd>
            </div>
            <div>
              <dt>Porta ativa</dt>
              <dd>{snapshot?.selectedPort?.name ?? "Nenhuma"}</dd>
            </div>
            <div>
              <dt>Mensagens elegíveis</dt>
              <dd>{snapshot?.forwardedMessages ?? 0}</dd>
            </div>
            <div>
              <dt>Ruído ignorado</dt>
              <dd>{snapshot?.ignoredMessages ?? 0}</dd>
            </div>
          </dl>
        </section>

        <section className="midi-learn-panel">
          <div className="panel-heading">
            <div>
              <span className="eyebrow">2 · Identidade do controle</span>
              <h2>MIDI Learn</h2>
            </div>
            <Radio aria-hidden="true" />
          </div>

          {snapshot?.learn.phase === "idle" && !confirmed ? (
            <div className="midi-learn-empty">
              <Radio aria-hidden="true" />
              <strong>Pronto para aprender</strong>
              <span>
                O primeiro CC 0–119 ou Note On será apresentado para confirmação. Clock, SysEx,
                transporte e Active Sensing são ignorados.
              </span>
              <button
                className="button button--primary"
                type="button"
                disabled={!connected}
                onClick={arm}
              >
                Iniciar Learn · 15 s
              </button>
            </div>
          ) : null}

          {snapshot?.learn.phase === "armed" ? (
            <div className="midi-learn-waiting" aria-live="polite">
              <span className="learn-pulse" aria-hidden="true" />
              <strong>Aguardando controle MIDI</strong>
              <b>{seconds} s</b>
              <p>Mova um knob/fader ou pressione uma nota.</p>
              <button
                className="button"
                type="button"
                onClick={() => cancelMidiLearn().then(setSnapshot)}
              >
                <X aria-hidden="true" />
                Cancelar
              </button>
            </div>
          ) : null}

          {candidate ? (
            <div className="midi-candidate">
              <span className="eyebrow">Candidato capturado · evento não encaminhado</span>
              <h3>{kindLabels[candidate.event.kind]}</h3>
              <dl>
                <div>
                  <dt>Porta</dt>
                  <dd>{candidate.port.name}</dd>
                </div>
                <div>
                  <dt>Canal</dt>
                  <dd>{candidate.event.channel}</dd>
                </div>
                <div>
                  <dt>{candidate.event.kind === "controlChange" ? "Controller" : "Note"}</dt>
                  <dd>{candidate.event.number}</dd>
                </div>
                <div>
                  <dt>Valor recebido</dt>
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
                  Tentar novamente
                </button>
                <button className="button button--primary" type="button" onClick={confirm}>
                  <Check aria-hidden="true" />
                  Confirmar controle
                </button>
              </div>
            </div>
          ) : null}

          {snapshot?.learn.phase === "timedOut" ? (
            <div className="midi-learn-empty">
              <strong>Tempo esgotado</strong>
              <span>Nenhuma mensagem elegível foi capturada.</span>
              <button
                className="button button--primary"
                type="button"
                onClick={() => retryMidiLearn().then(setSnapshot)}
              >
                Tentar novamente
              </button>
            </div>
          ) : null}

          {confirmed ? (
            <div className="midi-confirmed">
              <Check aria-hidden="true" />
              <div>
                <strong>Controle confirmado</strong>
                <span>
                  {kindLabels[confirmed.event.kind]} · canal {confirmed.event.channel} ·{" "}
                  {confirmed.event.number}
                </span>
              </div>
              <button className="button" type="button" onClick={arm}>
                Aprender outro
              </button>
            </div>
          ) : null}
        </section>

        <section className="midi-monitor-panel">
          <div className="panel-heading">
            <div>
              <span className="eyebrow">Monitor</span>
              <h2>Mensagens recentes</h2>
            </div>
          </div>
          <div className="midi-message-list">
            {(snapshot?.recentMessages ?? []).length === 0 ? (
              <p className="empty-copy">Nenhuma mensagem elegível recebida.</p>
            ) : null}
            {(snapshot?.recentMessages ?? []).slice(0, 12).map((message, index) => (
              <div key={`${message.receivedAgoMs}-${index}`}>
                <span>{kindLabels[message.event.kind]}</span>
                <strong>Ch {message.event.channel}</strong>
                <b>{message.event.number}</b>
                <em>{message.event.value}</em>
                <small>{message.capturedByLearn ? "capturada" : "monitorada"}</small>
              </div>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
}
