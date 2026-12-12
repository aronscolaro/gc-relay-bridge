import type { ConnectionState } from "../types/runtime";

interface StatusDotProps {
  state: ConnectionState | "warning" | "unknown";
}

export function StatusDot({ state }: StatusDotProps) {
  return <span className={`status-dot status-dot--${state}`} aria-hidden="true" />;
}
