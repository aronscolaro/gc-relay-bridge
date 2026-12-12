export type MidiMessageKind = "controlChange" | "noteOn" | "noteOff";

export interface MidiEvent {
  kind: MidiMessageKind;
  channel: number;
  number: number;
  value: number;
  active: boolean;
  learnEligible: boolean;
}

export interface MidiPortIdentity {
  id: string;
  name: string;
}

export interface MidiPortDescriptor extends MidiPortIdentity {
  duplicateName: boolean;
}

export interface MidiLearnCandidate {
  port: MidiPortIdentity;
  event: MidiEvent;
}

export interface MidiLearnSnapshot {
  phase: "idle" | "armed" | "candidate" | "timedOut";
  remainingMs: number;
  candidate: MidiLearnCandidate | null;
}

export interface MidiMonitorEvent {
  event: MidiEvent;
  receivedAgoMs: number;
  capturedByLearn: boolean;
}

export interface MidiRuntimeSnapshot {
  connectionStatus: "disconnected" | "connected" | "missing" | string;
  selectedPort: MidiPortIdentity | null;
  learn: MidiLearnSnapshot;
  recentMessages: MidiMonitorEvent[];
  ignoredMessages: number;
  forwardedMessages: number;
  lastError: string | null;
  preview?: boolean;
}
