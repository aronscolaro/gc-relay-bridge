import type { ReactNode } from "react";
import { ShieldCheck } from "lucide-react";
import { navigationItems, type PageId } from "./navigation";
import type { GlobalMode } from "../types/runtime";

interface AppShellProps {
  activePage: PageId;
  mode: GlobalMode;
  networkLabel: string;
  productVersion: string;
  runtimeLabel: string;
  children: ReactNode;
  onNavigate: (page: PageId) => void;
  onModeRequest: (mode: GlobalMode) => void;
}

const modeLabels: Record<GlobalMode, string> = {
  DISARMED: "DESARMADO",
  COMMISSIONING: "COMISSIONAMENTO",
  ARMED: "ARMADO",
};

export function AppShell({
  activePage,
  mode,
  networkLabel,
  productVersion,
  runtimeLabel,
  children,
  onNavigate,
  onModeRequest,
}: AppShellProps) {
  return (
    <div className="app-shell">
      <aside className="sidebar" aria-label="Navegação principal">
        <div className="brand">
          <div className="brand-logo">
            <img src="/brand/novaxd-logo-white.png" alt="NOVA XD" />
          </div>
          <div className="brand-copy">
            <strong>GC Relay Bridge</strong>
            <span>v{productVersion}</span>
          </div>
        </div>

        <nav className="primary-nav">
          {navigationItems.map(({ id, label, icon: Icon }) => (
            <button
              className={`nav-item ${activePage === id ? "is-active" : ""}`}
              type="button"
              key={id}
              aria-current={activePage === id ? "page" : undefined}
              onClick={() => onNavigate(id)}
            >
              <Icon aria-hidden="true" />
              <span>{label}</span>
            </button>
          ))}
        </nav>

        <div className="sidebar-runtime">
          <span className="status-dot status-dot--success" aria-hidden="true" />
          <div>
            <strong>{runtimeLabel}</strong>
            <span>Modo seguro local</span>
          </div>
        </div>
      </aside>

      <div className="workspace">
        <header className="topbar">
          <div className="mode-summary">
            <span className="topbar-label">Modo do sistema</span>
            <div className="mode-control">
              <div className={`mode-badge mode-badge--${mode.toLowerCase()}`}>
                <ShieldCheck aria-hidden="true" />
                {modeLabels[mode]}
              </div>
              <div className="mode-actions" aria-label="Alterar modo do sistema">
                {(["DISARMED", "COMMISSIONING", "ARMED"] as GlobalMode[]).map((candidate) => (
                  <button
                    type="button"
                    key={candidate}
                    aria-pressed={mode === candidate}
                    onClick={() => onModeRequest(candidate)}
                  >
                    {modeLabels[candidate]}
                  </button>
                ))}
              </div>
            </div>
          </div>

          <div className="network-summary">
            <span className="topbar-label">Interface de rede</span>
            <strong>{networkLabel}</strong>
          </div>
        </header>

        <main className="app-content">{children}</main>
      </div>
    </div>
  );
}
