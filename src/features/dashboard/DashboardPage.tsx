import { Cable, Music2, RadioTower } from "lucide-react";
import { StatusDot } from "../../components/StatusDot";
import type {
  ActivityEntry,
  ActivityLevel,
  ConnectionState,
  RelayOutputSnapshot,
  SystemSnapshot,
} from "../../types/runtime";

interface DashboardPageProps {
  snapshot: SystemSnapshot;
  onOverride: (outputId: string, manualOverride: "AUTO" | "FORCE_ON" | "FORCE_OFF") => void;
  onAcknowledgeRecovery: (outputId: string) => void;
  onCommissioningTest: (outputId: string, outputName: string, target: boolean) => void;
}

const connectionLabels: Record<ConnectionState, string> = {
  connected: "Conectado",
  disconnected: "Desconectado",
  waiting: "Aguardando",
  error: "Erro",
};

const activityLabels: Record<ActivityLevel, string> = {
  INFO: "INFO",
  WARNING: "AVISO",
  ERROR: "ERRO",
};

function BooleanState({ value }: { value: boolean | null }) {
  const label = value === null ? "Desconhecido" : value ? "On" : "Off";
  const state = value === null ? "unknown" : value ? "connected" : "disconnected";

  return (
    <span className="inline-status">
      <StatusDot state={state} />
      {label}
    </span>
  );
}

function OutputRow({
  output,
  mode,
  onOverride,
  onAcknowledgeRecovery,
  onCommissioningTest,
}: {
  output: RelayOutputSnapshot;
  mode: SystemSnapshot["mode"];
  onOverride: DashboardPageProps["onOverride"];
  onAcknowledgeRecovery: DashboardPageProps["onAcknowledgeRecovery"];
  onCommissioningTest: DashboardPageProps["onCommissioningTest"];
}) {
  const ruleStatus = output.recoveryPending
    ? "warning"
    : output.ruleState === "UNKNOWN"
      ? "unknown"
      : "connected";

  return (
    <tr>
      <td className="output-name">
        <strong>{output.name}</strong>
        <span>{output.sourceLabel}</span>
      </td>
      <td>
        <BooleanState value={output.desired} />
      </td>
      <td>
        <BooleanState value={output.confirmed} />
      </td>
      <td>
        <span className={`rule-state rule-state--${ruleStatus}`}>
          <StatusDot state={ruleStatus} />
          {output.ruleStateLabel}
        </span>
      </td>
      <td className="last-change">
        <span>{output.lastTransitionLabel}</span>
        {mode === "ARMED" ? (
          <span className="output-actions">
            <button type="button" onClick={() => onOverride(output.id, "AUTO")}>
              Auto
            </button>
            <button type="button" onClick={() => onOverride(output.id, "FORCE_ON")}>
              Forçar On
            </button>
            <button type="button" onClick={() => onOverride(output.id, "FORCE_OFF")}>
              Forçar Off
            </button>
          </span>
        ) : null}
        {mode === "COMMISSIONING" ? (
          <span className="output-actions">
            <button type="button" onClick={() => onCommissioningTest(output.id, output.name, true)}>
              Testar On
            </button>
            <button
              type="button"
              onClick={() => onCommissioningTest(output.id, output.name, false)}
            >
              Testar Off
            </button>
          </span>
        ) : null}
        {output.recoveryPending ? (
          <button
            className="recovery-ack"
            type="button"
            onClick={() => onAcknowledgeRecovery(output.id)}
          >
            Reconhecer recuperação
          </button>
        ) : null}
      </td>
    </tr>
  );
}

function ActivityRow({ entry }: { entry: ActivityEntry }) {
  const state =
    entry.level === "ERROR" ? "error" : entry.level === "WARNING" ? "warning" : "connected";

  return (
    <tr>
      <td className="activity-time">{entry.time}</td>
      <td>
        <span className="inline-status">
          <StatusDot state={state} />
          {activityLabels[entry.level]}
        </span>
      </td>
      <td>{entry.source}</td>
      <td>{entry.message}</td>
    </tr>
  );
}

export function DashboardPage({
  snapshot,
  onOverride,
  onAcknowledgeRecovery,
  onCommissioningTest,
}: DashboardPageProps) {
  const { connectivity } = snapshot;

  return (
    <div className="page page--dashboard">
      <div className="page-heading">
        <div>
          <h1>Dashboard</h1>
          <p>Estado consolidado do motor, das entradas e das saídas configuradas.</p>
        </div>
        <span className="safe-mode-note">
          modeEpoch {snapshot.modeEpoch} · configGeneration {snapshot.configGeneration}
        </span>
      </div>

      <section className="section-block" aria-labelledby="connectivity-title">
        <h2 id="connectivity-title">Conectividade</h2>
        <div className="connectivity-strip">
          <article className="connectivity-item">
            <RadioTower aria-hidden="true" />
            <div>
              <strong>Art-Net</strong>
              <span className="inline-status">
                <StatusDot state={connectivity.artnet} />
                {connectionLabels[connectivity.artnet]}
              </span>
              <small>
                {connectivity.artnetLabel}
                {connectivity.artnetRateHz > 0 ? ` · ${connectivity.artnetRateHz} Hz` : ""}
              </small>
            </div>
          </article>

          <article className="connectivity-item">
            <Music2 aria-hidden="true" />
            <div>
              <strong>MIDI</strong>
              <span className="inline-status">
                <StatusDot state={connectivity.midi} />
                {connectionLabels[connectivity.midi]}
              </span>
              <small>{connectivity.midiLabel}</small>
            </div>
          </article>

          <article className="connectivity-item">
            <Cable aria-hidden="true" />
            <div>
              <strong>Global Caché</strong>
              <span className="inline-status">
                <StatusDot state={connectivity.globalCacheOnline > 0 ? "connected" : "waiting"} />
                {connectivity.globalCacheOnline} de {connectivity.globalCacheTotal} online
              </span>
              <small>Capacidades ainda não validadas no hardware</small>
            </div>
          </article>
        </div>
      </section>

      <section className="section-block" aria-labelledby="outputs-title">
        <h2 id="outputs-title">Saídas de relé</h2>
        <div className="table-frame">
          <table>
            <thead>
              <tr>
                <th>Nome e origem</th>
                <th>Desejado</th>
                <th>Confirmado</th>
                <th>Estado da regra</th>
                <th>Última alteração</th>
              </tr>
            </thead>
            <tbody>
              {snapshot.outputs.length ? (
                snapshot.outputs.map((output) => (
                  <OutputRow
                    key={output.id}
                    output={output}
                    mode={snapshot.mode}
                    onOverride={onOverride}
                    onAcknowledgeRecovery={onAcknowledgeRecovery}
                    onCommissioningTest={onCommissioningTest}
                  />
                ))
              ) : (
                <tr>
                  <td colSpan={5} className="empty-table">
                    Nenhuma saída configurada. O motor permanece Desarmado.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </section>

      <section className="section-block section-block--activity" aria-labelledby="activity-title">
        <h2 id="activity-title">Atividade recente e alertas</h2>
        <div className="table-frame">
          <table>
            <thead>
              <tr>
                <th>Hora</th>
                <th>Nível</th>
                <th>Origem</th>
                <th>Mensagem</th>
              </tr>
            </thead>
            <tbody>
              {snapshot.activity.map((entry) => (
                <ActivityRow key={entry.id} entry={entry} />
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  );
}
