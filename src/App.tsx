import { useEffect, useState } from "react";
import "./App.css";
import { AppShell } from "./app/AppShell";
import type { PageId } from "./app/navigation";
import { ArtNetMonitorPage } from "./features/artnet/ArtNetMonitorPage";
import { DashboardPage } from "./features/dashboard/DashboardPage";
import { GlobalCachePage } from "./features/devices/GlobalCachePage";
import { DiagnosticsPage } from "./features/diagnostics/DiagnosticsPage";
import { MidiPage } from "./features/midi/MidiPage";
import { OutputsPage } from "./features/outputs/OutputsPage";
import { SettingsPage } from "./features/settings/SettingsPage";
import { PendingPage } from "./features/shared/PendingPage";
import {
  acknowledgeOutputRecovery,
  commissioningSetOutputState,
  getBootstrapSnapshot,
  setGlobalMode,
  setOutputOverride,
} from "./lib/bridge";
import type { GlobalMode, SystemSnapshot } from "./types/runtime";

function App() {
  const [activePage, setActivePage] = useState<PageId>("dashboard");
  const [snapshot, setSnapshot] = useState<SystemSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [pendingMode, setPendingMode] = useState<GlobalMode | null>(null);
  const [pendingRelayTest, setPendingRelayTest] = useState<{
    outputId: string;
    outputName: string;
    target: boolean;
  } | null>(null);

  useEffect(() => {
    let active = true;

    const refresh = () =>
      getBootstrapSnapshot()
        .then((nextSnapshot) => {
          if (active) {
            setSnapshot(nextSnapshot);
          }
        })
        .catch((cause: unknown) => {
          if (active) {
            setError(cause instanceof Error ? cause.message : "Failed to start the interface");
          }
        });
    void refresh();
    const timer = window.setInterval(() => void refresh(), 500);

    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, []);

  if (error) {
    return (
      <main className="fatal-error">
        <h1>Unable to start GC Relay Bridge</h1>
        <p>{error}</p>
        <p>No relay command was sent.</p>
      </main>
    );
  }

  if (!snapshot) {
    return (
      <main className="loading-screen" aria-busy="true">
        <img className="loading-brand" src="/brand/novaxd-logo-white.png" alt="NOVA XD" />
        <p>Starting the engine in Disarmed mode…</p>
      </main>
    );
  }

  const applyMode = async (mode: GlobalMode, confirmed: boolean) => {
    setActionError(null);
    try {
      setSnapshot(await setGlobalMode(mode, confirmed));
    } catch (cause) {
      setActionError(cause instanceof Error ? cause.message : String(cause));
    }
  };

  const requestMode = (mode: GlobalMode) => {
    if (mode === snapshot.mode) {
      return;
    }
    if (snapshot.mode === "COMMISSIONING" && mode === "ARMED") {
      setActionError("Select DISARMED before switching to ARMED.");
      return;
    }
    if (mode === "DISARMED") {
      void applyMode(mode, false);
      return;
    }
    setPendingMode(mode);
  };

  const requestOverride = async (
    outputId: string,
    manualOverride: "AUTO" | "FORCE_ON" | "FORCE_OFF",
  ) => {
    if (
      manualOverride !== "AUTO" &&
      !window.confirm(
        `Confirm ${manualOverride === "FORCE_ON" ? "Force On" : "Force Off"} for this output?`,
      )
    ) {
      return;
    }
    try {
      setSnapshot(await setOutputOverride(outputId, manualOverride));
    } catch (cause) {
      setActionError(cause instanceof Error ? cause.message : String(cause));
    }
  };

  const acknowledgeRecovery = async (outputId: string) => {
    try {
      setSnapshot(await acknowledgeOutputRecovery(outputId));
    } catch (cause) {
      setActionError(cause instanceof Error ? cause.message : String(cause));
    }
  };

  const confirmRelayTest = async () => {
    if (!pendingRelayTest) {
      return;
    }
    setActionError(null);
    try {
      setSnapshot(
        await commissioningSetOutputState(pendingRelayTest.outputId, pendingRelayTest.target),
      );
    } catch (cause) {
      setActionError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setPendingRelayTest(null);
    }
  };

  return (
    <AppShell
      activePage={activePage}
      mode={snapshot.mode}
      networkLabel={snapshot.networkInterfaceLabel}
      productVersion={snapshot.productVersion}
      runtimeLabel={snapshot.runtimeLabel}
      onNavigate={setActivePage}
      onModeRequest={requestMode}
    >
      {actionError ? (
        <div className="global-action-error" role="alert">
          {actionError}
        </div>
      ) : null}
      {activePage === "dashboard" ? (
        <DashboardPage
          snapshot={snapshot}
          onOverride={requestOverride}
          onAcknowledgeRecovery={acknowledgeRecovery}
          onCommissioningTest={(outputId, outputName, target) =>
            setPendingRelayTest({ outputId, outputName, target })
          }
        />
      ) : null}
      {activePage === "artnet" ? <ArtNetMonitorPage /> : null}
      {activePage === "midi" ? <MidiPage /> : null}
      {activePage === "outputs" ? (
        <OutputsPage mode={snapshot.mode} devices={snapshot.devices} />
      ) : null}
      {activePage === "devices" ? (
        <GlobalCachePage mode={snapshot.mode} devices={snapshot.devices} />
      ) : null}
      {activePage === "diagnostics" ? <DiagnosticsPage /> : null}
      {activePage === "settings" ? <SettingsPage /> : null}
      {activePage !== "dashboard" &&
      activePage !== "artnet" &&
      activePage !== "midi" &&
      activePage !== "outputs" &&
      activePage !== "devices" &&
      activePage !== "diagnostics" &&
      activePage !== "settings" ? (
        <PendingPage pageId={activePage} />
      ) : null}
      {pendingMode ? (
        <div className="confirmation-backdrop" role="presentation">
          <section className="confirmation-dialog" role="dialog" aria-modal="true">
            <h2>{pendingMode === "ARMED" ? "Arm automation" : "Enter Commissioning"}</h2>
            <p>
              {pendingMode === "ARMED"
                ? "Commissioned outputs may respond immediately to the current rule state."
                : "Automation stays off. Relays respond only to confirmed manual tests."}
            </p>
            <div className="confirmation-actions">
              <button type="button" onClick={() => setPendingMode(null)}>
                Cancel
              </button>
              <button
                className="button button--primary"
                type="button"
                onClick={() => {
                  const mode = pendingMode;
                  setPendingMode(null);
                  void applyMode(mode, true);
                }}
              >
                Confirm
              </button>
            </div>
          </section>
        </div>
      ) : null}
      {pendingRelayTest ? (
        <div className="confirmation-backdrop" role="presentation">
          <section className="confirmation-dialog" role="dialog" aria-modal="true">
            <h2>{pendingRelayTest.target ? "Test relay On" : "Test relay Off"}</h2>
            <p>
              A relay command will be sent to <strong>{pendingRelayTest.outputName}</strong>.
              Confirm that the relay is connected to a safe load.
            </p>
            <div className="confirmation-actions">
              <button type="button" onClick={() => setPendingRelayTest(null)}>
                Cancel
              </button>
              <button
                className="button button--primary"
                type="button"
                onClick={() => void confirmRelayTest()}
              >
                Send command
              </button>
            </div>
          </section>
        </div>
      ) : null}
    </AppShell>
  );
}

export default App;
