import type { LucideIcon } from "lucide-react";
import {
  Activity,
  Cable,
  CircleGauge,
  LayoutDashboard,
  ListTree,
  Music2,
  RadioTower,
  Settings,
} from "lucide-react";

export type PageId =
  "dashboard" | "outputs" | "devices" | "artnet" | "midi" | "diagnostics" | "settings";

export interface NavigationItem {
  id: PageId;
  label: string;
  icon: LucideIcon;
}

export const navigationItems: NavigationItem[] = [
  { id: "dashboard", label: "Dashboard", icon: LayoutDashboard },
  { id: "outputs", label: "Outputs and rules", icon: ListTree },
  { id: "devices", label: "Global Caché", icon: Cable },
  { id: "artnet", label: "Art-Net", icon: RadioTower },
  { id: "midi", label: "MIDI", icon: Music2 },
  { id: "diagnostics", label: "Diagnostics", icon: Activity },
  { id: "settings", label: "Settings", icon: Settings },
];

export const pageIcons: Partial<Record<PageId, LucideIcon>> = {
  dashboard: CircleGauge,
};
