import type {
  DramHardwareSnapshot,
  HardwareConfig,
  HardwareMode,
  LinearDirection,
  WaveDirection,
} from "../types";
import { createColorPicker } from "./colorPicker";
import { createXpgSlider } from "./sliders";
import { arrowSvg, ICON_BIDIR, ICON_CLOSE } from "../utils/icons";

export interface LightingPanelCallbacks {
  onPreview: (cfg: HardwareConfig) => void;
  onCommit: (cfg: HardwareConfig) => void;
  onSaveFlash: () => void;
}

export interface LightingPanelHandle {
  element: HTMLElement;
  update(cfg: HardwareConfig, hw: DramHardwareSnapshot, lockedByCanvas: boolean): void;
}

const MODE_OPTIONS: Array<{ value: HardwareMode; label: string; group: string }> = [
  { value: "static", label: "Static", group: "XPG Prime Core" },
  { value: "breathing", label: "Breathing", group: "XPG Prime Core" },
  { value: "color_cycle", label: "Color Cycle", group: "XPG Prime Core" },
  { value: "rainbow_wave", label: "Rainbow Wave", group: "XPG Prime Core" },
  { value: "comet", label: "Comet", group: "XPG Prime Core" },
  { value: "moving_flash", label: "Moving Flash", group: "XPG Prime Core" },
  { value: "strobing", label: "Strobing (D50 Firmware)", group: "Unlocked D50 Firmware" },
  { value: "wave", label: "Wave (D50 Firmware)", group: "Unlocked D50 Firmware" },
  { value: "glowing_yo_yo", label: "Glowing Yo-Yo (D50 Firmware)", group: "Unlocked D50 Firmware" },
  { value: "starry_night", label: "Starry Night (D50 Firmware)", group: "Unlocked D50 Firmware" },
  { value: "hardware_default", label: "Hardware Default", group: "Power & Reset" },
  { value: "off", label: "Off", group: "Power & Reset" },
];

const SPEED_TIER_LABELS: Record<number, string> = {
  1: "Slowest",
  25: "Slow",
  50: "Normal",
  75: "Fast",
  100: "Fastest",
};

type CompassCell =
  | {
      kind: "dir";
      value: WaveDirection;
      rotateDeg: number;
      shortLabel: string;
      tooltip: string;
    }
  | { kind: "center" };

const COMPASS_CELLS: CompassCell[] = [
  {
    kind: "dir",
    value: "upper_left",
    rotateDeg: -45,
    shortLabel: "Upper Left",
    tooltip: "Bottom right to upper left",
  },
  {
    kind: "dir",
    value: "upward",
    rotateDeg: 0,
    shortLabel: "Upward",
    tooltip: "Upward (bottom to top)",
  },
  {
    kind: "dir",
    value: "upper_right",
    rotateDeg: 45,
    shortLabel: "Upper Right",
    tooltip: "Bottom left to upper right",
  },
  {
    kind: "dir",
    value: "right_to_left",
    rotateDeg: -90,
    shortLabel: "Right → Left",
    tooltip: "Right to Left across DIMMs",
  },
  { kind: "center" },
  {
    kind: "dir",
    value: "left_to_right",
    rotateDeg: 90,
    shortLabel: "Left → Right",
    tooltip: "Left to Right across DIMMs",
  },
  {
    kind: "dir",
    value: "lower_left",
    rotateDeg: -135,
    shortLabel: "Lower Left",
    tooltip: "Upper right to bottom left",
  },
  {
    kind: "dir",
    value: "downward",
    rotateDeg: 180,
    shortLabel: "Downward",
    tooltip: "Downward (top to bottom)",
  },
  {
    kind: "dir",
    value: "lower_right",
    rotateDeg: 135,
    shortLabel: "Lower Right",
    tooltip: "Upper left to bottom right",
  },
];

const LINEAR_DIRECTIONS: Array<{ value: LinearDirection; label: string; iconHtml: string }> = [
  { value: "default", label: "Default", iconHtml: arrowSvg(180, 12) },
  { value: "opposite", label: "Opposite", iconHtml: arrowSvg(0, 12) },
  { value: "back_and_forth", label: "Back & Forth", iconHtml: ICON_BIDIR },
];

export function createLightingPanel(callbacks: LightingPanelCallbacks): LightingPanelHandle {
  const root = document.createElement("div");
  root.className = "lighting-panel";

  let current: HardwareConfig = {
    mode: "static",
    color: { r: 220, g: 77, b: 223 },
    brightness: 100,
    speed: 50,
    spectrum: false,
    wave_direction: "downward",
    linear_direction: "default",
  };
  let flashCooldownUntil = 0;

  // Effect Selector
  const effectTitle = document.createElement("div");
  effectTitle.className = "section-title";
  effectTitle.textContent = "Effect";

  const effectSelect = document.createElement("select");
  effectSelect.className = "xpg-select";
  const groups = new Map<string, HTMLOptGroupElement>();
  for (const opt of MODE_OPTIONS) {
    let grp = groups.get(opt.group);
    if (!grp) {
      grp = document.createElement("optgroup");
      grp.label = opt.group;
      groups.set(opt.group, grp);
      effectSelect.appendChild(grp);
    }
    const o = document.createElement("option");
    o.value = opt.value;
    o.textContent = opt.label;
    grp.appendChild(o);
  }
  effectSelect.addEventListener("change", () => {
    current = { ...current, mode: effectSelect.value as HardwareMode };
    refreshVisibility();
    callbacks.onCommit(current);
  });

  const strobingNote = document.createElement("div");
  strobingNote.className = "mode-safety-note";
  strobingNote.textContent =
    "Native high-contrast flashing firmware mode. Speed 25%–50% gives softer pulses.";

  // Brightness & Speed sliders
  const brightnessSlider = createXpgSlider({
    label: "Brightness",
    min: 0,
    max: 100,
    step: 1,
    value: current.brightness,
    onInput: (v) => {
      current = { ...current, brightness: v };
      callbacks.onPreview(current);
    },
    onCommit: (v) => {
      current = { ...current, brightness: v };
      callbacks.onCommit(current);
    },
  });

  const speedSlider = createXpgSlider({
    label: "Speed",
    min: 1,
    max: 100,
    step: 25,
    snappedSteps: [1, 25, 50, 75, 100],
    stepLabels: SPEED_TIER_LABELS,
    value: current.speed,
    onInput: (v) => {
      current = { ...current, speed: v };
      callbacks.onPreview(current);
    },
    onCommit: (v) => {
      current = { ...current, speed: v };
      callbacks.onCommit(current);
    },
  });

  // Prominent visual Direction controls (placed right below Speed, above Color Picker)
  const dirWrap = document.createElement("div");
  dirWrap.className = "direction-wrap";

  const dirHeader = document.createElement("div");
  dirHeader.className = "mini-title direction-header";
  const dirTitle = document.createElement("span");
  dirTitle.textContent = "Direction";
  const dirBadge = document.createElement("span");
  dirBadge.className = "direction-active-badge";
  dirHeader.append(dirTitle, dirBadge);

  const compassWrap = document.createElement("div");
  compassWrap.className = "compass-container";
  const compassGrid = document.createElement("div");
  compassGrid.className = "compass-grid";

  const waveButtons = new Map<WaveDirection, HTMLButtonElement>();
  for (const cell of COMPASS_CELLS) {
    if (cell.kind === "center") {
      const hub = document.createElement("div");
      hub.className = "compass-center";
      hub.textContent = "WAVE";
      compassGrid.appendChild(hub);
      continue;
    }
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "compass-btn";
    btn.innerHTML = arrowSvg(cell.rotateDeg, 15);
    btn.title = `${cell.shortLabel} (${cell.tooltip})`;
    btn.setAttribute("aria-label", cell.shortLabel);
    btn.addEventListener("click", () => {
      current = { ...current, wave_direction: cell.value };
      syncDirectionSelection();
      callbacks.onCommit(current);
    });
    waveButtons.set(cell.value, btn);
    compassGrid.appendChild(btn);
  }
  compassWrap.appendChild(compassGrid);

  const linearBar = document.createElement("div");
  linearBar.className = "linear-dir-bar";
  const linearButtons = new Map<LinearDirection, HTMLButtonElement>();
  for (const d of LINEAR_DIRECTIONS) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "linear-dir-btn";
    btn.innerHTML = `<span class="dir-glyph">${d.iconHtml}</span><span>${d.label}</span>`;
    btn.addEventListener("click", () => {
      current = { ...current, linear_direction: d.value };
      syncDirectionSelection();
      callbacks.onCommit(current);
    });
    linearButtons.set(d.value, btn);
    linearBar.appendChild(btn);
  }

  dirWrap.append(dirHeader, compassWrap, linearBar);

  // Color section
  const colorHeader = document.createElement("div");
  colorHeader.className = "mini-title";
  colorHeader.textContent = "Color";

  const spectrumRow = document.createElement("label");
  spectrumRow.className = "xpg-checkbox-row";
  const spectrumCheck = document.createElement("input");
  spectrumCheck.type = "checkbox";
  const spectrumBox = document.createElement("span");
  spectrumBox.className = "checkmark";
  const spectrumLbl = document.createElement("span");
  spectrumLbl.className = "checkbox-text";
  spectrumLbl.textContent = "Default color spectrum";
  spectrumRow.append(spectrumCheck, spectrumBox, spectrumLbl);

  spectrumCheck.addEventListener("change", () => {
    current = { ...current, spectrum: spectrumCheck.checked };
    refreshVisibility();
    callbacks.onCommit(current);
  });

  const picker = createColorPicker({
    color: current.color,
    onPreview: (c) => {
      current = { ...current, color: c };
      callbacks.onPreview(current);
    },
    onCommit: (c) => {
      current = { ...current, color: c };
      callbacks.onCommit(current);
    },
  });

  // Flash Save confirmation modal
  const openFlashConfirmModal = () => {
    const backdrop = document.createElement("div");
    backdrop.className = "modal-backdrop";

    const dialog = document.createElement("div");
    dialog.className = "modal-dialog flash-confirm-dialog";

    const header = document.createElement("div");
    header.className = "modal-header";
    const h2 = document.createElement("h2");
    h2.textContent = "Write Effect to RAM Flash?";
    const closeX = document.createElement("button");
    closeX.type = "button";
    closeX.className = "modal-close";
    closeX.setAttribute("aria-label", "Close");
    closeX.innerHTML = ICON_CLOSE;
    header.append(h2, closeX);

    const body = document.createElement("div");
    body.className = "modal-body";
    body.innerHTML = `
      <p class="confirm-copy">
        This writes the current hardware effect registers permanently into the D50 sticks'
        non-volatile EEPROM (<code>0x80A0 = 0xAA</code>) so it starts automatically on boot.
      </p>
      <p class="confirm-subcopy">
        EEPROM cells have finite write endurance (~10,000 cycles). Save only once you are happy
        with your color and speed; a 5-second hardware cooldown is enforced between writes.
      </p>
    `;

    const footer = document.createElement("div");
    footer.className = "modal-footer confirm-footer";
    const cancelBtn = document.createElement("button");
    cancelBtn.type = "button";
    cancelBtn.className = "xpg-btn-ghost";
    cancelBtn.textContent = "Cancel";
    const confirmBtn = document.createElement("button");
    confirmBtn.type = "button";
    confirmBtn.className = "xpg-btn-primary";
    confirmBtn.textContent = "Write to Flash";
    footer.append(cancelBtn, confirmBtn);

    dialog.append(header, body, footer);
    backdrop.appendChild(dialog);

    const close = () => {
      document.removeEventListener("keydown", onKey);
      backdrop.remove();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    closeX.addEventListener("click", close);
    cancelBtn.addEventListener("click", close);
    backdrop.addEventListener("click", (e) => {
      if (e.target === backdrop) close();
    });
    confirmBtn.addEventListener("click", () => {
      close();
      flashCooldownUntil = Date.now() + 5000;
      flashBtn.disabled = true;
      window.setTimeout(() => {
        flashBtn.disabled = !lastSupportsFlash || lastLocked;
      }, 5000);
      callbacks.onSaveFlash();
    });

    document.addEventListener("keydown", onKey);
    document.body.appendChild(backdrop);
  };

  let lastSupportsFlash = false;
  let lastLocked = false;

  // Hardware Flash Save bar
  const flashRow = document.createElement("div");
  flashRow.className = "flash-save-row";
  const flashBtn = document.createElement("button");
  flashBtn.type = "button";
  flashBtn.className = "xpg-btn-primary";
  flashBtn.textContent = "Save to RAM Flash";
  flashBtn.addEventListener("click", () => openFlashConfirmModal());
  const flashHint = document.createElement("span");
  flashHint.className = "flash-hint";
  flashRow.append(flashBtn, flashHint);

  root.append(
    effectTitle,
    effectSelect,
    strobingNote,
    brightnessSlider.element,
    speedSlider.element,
    dirWrap,
    colorHeader,
    spectrumRow,
    picker.element,
    flashRow
  );

  const syncDirectionSelection = () => {
    if (current.mode === "rainbow_wave") {
      compassWrap.style.display = "block";
      linearBar.style.display = "none";
      for (const [dir, btn] of waveButtons) {
        btn.classList.toggle("is-active", dir === current.wave_direction);
      }
      const meta = COMPASS_CELLS.find(
        (c): c is Extract<CompassCell, { kind: "dir" }> =>
          c.kind === "dir" && c.value === current.wave_direction
      );
      dirBadge.textContent = meta ? meta.tooltip : current.wave_direction;
    } else {
      compassWrap.style.display = "none";
      linearBar.style.display = "grid";
      for (const [dir, btn] of linearButtons) {
        btn.classList.toggle("is-active", dir === current.linear_direction);
      }
      const meta = LINEAR_DIRECTIONS.find((d) => d.value === current.linear_direction);
      dirBadge.textContent = meta ? meta.label : current.linear_direction;
    }
  };

  const refreshVisibility = () => {
    const m = current.mode;
    const supportsColor =
      m === "static" ||
      m === "breathing" ||
      m === "comet" ||
      m === "moving_flash" ||
      m === "strobing";
    const supportsSpectrum = m === "breathing" || m === "comet" || m === "moving_flash";
    const supportsSpeed = m !== "off" && m !== "static" && m !== "hardware_default";
    const showDir = m === "rainbow_wave" || m === "comet" || m === "moving_flash";

    const hideColorControls = !supportsColor || (supportsSpectrum && current.spectrum);
    strobingNote.style.display = m === "strobing" ? "block" : "none";
    brightnessSlider.element.style.display = hideColorControls ? "none" : "block";
    speedSlider.element.style.display = supportsSpeed ? "block" : "none";
    dirWrap.style.display = showDir ? "block" : "none";
    colorHeader.style.display = supportsColor ? "block" : "none";
    spectrumRow.style.display = supportsSpectrum ? "flex" : "none";
    picker.element.style.display = hideColorControls ? "none" : "block";

    if (showDir) {
      syncDirectionSelection();
    }
  };

  return {
    element: root,
    update(cfg, hw, lockedByCanvas) {
      current = { ...cfg };
      lastSupportsFlash = hw.capabilities.supports_flash_save;
      lastLocked = lockedByCanvas;
      effectSelect.value = cfg.mode;
      brightnessSlider.setValue(cfg.brightness);
      speedSlider.setValue(cfg.speed);
      spectrumCheck.checked = cfg.spectrum;
      picker.setColor(cfg.color);

      const inCooldown = Date.now() < flashCooldownUntil;
      flashBtn.disabled = !lastSupportsFlash || lockedByCanvas || inCooldown;
      flashHint.textContent = lastSupportsFlash
        ? "Persists across cold boot without software running"
        : "Run as Administrator for PawnIO Flash Save";

      root.classList.toggle("is-locked", lockedByCanvas);
      refreshVisibility();
    },
  };
}
