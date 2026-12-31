import { SPECTRUM_STOPS, type CanvasConfig, type CanvasMode, type Rgb } from "../types";
import { hexToRgb, rgbCss, rgbToHex } from "../utils/color";
import { arrowSvg, ICON_CLOSE } from "../utils/icons";
import { createXpgSlider } from "./sliders";

export interface CanvasPanelCallbacks {
  onCommit: (cfg: CanvasConfig) => void;
  onSelectionChanged: (selectedMask: boolean[]) => void;
}

export interface CanvasPanelHandle {
  element: HTMLElement;
  update(cfg: CanvasConfig, audioBands: number[]): void;
  toggleLedFromVisualizer(flatIdx: number, isDrag: boolean): void;
  getSelectedMask(): boolean[];
}

const CANVAS_MODES: Array<{ value: CanvasMode; label: string }> = [
  { value: "per_led_static", label: "Per-LED Custom (16 Zones)" },
  { value: "color_wave", label: "Color Wave (360°)" },
  { value: "color_cycle", label: "Color Cycle" },
  { value: "breathing", label: "Breathing" },
  { value: "ripple", label: "Ripple" },
  { value: "fire", label: "Fire" },
  { value: "rain", label: "Rain" },
  { value: "reactive", label: "Reactive Pulse" },
  { value: "audio_reactive", label: "Audio Reactive (WASAPI FFT)" },
];

export function createCanvasPanel(callbacks: CanvasPanelCallbacks): CanvasPanelHandle {
  const root = document.createElement("div");
  root.className = "canvas-panel";

  let current: CanvasConfig = {
    mode: "color_wave",
    per_led: new Array<Rgb>(16).fill({ r: 228, g: 0, b: 43 }),
    active_mask: new Array<boolean>(16).fill(true),
    palette: SPECTRUM_STOPS.slice(0, 3),
    spectrum: true,
    brightness: 80,
    speed: 50,
    angle: 90,
    bandwidth: 50,
    audio_sensitivity: 100,
  };

  const selectedLeds = new Array<boolean>(16).fill(true);

  const title = document.createElement("div");
  title.className = "section-title";
  title.textContent = "Canvas Effect (20 FPS)";

  const modeSelect = document.createElement("select");
  modeSelect.className = "xpg-select";
  for (const m of CANVAS_MODES) {
    const opt = document.createElement("option");
    opt.value = m.value;
    opt.textContent = m.label;
    modeSelect.appendChild(opt);
  }
  modeSelect.addEventListener("change", () => {
    current = { ...current, mode: modeSelect.value as CanvasMode };
    refreshControls();
    callbacks.onCommit(current);
  });

  // Per-LED Interactive Selection & Paint Box
  const perLedSection = document.createElement("div");
  perLedSection.className = "per-led-section";

  const quickSelRow = document.createElement("div");
  quickSelRow.className = "quick-sel-row";
  const makeSelBtn = (label: string, fn: () => void) => {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "xpg-btn-ghost";
    b.textContent = label;
    b.addEventListener("click", fn);
    return b;
  };
  quickSelRow.append(
    makeSelBtn("All 16", () => {
      selectedLeds.fill(true);
      callbacks.onSelectionChanged([...selectedLeds]);
    }),
    makeSelBtn("Stick 1", () => {
      selectedLeds.forEach((_, i) => (selectedLeds[i] = i < 8));
      callbacks.onSelectionChanged([...selectedLeds]);
    }),
    makeSelBtn("Stick 2", () => {
      selectedLeds.forEach((_, i) => (selectedLeds[i] = i >= 8));
      callbacks.onSelectionChanged([...selectedLeds]);
    }),
    makeSelBtn("Toggle Mask", () => {
      const nextMask = [...current.active_mask];
      for (let i = 0; i < 16; i++) {
        if (selectedLeds[i]) nextMask[i] = !nextMask[i];
      }
      current = { ...current, active_mask: nextMask };
      callbacks.onCommit(current);
    })
  );

  const paintRow = document.createElement("div");
  paintRow.className = "paint-row";
  const paintLbl = document.createElement("span");
  paintLbl.textContent = "Paint selected LEDs:";
  const paintInput = document.createElement("input");
  paintInput.type = "color";
  paintInput.className = "native-color-well";
  paintInput.value = "#E4002B";
  const paintHex = document.createElement("span");
  paintHex.className = "paint-hex";
  paintHex.textContent = "#E4002B";

  paintInput.addEventListener("input", () => {
    const rgb = hexToRgb(paintInput.value);
    if (!rgb) return;
    paintHex.textContent = `#${rgbToHex(rgb)}`;
    const nextLeds = [...current.per_led];
    const nextMask = [...current.active_mask];
    for (let i = 0; i < 16; i++) {
      if (selectedLeds[i]) {
        nextLeds[i] = rgb;
        nextMask[i] = true;
      }
    }
    current = { ...current, per_led: nextLeds, active_mask: nextMask };
    callbacks.onCommit(current);
  });

  paintRow.append(paintLbl, paintInput, paintHex);

  const hint = document.createElement("div");
  hint.className = "per-led-hint";
  hint.textContent = "Tip: Click or drag directly across the 16 LEDs on the RAM sticks.";
  perLedSection.append(quickSelRow, paintRow, hint);

  // Shared Brightness & Speed sliders
  const brightnessSlider = createXpgSlider({
    label: "Brightness",
    min: 0,
    max: 100,
    value: current.brightness,
    onInput: (v) => {
      current = { ...current, brightness: v };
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
    value: current.speed,
    onInput: (v) => {
      current = { ...current, speed: v };
    },
    onCommit: (v) => {
      current = { ...current, speed: v };
      callbacks.onCommit(current);
    },
  });

  const angleWrap = document.createElement("div");
  angleWrap.className = "angle-wrap";

  const angleSlider = createXpgSlider({
    label: "Wave Angle",
    min: 0,
    max: 360,
    unit: "°",
    value: current.angle,
    onInput: (v) => {
      current = { ...current, angle: v };
      syncAngleButtons();
    },
    onCommit: (v) => {
      current = { ...current, angle: v };
      syncAngleButtons();
      callbacks.onCommit(current);
    },
  });

  const ANGLE_PRESETS: Array<{ rotateDeg: number; deg: number; label: string }> = [
    { rotateDeg: -90, deg: 180, label: "Right to Left (180°)" },
    { rotateDeg: 90, deg: 0, label: "Left to Right (0°)" },
    { rotateDeg: 0, deg: 90, label: "Upward (90°)" },
    { rotateDeg: 180, deg: 270, label: "Downward (270°)" },
    { rotateDeg: -45, deg: 135, label: "Upper Left (135°)" },
    { rotateDeg: 45, deg: 45, label: "Upper Right (45°)" },
    { rotateDeg: -135, deg: 225, label: "Lower Left (225°)" },
    { rotateDeg: 135, deg: 315, label: "Lower Right (315°)" },
  ];

  const angleQuickRow = document.createElement("div");
  angleQuickRow.className = "angle-quick-row";
  const angleQuickButtons = new Map<number, HTMLButtonElement>();
  for (const preset of ANGLE_PRESETS) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "angle-quick-btn";
    b.innerHTML = arrowSvg(preset.rotateDeg, 12);
    b.title = preset.label;
    b.setAttribute("aria-label", preset.label);
    b.addEventListener("click", () => {
      current = { ...current, angle: preset.deg };
      angleSlider.setValue(preset.deg);
      syncAngleButtons();
      callbacks.onCommit(current);
    });
    angleQuickButtons.set(preset.deg, b);
    angleQuickRow.appendChild(b);
  }

  const syncAngleButtons = () => {
    for (const [deg, b] of angleQuickButtons) {
      b.classList.toggle("is-active", current.angle === deg);
    }
  };

  angleWrap.append(angleSlider.element, angleQuickRow);

  const bandwidthSlider = createXpgSlider({
    label: "Bandwidth",
    min: 10,
    max: 200,
    value: current.bandwidth,
    onInput: (v) => {
      current = { ...current, bandwidth: v };
    },
    onCommit: (v) => {
      current = { ...current, bandwidth: v };
      callbacks.onCommit(current);
    },
  });

  const audioSensSlider = createXpgSlider({
    label: "Audio Gain",
    min: 25,
    max: 300,
    value: current.audio_sensitivity,
    onInput: (v) => {
      current = { ...current, audio_sensitivity: v };
    },
    onCommit: (v) => {
      current = { ...current, audio_sensitivity: v };
      callbacks.onCommit(current);
    },
  });

  // Palette Section (Spectrum toggle + custom stops)
  const paletteWrap = document.createElement("div");
  paletteWrap.className = "palette-wrap";

  const specRow = document.createElement("label");
  specRow.className = "xpg-checkbox-row";
  const specCheck = document.createElement("input");
  specCheck.type = "checkbox";
  const specBox = document.createElement("span");
  specBox.className = "checkmark";
  const specTxt = document.createElement("span");
  specTxt.className = "checkbox-text";
  specTxt.textContent = "Default color spectrum";
  specRow.append(specCheck, specBox, specTxt);

  specCheck.addEventListener("change", () => {
    current = { ...current, spectrum: specCheck.checked };
    refreshControls();
    callbacks.onCommit(current);
  });

  const stopsWrap = document.createElement("div");
  stopsWrap.className = "stops-wrap";
  const stopsRow = document.createElement("div");
  stopsRow.className = "stops-row";
  const addStopBtn = document.createElement("button");
  addStopBtn.type = "button";
  addStopBtn.className = "xpg-btn-ghost";
  addStopBtn.textContent = "+ Color Stop";
  addStopBtn.addEventListener("click", () => {
    if (current.palette.length >= 12) return;
    current = {
      ...current,
      palette: [...current.palette, { r: 228, g: 0, b: 43 }],
    };
    renderStops();
    callbacks.onCommit(current);
  });
  stopsWrap.append(stopsRow, addStopBtn);
  paletteWrap.append(specRow, stopsWrap);

  // Audio Spectrum Mini-Meter
  const audioMeterWrap = document.createElement("div");
  audioMeterWrap.className = "audio-meter-wrap";
  const audioTitle = document.createElement("div");
  audioTitle.className = "mini-title";
  audioTitle.textContent = "Live WASAPI 8-Band Spectrum";
  const meterBarsRow = document.createElement("div");
  meterBarsRow.className = "audio-meter-bars";
  const meterBars: HTMLElement[] = [];
  for (let i = 0; i < 8; i++) {
    const col = document.createElement("div");
    col.className = "audio-bar-slot";
    const fill = document.createElement("div");
    fill.className = "audio-bar-fill";
    col.appendChild(fill);
    meterBarsRow.appendChild(col);
    meterBars.push(fill);
  }
  audioMeterWrap.append(audioTitle, meterBarsRow);

  root.append(
    title,
    modeSelect,
    perLedSection,
    brightnessSlider.element,
    speedSlider.element,
    angleWrap,
    bandwidthSlider.element,
    audioSensSlider.element,
    paletteWrap,
    audioMeterWrap
  );

  const renderStops = () => {
    stopsRow.replaceChildren();
    current.palette.forEach((c, idx) => {
      const chip = document.createElement("div");
      chip.className = "stop-chip";
      const inp = document.createElement("input");
      inp.type = "color";
      inp.className = "stop-color-input";
      inp.value = `#${rgbToHex(c)}`;
      inp.style.backgroundColor = rgbCss(c);
      inp.addEventListener("input", () => {
        const rgb = hexToRgb(inp.value);
        if (!rgb) return;
        const next = [...current.palette];
        next[idx] = rgb;
        current = { ...current, palette: next };
        inp.style.backgroundColor = rgbCss(rgb);
        callbacks.onCommit(current);
      });
      chip.appendChild(inp);
      if (current.palette.length > 1) {
        const rm = document.createElement("button");
        rm.type = "button";
        rm.className = "stop-rm";
        rm.setAttribute("aria-label", "Remove color stop");
        rm.innerHTML = ICON_CLOSE;
        rm.addEventListener("click", () => {
          const next = current.palette.filter((_, i) => i !== idx);
          current = { ...current, palette: next };
          renderStops();
          callbacks.onCommit(current);
        });
        chip.appendChild(rm);
      }
      stopsRow.appendChild(chip);
    });
  };

  const refreshControls = () => {
    const m = current.mode;
    perLedSection.style.display = m === "per_led_static" ? "block" : "none";
    speedSlider.element.style.display = m === "per_led_static" || m === "audio_reactive" ? "none" : "block";
    angleWrap.style.display = m === "color_wave" ? "block" : "none";
    if (m === "color_wave") {
      syncAngleButtons();
    }
    bandwidthSlider.element.style.display = m === "color_wave" || m === "ripple" ? "block" : "none";
    audioSensSlider.element.style.display = m === "audio_reactive" ? "block" : "none";
    audioMeterWrap.style.display = m === "audio_reactive" ? "block" : "none";

    const usesPalette = m !== "per_led_static" && m !== "fire";
    paletteWrap.style.display = usesPalette ? "block" : "none";
    stopsWrap.style.display = usesPalette && !current.spectrum ? "block" : "none";
  };

  return {
    element: root,
    update(cfg, audioBands) {
      current = {
        ...cfg,
        per_led: [...cfg.per_led],
        active_mask: [...cfg.active_mask],
        palette: [...cfg.palette],
      };
      modeSelect.value = cfg.mode;
      brightnessSlider.setValue(cfg.brightness);
      speedSlider.setValue(cfg.speed);
      angleSlider.setValue(cfg.angle);
      bandwidthSlider.setValue(cfg.bandwidth);
      audioSensSlider.setValue(cfg.audio_sensitivity);
      specCheck.checked = cfg.spectrum;
      renderStops();
      refreshControls();
      for (let i = 0; i < 8; i++) {
        const pct = Math.max(4, Math.min(100, Math.round((audioBands[i] ?? 0) * 100)));
        meterBars[i]!.style.height = `${pct}%`;
      }
    },
    toggleLedFromVisualizer(flatIdx, isDrag) {
      if (current.mode !== "per_led_static") return;
      if (!isDrag) {
        selectedLeds[flatIdx] = !selectedLeds[flatIdx];
      } else {
        selectedLeds[flatIdx] = true;
      }
      callbacks.onSelectionChanged([...selectedLeds]);
    },
    getSelectedMask() {
      return [...selectedLeds];
    },
  };
}
