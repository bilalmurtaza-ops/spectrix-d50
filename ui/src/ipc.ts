import type {
  AppBootstrapState,
  AppSettings,
  LightingMode,
  Rgb,
} from "./types";

declare global {
  interface Window {
    ipc?: {
      postMessage(msg: string): void;
    };
    __D50_PUSH__?: (event: PushEvent) => void;
    __D50_REPLY__?: (id: number, ok: boolean, data: unknown) => void;
  }
}

export type PushEvent =
  | { event: "preview"; frame: Rgb[][]; audio_bands: number[] }
  | { event: "state"; state: AppBootstrapState }
  | { event: "toast"; message: string; is_error?: boolean };

interface PendingCall {
  resolve: (value: unknown) => void;
  reject: (err: Error) => void;
}

let nextId = 1;
const pending = new Map<number, PendingCall>();
const listeners: Array<(evt: PushEvent) => void> = [];

window.__D50_REPLY__ = (id: number, ok: boolean, data: unknown) => {
  const entry = pending.get(id);
  if (!entry) return;
  pending.delete(id);
  if (ok) {
    entry.resolve(data);
  } else {
    entry.reject(new Error(typeof data === "string" ? data : JSON.stringify(data)));
  }
};

window.__D50_PUSH__ = (evt: PushEvent) => {
  for (const fn of listeners) {
    fn(evt);
  }
};

export function onPushEvent(fn: (evt: PushEvent) => void): () => void {
  listeners.push(fn);
  return () => {
    const idx = listeners.indexOf(fn);
    if (idx !== -1) listeners.splice(idx, 1);
  };
}

function call<T>(method: string, params: Record<string, unknown> = {}): Promise<T> {
  return new Promise((resolve, reject) => {
    if (!window.ipc) {
      reject(new Error("Native IPC bridge unavailable"));
      return;
    }
    const id = nextId++;
    pending.set(id, {
      resolve: (v) => resolve(v as T),
      reject,
    });
    window.ipc.postMessage(JSON.stringify({ id, method, params }));
  });
}

export const api = {
  getState: () => call<AppBootstrapState>("get_state"),
  setLighting: (lighting: LightingMode) =>
    call<AppBootstrapState>("set_lighting", { lighting }),
  saveFlash: () => call<{ message: string }>("save_flash"),
  profileSelect: (id: number) => call<AppBootstrapState>("profile_select", { id }),
  profileCreate: (name?: string) =>
    call<AppBootstrapState>("profile_create", { name: name ?? null }),
  profileRename: (id: number, name: string) =>
    call<AppBootstrapState>("profile_rename", { id, name }),
  profileRemove: (id: number) => call<AppBootstrapState>("profile_remove", { id }),
  profileImport: () => call<AppBootstrapState>("profile_import"),
  profileExport: (id: number) => call<{ path: string }>("profile_export", { id }),
  updateSettings: (settings: AppSettings) =>
    call<AppBootstrapState>("update_settings", { settings }),
  windowAction: (action: "minimize" | "close" | "drag") =>
    call<void>("window_action", { action }),
};
