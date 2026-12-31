import { api, onPushEvent } from "./ipc";
import { createCanvasPanel } from "./components/canvasPanel";
import { createD50Visualizer } from "./components/d50Visualizer";
import { createInfoPanel } from "./components/infoPanel";
import { createLightingPanel } from "./components/lightingPanel";
import { createSettingsModal } from "./components/settingsModal";
import type { AppBootstrapState, CanvasConfig, HardwareConfig, LightingMode } from "./types";
import {
  ICON_CHEVRON_RIGHT,
  ICON_CLOSE,
  ICON_GEAR,
  ICON_MINIMIZE,
  ICON_MORE,
} from "./utils/icons";

type ActiveTab = "lighting" | "canvas" | "information";

function bootstrap() {
  const appEl = document.getElementById("app");
  if (!appEl) return;

  let state: AppBootstrapState | null = null;
  let activeTab: ActiveTab = "lighting";
  let profileMenuOpen = false;
  let staticPreviewTimer = 0;

  // --- Titlebar (57px exact XPG Prime dark chrome) ---
  const titlebar = document.createElement("header");
  titlebar.className = "titlebar";

  const dragStrip = document.createElement("div");
  dragStrip.className = "drag-strip";
  dragStrip.addEventListener("pointerdown", (e) => {
    if (e.button === 0 && !(e.target as HTMLElement).closest("button, .tab-item")) {
      void api.windowAction("drag");
    }
  });

  const brand = document.createElement("div");
  brand.className = "brand";
  brand.innerHTML = `<span class="brand-mark"></span><span class="brand-text">SPECTRIX <span class="brand-accent">D50</span></span>`;

  const topTabs = document.createElement("nav");
  topTabs.className = "top-tabs";
  const ramTab = document.createElement("div");
  ramTab.className = "tab-item is-active";
  ramTab.textContent = "SPECTRIX D50";
  topTabs.appendChild(ramTab);

  const rightControls = document.createElement("div");
  rightControls.className = "title-actions";

  const backendBadge = document.createElement("span");
  backendBadge.className = "backend-badge";
  const backendDot = document.createElement("span");
  backendDot.className = "backend-dot";
  const backendText = document.createElement("span");
  backendText.textContent = "Initializing...";
  backendBadge.append(backendDot, backendText);

  const gearBtn = document.createElement("button");
  gearBtn.type = "button";
  gearBtn.className = "icon-btn gear-btn";
  gearBtn.title = "Settings";
  gearBtn.setAttribute("aria-label", "Settings");
  gearBtn.innerHTML = ICON_GEAR;

  const minBtn = document.createElement("button");
  minBtn.type = "button";
  minBtn.className = "win-btn";
  minBtn.title = "Minimize";
  minBtn.setAttribute("aria-label", "Minimize");
  minBtn.innerHTML = ICON_MINIMIZE;
  minBtn.addEventListener("click", () => void api.windowAction("minimize"));

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "win-btn win-close";
  closeBtn.title = "Minimize to Tray";
  closeBtn.setAttribute("aria-label", "Minimize to Tray");
  closeBtn.innerHTML = ICON_CLOSE;
  closeBtn.addEventListener("click", () => void api.windowAction("close"));

  rightControls.append(backendBadge, gearBtn, minBtn, closeBtn);
  titlebar.append(dragStrip, brand, topTabs, rightControls);

  // Conflict warning banner if original XPG Prime is still running
  const conflictBanner = document.createElement("div");
  conflictBanner.className = "conflict-banner";
  conflictBanner.style.display = "none";
  conflictBanner.textContent =
    "Original XPG-Prime.exe is currently running and may overwrite SMBus LED commands. Quit XPG Prime from its tray icon.";

  // Toast bar
  const toastEl = document.createElement("div");
  toastEl.className = "toast-bar";
  toastEl.style.display = "none";
  let toastTimer = 0;
  const showToast = (msg: string, isError = false) => {
    toastEl.textContent = msg;
    toastEl.classList.toggle("is-error", isError);
    toastEl.style.display = "block";
    window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => {
      toastEl.style.display = "none";
    }, 3200);
  };

  // --- Main Workspace (50% Left Panel + 50% Right Visualizer) ---
  const workspace = document.createElement("main");
  workspace.className = "workspace";

  const leftPane = document.createElement("section");
  leftPane.className = "left-pane";

  // Top profile + SYNC/CANVAS bar inside left pane
  const profileBar = document.createElement("div");
  profileBar.className = "profile-bar";

  const profileLeft = document.createElement("div");
  profileLeft.className = "profile-left";
  const profileSelect = document.createElement("select");
  profileSelect.className = "xpg-profile-select";
  const renameInput = document.createElement("input");
  renameInput.className = "profile-rename-input";
  renameInput.style.display = "none";
  renameInput.maxLength = 32;

  const moreBtn = document.createElement("button");
  moreBtn.type = "button";
  moreBtn.className = "profile-more-btn";
  moreBtn.title = "Profile Options";
  moreBtn.setAttribute("aria-label", "Profile Options");
  moreBtn.innerHTML = ICON_MORE;

  const profileMenu = document.createElement("div");
  profileMenu.className = "profile-menu";
  profileMenu.style.display = "none";

  const makeMenuBtn = (label: string, onClick: () => void) => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "profile-menu-item";
    b.textContent = label;
    b.addEventListener("click", () => {
      profileMenuOpen = false;
      profileMenu.style.display = "none";
      onClick();
    });
    return b;
  };

  const removeBtn = makeMenuBtn("Remove", async () => {
    if (!state) return;
    try {
      applyState(await api.profileRemove(state.active_id));
    } catch (e) {
      showToast((e as Error).message, true);
    }
  });
  const renameBtn = makeMenuBtn("Rename", () => {
    if (!state) return;
    const active = state.profiles.find((p) => p.id === state!.active_id);
    if (!active) return;
    renameInput.value = active.name;
    renameInput.style.display = "block";
    renameInput.focus();
    renameInput.select();
  });
  const createBtn = makeMenuBtn("Create", async () => {
    applyState(await api.profileCreate());
  });
  const importBtn = makeMenuBtn("Import profile", async () => {
    try {
      applyState(await api.profileImport());
      showToast("Profile imported");
    } catch (e) {
      showToast((e as Error).message, true);
    }
  });
  const exportBtn = makeMenuBtn("Export profile", async () => {
    if (!state) return;
    try {
      const res = await api.profileExport(state.active_id);
      if (res.path) showToast(`Exported to ${res.path}`);
    } catch (e) {
      showToast((e as Error).message, true);
    }
  });

  profileMenu.append(removeBtn, renameBtn, createBtn, importBtn, exportBtn);
  profileLeft.append(profileSelect, renameInput, moreBtn, profileMenu);

  moreBtn.addEventListener("click", (e) => {
    e.stopPropagation();
    profileMenuOpen = !profileMenuOpen;
    profileMenu.style.display = profileMenuOpen ? "flex" : "none";
  });
  document.addEventListener("click", () => {
    if (profileMenuOpen) {
      profileMenuOpen = false;
      profileMenu.style.display = "none";
    }
  });

  profileSelect.addEventListener("change", async () => {
    applyState(await api.profileSelect(Number(profileSelect.value)));
  });

  const commitRename = async () => {
    if (renameInput.style.display === "none") return;
    renameInput.style.display = "none";
    if (!state) return;
    const name = renameInput.value.trim();
    if (!name) return;
    try {
      applyState(await api.profileRename(state.active_id, name));
    } catch (e) {
      showToast((e as Error).message, true);
    }
  };
  renameInput.addEventListener("blur", () => void commitRename());
  renameInput.addEventListener("keydown", (e) => {
    if (e.key === "Enter") renameInput.blur();
    if (e.key === "Escape") {
      renameInput.style.display = "none";
    }
  });

  // SYNC / CANVAS Pill Toggle (exact XPG Prime header pill)
  const syncPill = document.createElement("div");
  syncPill.className = "sync-pill";
  const syncLbl = document.createElement("span");
  syncLbl.className = "sync-lbl";
  syncLbl.textContent = "SYNC";
  const syncStateBadge = document.createElement("span");
  syncStateBadge.className = "sync-state-badge";
  syncStateBadge.textContent = "OFF";
  const syncCanvasBtn = document.createElement("span");
  syncCanvasBtn.className = "sync-canvas-btn";
  syncCanvasBtn.innerHTML = `<span>CANVAS</span>${ICON_CHEVRON_RIGHT}`;
  syncPill.append(syncLbl, syncStateBadge, syncCanvasBtn);

  syncPill.addEventListener("click", async (e) => {
    if (!state) return;
    const active = state.profiles.find((p) => p.id === state!.active_id);
    if (!active) return;
    if ((e.target as HTMLElement).closest(".sync-canvas-btn")) {
      setTab("canvas");
      if (active.lighting.kind === "hardware") {
        await commitMode({
          kind: "canvas",
          mode: "color_wave",
          per_led: new Array(16).fill({ r: 228, g: 0, b: 43 }),
          active_mask: new Array(16).fill(true),
          palette: [
            { r: 255, g: 0, b: 128 },
            { r: 0, g: 128, b: 255 },
            { r: 255, g: 0, b: 0 },
          ],
          spectrum: true,
          brightness: 80,
          speed: 50,
          angle: 90,
          bandwidth: 50,
          audio_sensitivity: 100,
        });
      }
      return;
    }

    if (active.lighting.kind === "canvas") {
      setTab("lighting");
      await commitMode({
        kind: "hardware",
        mode: "static",
        color: { r: 220, g: 77, b: 223 },
        brightness: 100,
        speed: 50,
        spectrum: false,
        wave_direction: "downward",
        linear_direction: "default",
      });
    } else {
      setTab("canvas");
      await commitMode({
        kind: "canvas",
        mode: "color_wave",
        per_led: new Array(16).fill({ r: 228, g: 0, b: 43 }),
        active_mask: new Array(16).fill(true),
        palette: [
          { r: 255, g: 0, b: 128 },
          { r: 0, g: 128, b: 255 },
          { r: 255, g: 0, b: 0 },
        ],
        spectrum: true,
        brightness: 80,
        speed: 50,
        angle: 90,
        bandwidth: 50,
        audio_sensitivity: 100,
      });
    }
  });

  profileBar.append(profileLeft, syncPill);

  // Function body: Vertical Category Rail + Active Panel
  const funcBody = document.createElement("div");
  funcBody.className = "func-body";

  const rail = document.createElement("aside");
  rail.className = "func-rail";

  const railBtns: Record<ActiveTab, HTMLButtonElement> = {
    lighting: makeRailBtn("Lighting"),
    canvas: makeRailBtn("Canvas / Audio"),
    information: makeRailBtn("Information"),
  };

  function makeRailBtn(label: string) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "rail-btn";
    b.textContent = label;
    return b;
  }

  railBtns.lighting.addEventListener("click", () => setTab("lighting"));
  railBtns.canvas.addEventListener("click", async () => {
    setTab("canvas");
    const active = state?.profiles.find((p) => p.id === state!.active_id);
    if (active && active.lighting.kind === "hardware") {
      await commitMode({
        kind: "canvas",
        mode: "color_wave",
        per_led: new Array(16).fill({ r: 228, g: 0, b: 43 }),
        active_mask: new Array(16).fill(true),
        palette: [
          { r: 255, g: 0, b: 128 },
          { r: 0, g: 128, b: 255 },
          { r: 255, g: 0, b: 0 },
        ],
        spectrum: true,
        brightness: 80,
        speed: 50,
        angle: 90,
        bandwidth: 50,
        audio_sensitivity: 100,
      });
    }
  });
  railBtns.information.addEventListener("click", () => setTab("information"));
  rail.append(railBtns.lighting, railBtns.canvas, railBtns.information);

  const panelHost = document.createElement("div");
  panelHost.className = "panel-host";

  // Panels + Visualizer
  const commitMode = async (lighting: LightingMode) => {
    window.clearTimeout(staticPreviewTimer);
    if (!state) return;
    const next = await api.setLighting(lighting);
    applyState(next);
  };

  const previewHw = (cfg: HardwareConfig) => {
    if (!state) return;
    const mode: LightingMode = { kind: "hardware", ...cfg };
    visualizer.setMode(mode, state.hardware);
    // Keep slider/color-picker dragging purely in the UI preview for all animated modes.
    // Only Solid Static mode mirrors live color drags to hardware, rate-limited to >= 200 ms.
    if (cfg.mode !== "static") return;
    window.clearTimeout(staticPreviewTimer);
    staticPreviewTimer = window.setTimeout(() => {
      void api.setLighting(mode).then(applyState);
    }, 200);
  };

  const lightingPanel = createLightingPanel({
    onPreview: previewHw,
    onCommit: (cfg) => void commitMode({ kind: "hardware", ...cfg }),
    onSaveFlash: async () => {
      try {
        const res = await api.saveFlash();
        showToast(res.message);
      } catch (e) {
        showToast((e as Error).message, true);
      }
    },
  });

  const canvasPanel = createCanvasPanel({
    onCommit: (cfg: CanvasConfig) => void commitMode({ kind: "canvas", ...cfg }),
    onSelectionChanged: (mask) => {
      const active = state?.profiles.find((p) => p.id === state!.active_id);
      const isPerLed =
        activeTab === "canvas" &&
        active?.lighting.kind === "canvas" &&
        active.lighting.mode === "per_led_static";
      visualizer.setInteractiveMode(isPerLed, mask);
    },
  });

  const infoPanel = createInfoPanel();

  const visualizer = createD50Visualizer({
    onSelectLed: (idx, isDrag) => canvasPanel.toggleLedFromVisualizer(idx, isDrag),
  });

  const settingsModal = createSettingsModal(async (nextSettings) => {
    try {
      applyState(await api.updateSettings(nextSettings));
      showToast("Settings saved");
    } catch (e) {
      showToast((e as Error).message, true);
    }
  });
  gearBtn.addEventListener("click", () => {
    if (state) settingsModal.open(state.settings, state.hardware);
  });

  panelHost.append(lightingPanel.element, canvasPanel.element, infoPanel.element);
  funcBody.append(rail, panelHost);
  leftPane.append(profileBar, funcBody);

  const rightPane = document.createElement("section");
  rightPane.className = "right-pane";
  rightPane.appendChild(visualizer.element);

  workspace.append(leftPane, rightPane);
  appEl.append(titlebar, conflictBanner, workspace, toastEl);

  function setTab(tab: ActiveTab) {
    activeTab = tab;
    (Object.keys(railBtns) as ActiveTab[]).forEach((k) => {
      railBtns[k].classList.toggle("is-active", k === tab);
    });
    lightingPanel.element.style.display = tab === "lighting" ? "block" : "none";
    canvasPanel.element.style.display = tab === "canvas" ? "block" : "none";
    infoPanel.element.style.display = tab === "information" ? "flex" : "none";

    leftPane.classList.toggle("is-wide", tab === "information");
    rightPane.classList.toggle("info-overlay", tab === "information");
    visualizer.setCompact(tab === "information");

    const active = state?.profiles.find((p) => p.id === state!.active_id);
    const isPerLed =
      tab === "canvas" &&
      active?.lighting.kind === "canvas" &&
      active.lighting.mode === "per_led_static";
    visualizer.setInteractiveMode(isPerLed, canvasPanel.getSelectedMask());
  }

  function applyState(next: AppBootstrapState) {
    state = next;
    const bName = next.hardware.backend_name;
    backendText.textContent = bName;
    backendBadge.classList.toggle("is-pawnio", bName.includes("PawnIO"));
    backendBadge.classList.toggle("is-mock", bName.toLowerCase().includes("mock"));
    conflictBanner.style.display = next.hardware.xpg_prime_running ? "block" : "none";

    // Profile list
    profileSelect.replaceChildren();
    for (const p of next.profiles) {
      const o = document.createElement("option");
      o.value = String(p.id);
      o.textContent = p.name;
      profileSelect.appendChild(o);
    }
    profileSelect.value = String(next.active_id);
    removeBtn.style.display = next.profiles.length > 1 ? "block" : "none";

    const active = next.profiles.find((p) => p.id === next.active_id) ?? next.profiles[0];
    if (!active) return;

    const isCanvas = active.lighting.kind === "canvas";
    syncPill.classList.toggle("is-sync-on", isCanvas);
    syncStateBadge.textContent = isCanvas ? "ON" : "OFF";
    syncCanvasBtn.style.display = isCanvas ? "inline-flex" : "none";

    if (active.lighting.kind === "hardware") {
      lightingPanel.update(active.lighting, next.hardware, false);
    } else {
      lightingPanel.update(
        {
          mode: "static",
          color: { r: 220, g: 77, b: 223 },
          brightness: 100,
          speed: 50,
          spectrum: false,
          wave_direction: "downward",
          linear_direction: "default",
        },
        next.hardware,
        true
      );
      canvasPanel.update(active.lighting, next.audio_bands);
    }

    infoPanel.update(next.hardware);
    visualizer.setMode(active.lighting, next.hardware);
    visualizer.setLiveFrame(next.preview_frame);

    const isPerLed =
      activeTab === "canvas" &&
      active.lighting.kind === "canvas" &&
      active.lighting.mode === "per_led_static";
    visualizer.setInteractiveMode(isPerLed, canvasPanel.getSelectedMask());
  }

  onPushEvent((evt) => {
    if (evt.event === "preview") {
      visualizer.setLiveFrame(evt.frame);
      if (state) {
        const active = state.profiles.find((p) => p.id === state!.active_id);
        if (active?.lighting.kind === "canvas" && active.lighting.mode === "audio_reactive") {
          canvasPanel.update(active.lighting, evt.audio_bands);
        }
      }
    } else if (evt.event === "state") {
      applyState(evt.state);
    } else if (evt.event === "toast") {
      showToast(evt.message, Boolean(evt.is_error));
    }
  });

  setTab("lighting");
  void api.getState().then((initial) => {
    applyState(initial);
    const active = initial.profiles.find((p) => p.id === initial.active_id);
    if (active?.lighting.kind === "canvas") {
      setTab("canvas");
    }
  });
}

document.addEventListener("DOMContentLoaded", bootstrap);
