import type { DramHardwareSnapshot, LightingMode, Rgb } from "../types";
import { rgbCss, sampleSpectrum, scaleBrightness } from "../utils/color";

export interface VisualizerCallbacks {
  onSelectLed?: (flatIndex: number, isDrag: boolean) => void;
}

export interface VisualizerHandle {
  element: HTMLElement;
  setMode(mode: LightingMode, hardware: DramHardwareSnapshot): void;
  setLiveFrame(frame: Rgb[][]): void;
  setInteractiveMode(enabled: boolean, selectedMask?: boolean[]): void;
  setCompact(compact: boolean): void;
}

const SVG_NS = "http://www.w3.org/2000/svg";

function svgEl<K extends keyof SVGElementTagNameMap>(
  tag: K,
  attrs: Record<string, string | number> = {}
): SVGElementTagNameMap[K] {
  const el = document.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    el.setAttribute(k, String(v));
  }
  return el;
}

/**
 * Clean-room, high-DPI vector SVG recreation of two ADATA XPG SPECTRIX D50
 * Tungsten Grey DDR4 modules with 8-zone interpolated RGB diffuser lighting.
 */
export function createD50Visualizer(callbacks: VisualizerCallbacks = {}): VisualizerHandle {
  const root = document.createElement("div");
  root.className = "d50-visualizer";

  const stage = document.createElement("div");
  stage.className = "d50-stage";

  const svg = svgEl("svg", {
    viewBox: "0 0 360 540",
    class: "d50-svg",
  });

  const defs = svgEl("defs");

  // Brushed Tungsten Grey metallic heatsink gradient
  const metalGrad = svgEl("linearGradient", {
    id: "d50-tungsten",
    x1: "0%",
    y1: "0%",
    x2: "100%",
    y2: "100%",
  });
  metalGrad.append(
    svgEl("stop", { offset: "0%", "stop-color": "#7b8085" }),
    svgEl("stop", { offset: "35%", "stop-color": "#a7acb1" }),
    svgEl("stop", { offset: "65%", "stop-color": "#6d7278" }),
    svgEl("stop", { offset: "100%", "stop-color": "#4f5358" })
  );

  // Subtle glow filter for the RGB diffuser bar
  const glowFilter = svgEl("filter", {
    id: "d50-rgb-glow",
    x: "-60%",
    y: "-8%",
    width: "220%",
    height: "116%",
  });
  glowFilter.appendChild(
    svgEl("feGaussianBlur", { stdDeviation: "7", result: "blur" })
  );
  const merge = svgEl("feMerge");
  merge.append(
    svgEl("feMergeNode", { in: "blur" }),
    svgEl("feMergeNode", { in: "SourceGraphic" })
  );
  glowFilter.appendChild(merge);

  defs.append(metalGrad, glowFilter);
  svg.appendChild(defs);

  // Build 2 sticks side-by-side matching XPG Prime centered layout
  const stickStopElements: [SVGStopElement[], SVGStopElement[]] = [[], []];
  const stickHitZones: SVGRectElement[][] = [[], []];
  const stickGroups: SVGGElement[] = [];

  for (let s = 0; s < 2; s++) {
    const xBase = s === 0 ? 78 : 194;
    const gradId = `d50-led-grad-${s}`;
    const ledGrad = svgEl("linearGradient", {
      id: gradId,
      x1: "0%",
      y1: "0%",
      x2: "0%",
      y2: "100%",
    });
    for (let k = 0; k < 8; k++) {
      const stop = svgEl("stop", {
        offset: `${((k + 0.5) / 8) * 100}%`,
        "stop-color": "#dc4ddf",
      });
      ledGrad.appendChild(stop);
      stickStopElements[s]!.push(stop);
    }
    defs.appendChild(ledGrad);

    const g = svgEl("g", {
      class: "d50-stick",
      transform: `translate(${xBase}, 20)`,
    });

    // Top dark PCB contact edge
    g.appendChild(
      svgEl("rect", {
        x: 34,
        y: 0,
        width: 46,
        height: 14,
        rx: 2,
        fill: "#1a1a1d",
        stroke: "#2d2d32",
        "stroke-width": 1,
      })
    );

    // Main Tungsten Grey geometric armor body
    g.appendChild(
      svgEl("polygon", {
        points: "20,14 88,14 84,492 14,492 14,442 20,425",
        fill: "url(#d50-tungsten)",
        stroke: "#232528",
        "stroke-width": 1.4,
      })
    );

    // Signature XPG D50 intersecting geometric hairline grooves
    const grooveAttrs = {
      stroke: "#1c1e21",
      "stroke-width": 2.4,
      fill: "none",
      "stroke-linecap": "round",
    };
    g.appendChild(
      svgEl("polyline", { points: "38,14 86,250 28,492", ...grooveAttrs })
    );
    g.appendChild(
      svgEl("polyline", { points: "84,125 32,272 82,420", ...grooveAttrs })
    );

    // Top-right subtle crimson angular accent mark (clean-room homage)
    g.appendChild(
      svgEl("polygon", {
        points: "72,26 80,26 74,76 68,76",
        fill: "#c8102e",
        opacity: "0.9",
      })
    );

    // Angular white RGB lightbar diffuser channel (left edge with triangular notch)
    const lightbarPath =
      "M 6,18 L 22,18 L 22,190 L 34,264 L 22,338 L 22,488 L 6,488 Z";

    // Soft ambient glow behind the lightbar
    g.appendChild(
      svgEl("path", {
        d: lightbarPath,
        fill: `url(#${gradId})`,
        filter: "url(#d50-rgb-glow)",
        opacity: "0.78",
      })
    );

    // Crisp translucent white diffuser face driven by the 8-stop gradient
    g.appendChild(
      svgEl("path", {
        d: lightbarPath,
        fill: `url(#${gradId})`,
        stroke: "rgba(255,255,255,0.22)",
        "stroke-width": 1,
      })
    );

    // Subtle specular bevel along the lightbar peak
    g.appendChild(
      svgEl("polyline", {
        points: "20,192 31,264 20,336",
        fill: "none",
        stroke: "rgba(255,255,255,0.38)",
        "stroke-width": 1.3,
      })
    );

    // Interactive per-LED hit zones (used in Canvas Per-LED mode)
    const hitGroup = svgEl("g", { class: "d50-hit-zones" });
    for (let k = 0; k < 8; k++) {
      const flatIdx = s * 8 + k;
      const y = 18 + k * 58.75;
      const hit = svgEl("rect", {
        x: 2,
        y,
        width: 34,
        height: 57,
        rx: 4,
        class: "d50-led-zone",
      });
      hit.addEventListener("pointerdown", (e) => {
        if (!interactive) return;
        e.preventDefault();
        isPainting = true;
        callbacks.onSelectLed?.(flatIdx, false);
      });
      hit.addEventListener("pointerenter", () => {
        if (interactive && isPainting) {
          callbacks.onSelectLed?.(flatIdx, true);
        }
      });
      hitGroup.appendChild(hit);
      stickHitZones[s]!.push(hit);
    }
    g.appendChild(hitGroup);

    svg.appendChild(g);
    stickGroups.push(g);
  }

  let isPainting = false;
  window.addEventListener("pointerup", () => {
    isPainting = false;
  });

  // Hover SPD Tooltip (matches XPG Prime's stick hover card)
  const tooltip = document.createElement("div");
  tooltip.className = "dram-hover-tooltip";
  tooltip.style.display = "none";

  stickGroups.forEach((group, sIdx) => {
    group.addEventListener("mousemove", (e) => {
      if (interactive) {
        tooltip.style.display = "none";
        return;
      }
      const mod = latestHardware?.smbios[sIdx];
      const stick = latestHardware?.sticks[sIdx];
      if (!mod && !stick) return;
      const lines = [
        mod?.manufacturer || "A-DATA Technology",
        mod?.part_number || "AX4U36008G18I-BT50",
        mod ? `${Math.round(mod.size_mb / 1024)} GB (${mod.device_locator})` : "8 GB DDR4",
      ];
      if (stick && stick.smbus_addr7 > 0) {
        lines.push(`SMBus 0x${stick.smbus_addr7.toString(16).toUpperCase()}`);
      }
      tooltip.replaceChildren(
        ...lines.map((txt) => {
          const d = document.createElement("div");
          d.textContent = txt;
          return d;
        })
      );
      tooltip.style.left = `${e.clientX + 16}px`;
      tooltip.style.top = `${e.clientY + 16}px`;
      tooltip.style.display = "block";
    });
    group.addEventListener("mouseleave", () => {
      tooltip.style.display = "none";
    });
  });

  stage.appendChild(svg);
  root.append(stage, tooltip);

  let latestMode: LightingMode = {
    kind: "hardware",
    mode: "static",
    color: { r: 220, g: 77, b: 223 },
    brightness: 100,
    speed: 50,
    spectrum: false,
    wave_direction: "downward",
    linear_direction: "default",
  };
  let latestHardware: DramHardwareSnapshot | null = null;
  let liveCanvasFrame: Rgb[][] | null = null;
  let interactive = false;

  const paintStops = (frame: Rgb[][]) => {
    for (let s = 0; s < 2; s++) {
      const stick = frame[s] ?? [];
      for (let k = 0; k < 8; k++) {
        const c = stick[k] ?? { r: 0, g: 0, b: 0 };
        stickStopElements[s]![k]!.setAttribute("stop-color", rgbCss(c));
      }
    }
  };

  // Smooth 60 FPS preview loop ONLY while this WebView DOM exists
  const startTime = performance.now();
  const tick = (now: number) => {
    const t = (now - startTime) / 1000;
    if (latestMode.kind === "canvas") {
      if (liveCanvasFrame) {
        paintStops(liveCanvasFrame);
      }
    } else {
      const frame = renderHardwarePreview(latestMode, t);
      paintStops(frame);
    }
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);

  return {
    element: root,
    setMode(mode, hardware) {
      latestMode = mode;
      latestHardware = hardware;
    },
    setLiveFrame(frame) {
      liveCanvasFrame = frame;
    },
    setInteractiveMode(enabled, selectedMask) {
      interactive = enabled;
      root.classList.toggle("is-interactive", enabled);
      for (let s = 0; s < 2; s++) {
        for (let k = 0; k < 8; k++) {
          const flat = s * 8 + k;
          const isSel = selectedMask ? Boolean(selectedMask[flat]) : false;
          stickHitZones[s]![k]!.classList.toggle("is-selected", isSel);
        }
      }
    },
    setCompact(compact) {
      root.classList.toggle("is-compact", compact);
    },
  };
}

function speedStepIndex(speedPct: number): number {
  if (speedPct <= 12) return 0; // 1% slowest (+2)
  if (speedPct <= 37) return 1; // 25% (+1)
  if (speedPct <= 62) return 2; // 50% (0)
  if (speedPct <= 87) return 3; // 75% (-1)
  return 4; // 100% fastest (-2)
}

function renderHardwarePreview(hw: Extract<LightingMode, { kind: "hardware" }>, t: number): Rgb[][] {
  const step = speedStepIndex(hw.speed);
  const scaledBase = scaleBrightness(hw.color, hw.brightness);
  const specBase = hw.spectrum ? { r: 255, g: 255, b: 255 } : scaledBase;
  const frame: Rgb[][] = [
    new Array<Rgb>(8).fill({ r: 0, g: 0, b: 0 }),
    new Array<Rgb>(8).fill({ r: 0, g: 0, b: 0 }),
  ];

  // Exact 8-LED cycle durations (frames * frame_ms[step] / 1000) matching Table B:
  const breathingCycle = (188 * [50, 40, 30, 20, 10][step]!) / 1000;
  const strobingCycle = (50 * [50, 45, 40, 35, 30][step]!) / 1000;
  const colorCycleSec = (255 * [53, 42, 31, 20, 9][step]!) / 1000;
  const rainbowCycleSec = (255 * [20, 17.5, 15, 12.5, 10][step]!) / 1000;
  const cometFrames = hw.linear_direction === "back_and_forth" ? 42 : 18;
  const cometCycleSec = (cometFrames * [140, 120, 100, 80, 60][step]!) / 1000;
  const flashFrames = hw.linear_direction === "back_and_forth" ? 62 : 32;
  const flashCycleSec = (flashFrames * [61, 54, 47, 40, 33][step]!) / 1000;
  const waveCycleSec = (50 * [54, 47, 40, 33, 26][step]!) / 1000;
  const yoyoCycleSec = (112 * [31.875, 27.7, 23.125, 18.75, 14.375][step]!) / 1000;
  const starryCycleSec = (25 * [47.5, 40, 32.5, 25, 17.5][step]!) / 1000;

  for (let s = 0; s < 2; s++) {
    for (let k = 0; k < 8; k++) {
      let c: Rgb = { r: 0, g: 0, b: 0 };
      const y = k / 7;
      switch (hw.mode) {
        case "off":
          c = { r: 0, g: 0, b: 0 };
          break;
        case "static":
          c = scaledBase;
          break;
        case "breathing": {
          const cyc = Math.floor(t / breathingCycle);
          const local = (t / breathingCycle) % 1;
          const pulse = 0.5 - 0.5 * Math.cos(local * 2 * Math.PI);
          const base = hw.spectrum ? sampleSpectrum(cyc / 6) : scaledBase;
          c = {
            r: Math.round(base.r * pulse),
            g: Math.round(base.g * pulse),
            b: Math.round(base.b * pulse),
          };
          break;
        }
        case "strobing": {
          const on = ((t / strobingCycle) % 1) < 0.25;
          c = on ? scaledBase : { r: 0, g: 0, b: 0 };
          break;
        }
        case "color_cycle":
          c = sampleSpectrum(t / colorCycleSec);
          break;
        case "hardware_default": {
          const phase = t / rainbowCycleSec - y;
          c = sampleSpectrum(phase);
          break;
        }
        case "rainbow_wave": {
          const base = t / rainbowCycleSec;
          const dir = hw.wave_direction;
          let phase = base - y;
          if (dir === "upward") phase = base + y;
          else if (dir === "downward") phase = base - y;
          else if (dir === "right_to_left") phase = t / colorCycleSec + s * 0.28;
          else if (dir === "left_to_right") phase = t / colorCycleSec - s * 0.28;
          else if (dir === "lower_left") phase = base - y + s * 0.28;
          else if (dir === "lower_right") phase = base - y - s * 0.28;
          else if (dir === "upper_left") phase = base + y + s * 0.28;
          else phase = base + y - s * 0.28;
          c = sampleSpectrum(phase);
          break;
        }
        case "wave":
          c = sampleSpectrum(t / waveCycleSec - y * 0.65);
          break;
        case "comet":
        case "moving_flash": {
          const cycSec = hw.mode === "comet" ? cometCycleSec : flashCycleSec;
          const norm = (t / cycSec) % 1;
          const dir = hw.linear_direction;
          let pos = norm;
          if (dir === "opposite") {
            pos = 1 - norm;
          } else if (dir === "back_and_forth") {
            pos = norm < 0.5 ? norm * 2 : 2 - norm * 2;
          }
          const dist = Math.abs(y - pos);
          const tail = hw.mode === "comet" ? 0.42 : 0.24;
          const intensity = Math.max(0, 1 - dist / tail);
          const base = hw.spectrum ? sampleSpectrum(t / (cycSec * 2.5) + y * 0.35) : specBase;
          c = {
            r: Math.round(base.r * intensity * intensity),
            g: Math.round(base.g * intensity * intensity),
            b: Math.round(base.b * intensity * intensity),
          };
          break;
        }
        case "glowing_yo_yo": {
          const norm = (t / yoyoCycleSec) % 1;
          const pos = norm < 0.5 ? norm * 2 : 2 - norm * 2;
          const intensity = Math.max(0, 1 - Math.abs(y - pos) * 2.4);
          const base = sampleSpectrum(t / (yoyoCycleSec * 3));
          c = {
            r: Math.round(base.r * intensity),
            g: Math.round(base.g * intensity),
            b: Math.round(base.b * intensity),
          };
          break;
        }
        case "starry_night": {
          const tw = 0.5 + 0.5 * Math.sin((t / starryCycleSec) * 1.4 + s * 2.9 + k * 2.3);
          const base = sampleSpectrum(s * 0.22 + k * 0.12 + t / (starryCycleSec * 8));
          c = {
            r: Math.round(base.r * tw * tw),
            g: Math.round(base.g * tw * tw),
            b: Math.round(base.b * tw * tw),
          };
          break;
        }
      }
      frame[s]![k] = c;
    }
  }
  return frame;
}
