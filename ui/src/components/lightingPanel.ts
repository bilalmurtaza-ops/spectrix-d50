import type {
  DramHardwareSnapshot,
  HardwareConfig,
  HardwareMode,
  LinearDirection,
  WaveDirection,
} from "../types";
import { createColorPicker } from "./colorPicker";
import { createXpgSlider } from "./sliders";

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

const WAVE_DIRECTIONS: Array<{ value: WaveDirection; label: string }> = [
  { value: "right_to_left", label: "Right to Left" },
  { value: "left_to_right", label: "Left to Right" },
  { value: "upward", label: "Upward" },
  { value: "downward", label: "Downward" },
  { value: "upper_left", label: "Bottom right to upper left" },
  { value: "lower_left", label: "Upper right to bottom left" },
  { value: "upper_right", label: "Bottom left to upper right" },
  { value: "lower_right", label: "Upper left to bottom right" },
];

const LINEAR_DIRECTIONS: Array<{ value: LinearDirection; label: string }> = [
  { value: "default", label: "Default" },
  { value: "opposite", label: "Opposite" },
  { value: "back_and_forth", label: "Back and Forth" },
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

  // Direction dropdown
  const dirWrap = document.createElement("div");
  dirWrap.className = "direction-wrap";
  const dirTitle = document.createElement("div");
  dirTitle.className = "mini-title";
  dirTitle.textContent = "Direction";
  const dirSelect = document.createElement("select");
  dirSelect.className = "xpg-select";
  dirWrap.append(dirTitle, dirSelect);

  dirSelect.addEventListener("change", () => {
    if (current.mode === "rainbow_wave") {
      current = { ...current, wave_direction: dirSelect.value as WaveDirection };
    } else {
      current = { ...current, linear_direction: dirSelect.value as LinearDirection };
    }
    callbacks.onCommit(current);
  });

  // Hardware Flash Save bar
  const flashRow = document.createElement("div");
  flashRow.className = "flash-save-row";
  const flashBtn = document.createElement("button");
  flashBtn.type = "button";
  flashBtn.className = "xpg-btn-primary";
  flashBtn.textContent = "Save to RAM Flash";
  flashBtn.addEventListener("click", () => callbacks.onSaveFlash());
  const flashHint = document.createElement("span");
  flashHint.className = "flash-hint";
  flashRow.append(flashBtn, flashHint);

  root.append(
    effectTitle,
    effectSelect,
    brightnessSlider.element,
    speedSlider.element,
    colorHeader,
    spectrumRow,
    picker.element,
    dirWrap,
    flashRow
  );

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
    brightnessSlider.element.style.display = hideColorControls ? "none" : "block";
    speedSlider.element.style.display = supportsSpeed ? "block" : "none";
    colorHeader.style.display = supportsColor ? "block" : "none";
    spectrumRow.style.display = supportsSpectrum ? "flex" : "none";
    picker.element.style.display = hideColorControls ? "none" : "block";
    dirWrap.style.display = showDir ? "block" : "none";

    if (showDir) {
      dirSelect.replaceChildren();
      if (m === "rainbow_wave") {
        for (const d of WAVE_DIRECTIONS) {
          const o = document.createElement("option");
          o.value = d.value;
          o.textContent = d.label;
          dirSelect.appendChild(o);
        }
        dirSelect.value = current.wave_direction;
      } else {
        for (const d of LINEAR_DIRECTIONS) {
          const o = document.createElement("option");
          o.value = d.value;
          o.textContent = d.label;
          dirSelect.appendChild(o);
        }
        dirSelect.value = current.linear_direction;
      }
    }
  };

  return {
    element: root,
    update(cfg, hw, lockedByCanvas) {
      current = { ...cfg };
      effectSelect.value = cfg.mode;
      brightnessSlider.setValue(cfg.brightness);
      speedSlider.setValue(cfg.speed);
      spectrumCheck.checked = cfg.spectrum;
      picker.setColor(cfg.color);

      flashBtn.disabled = !hw.capabilities.supports_flash_save || lockedByCanvas;
      flashHint.textContent = hw.capabilities.supports_flash_save
        ? "Persists across cold boot without software running"
        : "Run as Administrator for PawnIO Flash Save";

      root.classList.toggle("is-locked", lockedByCanvas);
      refreshVisibility();
    },
  };
}
