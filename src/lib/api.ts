import { Channel, invoke } from "@tauri-apps/api/core";

export type ConflictPolicy = "overwrite" | "keepBoth" | "skip";

export interface DiskInfo {
  disks: number[];
  kind: "ssd" | "hdd";
  removable: boolean;
  remote: boolean;
  fs: string;
  label: string;
  free: number;
  total: number;
}

export interface PathInfo {
  path: string;
  isDir: boolean;
  disk: DiskInfo;
}

export interface Preview {
  files: number;
  bytes: number;
  identical: number;
  conflicts: number;
  ignored: number;
  errors: number;
  problem: string | null;
}

export interface Progress {
  workDone: number;
  workTotal: number;
  filesDone: number;
  filesTotal: number;
  bytesPerSec: number;
  current: string;
}

export interface Report {
  status: { kind: "done" } | { kind: "cancelled" } | { kind: "stopped"; reason: string };
  copied: number;
  bytes: number;
  identical: number;
  skippedConflicts: number;
  ignored: string[];
  errors: { path: string; message: string }[];
  verified: boolean;
  ejectHint: boolean;
  elapsedMs: number;
}

export interface Request {
  sources: string[];
  dest: string;
  options: { verify: boolean; conflict: ConflictPolicy };
}

export const pathInfo = (path: string) => invoke<PathInfo>("path_info", { path });

export const prepare = (sources: string[], dest: string) =>
  invoke<Preview>("prepare", { sources, dest });

export function start(request: Request, onProgress: (p: Progress) => void) {
  return invoke<Report>("start", { ...request, onProgress: new Channel<Progress>(onProgress) });
}

export const cancel = () => invoke<void>("cancel");
