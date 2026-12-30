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
    viewBox: "0 0 420 560",
    class: "d50-svg",
    "shape-rendering": "geometricPrecision",
  });

  const defs = svgEl("defs");

  // Studio ambient shadow behind each vertical module
  const stickShadow = svgEl("filter", {
    id: "d50-stick-shadow",
    x: "-20%",
    y: "-8%",
    width: "150%",
    height: "118%",
  });
  stickShadow.appendChild(
    svgEl("feDropShadow", {
      dx: "0",
      dy: "10",
      stdDeviation: "9",
      "flood-color": "#000000",
      "flood-opacity": "0.68",
    })
  );

  // Dual-layer optical RGB bloom for frosted acrylic diffuser glow
  const bloomFilter = svgEl("filter", {
    id: "d50-rgb-bloom",
    x: "-120%",
    y: "-10%",
    width: "340%",
    height: "120%",
  });
  bloomFilter.appendChild(
    svgEl("feGaussianBlur", {
      in: "SourceGraphic",
      stdDeviation: "11",
      result: "wide",
    })
  );
  bloomFilter.appendChild(
    svgEl("feGaussianBlur", {
      in: "SourceGraphic",
      stdDeviation: "3.5",
      result: "tight",
    })
  );
  const bloomMerge = svgEl("feMerge");
  bloomMerge.append(
    svgEl("feMergeNode", { in: "wide" }),
    svgEl("feMergeNode", { in: "tight" }),
    svgEl("feMergeNode", { in: "SourceGraphic" })
  );
  bloomFilter.appendChild(bloomMerge);

  // Soft blur for RGB light reflecting across the left brushed-aluminum bevel
  const spillFilter = svgEl("filter", {
    id: "d50-metal-spill",
    x: "-40%",
    y: "-6%",
    width: "180%",
    height: "112%",
  });
  spillFilter.appendChild(svgEl("feGaussianBlur", { stdDeviation: "5" }));

  // Subtle horizontal-anodized brushed metal grain clipped cleanly inside heatsink facets
  const brushedGrain = svgEl("filter", {
    id: "d50-brushed-grain",
    x: "0%",
    y: "0%",
    width: "100%",
    height: "100%",
  });
  brushedGrain.appendChild(
    svgEl("feTurbulence", {
      type: "fractalNoise",
      baseFrequency: "0.014 0.75",
      numOctaves: "2",
      seed: "7",
      result: "noise",
    })
  );
  brushedGrain.appendChild(
    svgEl("feColorMatrix", {
      type: "matrix",
      in: "noise",
      values: "0 0 0 0 0.85  0 0 0 0 0.88  0 0 0 0 0.92  0 0 0 0.065 0",
      result: "tint",
    })
  );
  brushedGrain.appendChild(
    svgEl("feComposite", {
      in: "tint",
      in2: "SourceGraphic",
      operator: "in",
    })
  );

  // 5 directional Tungsten Grey anodized aluminum planar facet shaders
  const makeMetalGrad = (
    id: string,
    x1: string,
    y1: string,
    x2: string,
    y2: string,
    stops: Array<[string, string]>
  ) => {
    const g = svgEl("linearGradient", { id, x1, y1, x2, y2 });
    for (const [offset, color] of stops) {
      g.appendChild(svgEl("stop", { offset, "stop-color": color }));
    }
    return g;
  };

  const facetTl = makeMetalGrad("d50-facet-tl", "0%", "0%", "100%", "65%", [
    ["0%", "#a5abb3"],
    ["48%", "#828890"],
    ["100%", "#595e66"],
  ]);
  const facetTr = makeMetalGrad("d50-facet-tr", "15%", "0%", "100%", "100%", [
    ["0%", "#c0c6cf"],
    ["42%", "#8e949c"],
    ["100%", "#5c626a"],
  ]);
  const facetMid = makeMetalGrad("d50-facet-mid", "0%", "15%", "100%", "85%", [
    ["0%", "#6a7078"],
    ["45%", "#949aa3"],
    ["100%", "#4e535a"],
  ]);
  const facetBl = makeMetalGrad("d50-facet-bl", "0%", "0%", "100%", "100%", [
    ["0%", "#70767e"],
    ["55%", "#545961"],
    ["100%", "#3b3f46"],
  ]);
  const facetBr = makeMetalGrad("d50-facet-br", "0%", "0%", "100%", "100%", [
    ["0%", "#5e636b"],
    ["50%", "#4a4f56"],
    ["100%", "#35393f"],
  ]);

  // Gold DDR4 contact finger metallic sheen
  const goldPinGrad = makeMetalGrad("d50-gold-pin", "0%", "0%", "100%", "0%", [
    ["0%", "#8a6820"],
    ["35%", "#e2bd5e"],
    ["68%", "#fff0b3"],
    ["100%", "#a87f2d"],
  ]);

  // Matte dark fiberglass DDR4 PCB substrate
  const pcbGrad = makeMetalGrad("d50-pcb-grad", "0%", "0%", "100%", "0%", [
    ["0%", "#111316"],
    ["55%", "#1b1e23"],
    ["100%", "#14161a"],
  ]);

  // Frosted acrylic diffuser gloss & bevel shading
  const acrylicSheen = svgEl("linearGradient", {
    id: "d50-acrylic-sheen",
    x1: "0%",
    y1: "0%",
    x2: "100%",
    y2: "0%",
  });
  acrylicSheen.append(
    svgEl("stop", { offset: "0%", "stop-color": "#ffffff", "stop-opacity": "0.34" }),
    svgEl("stop", { offset: "24%", "stop-color": "#ffffff", "stop-opacity": "0.08" }),
    svgEl("stop", { offset: "72%", "stop-color": "#000000", "stop-opacity": "0.06" }),
    svgEl("stop", { offset: "100%", "stop-color": "#000000", "stop-opacity": "0.28" })
  );

  // Horizontal attenuation mask for RGB reflection across the metal bevel
  const spillMaskGrad = svgEl("linearGradient", {
    id: "d50-spill-mask-grad",
    x1: "0%",
    y1: "0%",
    x2: "100%",
    y2: "0%",
  });
  spillMaskGrad.append(
    svgEl("stop", { offset: "0%", "stop-color": "#ffffff", "stop-opacity": "0.52" }),
    svgEl("stop", { offset: "55%", "stop-color": "#ffffff", "stop-opacity": "0.14" }),
    svgEl("stop", { offset: "100%", "stop-color": "#ffffff", "stop-opacity": "0" })
  );

  const spillMask = svgEl("mask", {
    id: "d50-spill-mask",
    maskUnits: "userSpaceOnUse",
    maskContentUnits: "userSpaceOnUse",
    x: 20,
    y: 12,
    width: 44,
    height: 496,
  });
  spillMask.appendChild(
    svgEl("rect", {
      x: 20,
      y: 12,
      width: 44,
      height: 496,
      fill: "url(#d50-spill-mask-grad)",
    })
  );

  defs.append(
    stickShadow,
    bloomFilter,
    spillFilter,
    brushedGrain,
    facetTl,
    facetTr,
    facetMid,
    facetBl,
    facetBr,
    goldPinGrad,
    pcbGrad,
    acrylicSheen,
    spillMaskGrad,
    spillMask
  );
  svg.appendChild(defs);

  // Build 2 vertical CAD-grade DDR4 sticks centered in 420x560 viewBox
  const stickStopElements: [SVGStopElement[], SVGStopElement[]] = [[], []];
  const stickHitZones: SVGRectElement[][] = [[], []];
  const stickGroups: SVGGElement[] = [];

  const bodySilhouettePath =
    "M 22,20 L 30,12 L 98,12 L 106,20 L 106,500 L 98,508 L 30,508 L 22,498 L 22,438 L 28,422 L 22,406 Z";
  const diffuserPath =
    "M 9,20 L 23,20 L 23,186 L 37,260 L 23,334 L 23,500 L 9,500 Q 5,500 5,496 L 5,24 Q 5,20 9,20 Z";
  const bezelPath =
    "M 3,17 L 26,17 L 26,184 L 40,260 L 26,336 L 26,503 L 3,503 Z";
  const pcbPath =
    "M 103,18 L 116,18 L 122,24 L 122,58 A 6,6 0 0,0 122,70 L 122,277 L 112,280 L 112,290 L 122,293 L 122,450 A 6,6 0 0,0 122,462 L 122,496 L 116,502 L 103,502 Z";

  for (let s = 0; s < 2; s++) {
    const xBase = s === 0 ? 58 : 232;
    const gradId = `d50-led-grad-${s}`;
    const clipId = `d50-body-clip-${s}`;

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

    const bodyClip = svgEl("clipPath", { id: clipId });
    bodyClip.appendChild(svgEl("path", { d: bodySilhouettePath }));
    defs.append(ledGrad, bodyClip);

    const g = svgEl("g", {
      class: "d50-stick",
      transform: `translate(${xBase}, 20)`,
    });

    // Outer ambient shadow wrapper
    const stickBodyGroup = svgEl("g", { filter: "url(#d50-stick-shadow)" });

    // 1. DDR4 PCB Substrate & Gold Contact Edge (right side of module)
    const pcbGroup = svgEl("g", { class: "d50-pcb" });
    pcbGroup.appendChild(
      svgEl("path", {
        d: pcbPath,
        fill: "url(#d50-pcb-grad)",
        stroke: "#262930",
        "stroke-width": 1,
      })
    );
    // Subtle dark silkscreen edge line & micro SMD accent pads
    pcbGroup.appendChild(
      svgEl("line", {
        x1: 108,
        y1: 24,
        x2: 108,
        y2: 496,
        stroke: "#282c34",
        "stroke-width": 0.9,
      })
    );
    for (const smdY of [94, 152, 344, 408]) {
      pcbGroup.appendChild(
        svgEl("rect", {
          x: 109.5,
          y: smdY,
          width: 2.5,
          height: 6,
          rx: 0.6,
          fill: "#3a3e47",
        })
      );
    }
    // Gold contact fingers avoiding retention notches (58..70, 450..462) and DDR4 key notch (277..293)
    const appendGoldPins = (yStart: number, yEnd: number) => {
      for (let py = yStart; py <= yEnd; py += 4.2) {
        pcbGroup.appendChild(
          svgEl("rect", {
            x: 114.2,
            y: py.toFixed(1),
            width: 7.4,
            height: 2.4,
            rx: 0.9,
            fill: "url(#d50-gold-pin)",
          })
        );
      }
    };
    appendGoldPins(26, 53);
    appendGoldPins(74, 272);
    appendGoldPins(298, 445);
    appendGoldPins(466, 493);
    stickBodyGroup.appendChild(pcbGroup);

    // 2. Machined Tungsten Grey Heatsink Facets (clipped cleanly to chamfered silhouette)
    const armorGroup = svgEl("g", { "clip-path": `url(#${clipId})` });
    armorGroup.appendChild(
      svgEl("path", {
        d: bodySilhouettePath,
        fill: "url(#d50-facet-br)",
      })
    );

    // 6 mathematically sealed planar facets meeting along (44,12)->(106,246)->(32,508) and (106,118)->(22,294)->(106,442)
    const facetPolygons: Array<[string, string]> = [
      ["22,12 44,12 84.2,163.7 22,294", "url(#d50-facet-tl)"],
      ["44,12 106,12 106,118 84.2,163.7", "url(#d50-facet-tr)"],
      ["84.2,163.7 106,118 106,246", "url(#d50-facet-mid)"],
      ["84.2,163.7 106,246 69.0,376.9 22,294", "url(#d50-facet-mid)"],
      ["22,294 69.0,376.9 32,508 22,508", "url(#d50-facet-bl)"],
      ["106,246 106,442 69.0,376.9", "url(#d50-facet-bl)"],
      ["69.0,376.9 106,442 106,508 32,508", "url(#d50-facet-br)"],
    ];
    for (const [points, fill] of facetPolygons) {
      armorGroup.appendChild(svgEl("polygon", { points, fill }));
    }

    // Subtle anisotropic brushed-aluminum surface grain across the heatsink planes
    armorGroup.appendChild(
      svgEl("rect", {
        x: 22,
        y: 12,
        width: 84,
        height: 496,
        fill: "#ffffff",
        filter: "url(#d50-brushed-grain)",
      })
    );

    // Subtle chamfered crimson anodized geometric accent near top-right edge (clean-room homage, zero logos)
    armorGroup.appendChild(
      svgEl("polygon", {
        points: "83,22 93,22 86,74 77,74",
        fill: "#c8102e",
        opacity: "0.92",
      })
    );

    // 3-layer CNC beveled V-grooves along both intersecting geometric ridge lines
    const grooveLines = ["44,12 106,246 32,508", "106,118 22,294 106,442"];
    for (const points of grooveLines) {
      armorGroup.appendChild(
        svgEl("polyline", {
          points,
          transform: "translate(0.9, 1.1)",
          fill: "none",
          stroke: "rgba(255,255,255,0.22)",
          "stroke-width": 1.0,
          "stroke-linecap": "round",
          "stroke-linejoin": "round",
        })
      );
      armorGroup.appendChild(
        svgEl("polyline", {
          points,
          fill: "none",
          stroke: "#0e1013",
          "stroke-width": 3.0,
          "stroke-linecap": "round",
          "stroke-linejoin": "round",
        })
      );
      armorGroup.appendChild(
        svgEl("polyline", {
          points,
          fill: "none",
          stroke: "#1f2329",
          "stroke-width": 1.2,
          "stroke-linecap": "round",
          "stroke-linejoin": "round",
        })
      );
    }

    // Dynamic live RGB reflection spilled across the left anodized metal bevel
    armorGroup.appendChild(
      svgEl("rect", {
        x: 22,
        y: 16,
        width: 40,
        height: 488,
        fill: `url(#${gradId})`,
        filter: "url(#d50-metal-spill)",
        mask: "url(#d50-spill-mask)",
        opacity: "0.34",
      })
    );

    // Crisp outer rim highlight along the chamfered heatsink perimeter
    armorGroup.appendChild(
      svgEl("path", {
        d: bodySilhouettePath,
        fill: "none",
        stroke: "rgba(255,255,255,0.2)",
        "stroke-width": 1.2,
      })
    );
    stickBodyGroup.appendChild(armorGroup);
    g.appendChild(stickBodyGroup);

    // 3. Machined Bezel Seat & Frosted Acrylic RGB Diffuser Bar (left side of module)
    g.appendChild(
      svgEl("path", {
        d: bezelPath,
        fill: "#121417",
        stroke: "rgba(255,255,255,0.08)",
        "stroke-width": 0.8,
      })
    );

    // Wide ambient RGB optical bloom
    g.appendChild(
      svgEl("path", {
        d: diffuserPath,
        fill: `url(#${gradId})`,
        filter: "url(#d50-rgb-bloom)",
        opacity: "0.74",
      })
    );

    // Primary frosted diffuser face driven by the live 8-zone gradient
    g.appendChild(
      svgEl("path", {
        d: diffuserPath,
        fill: `url(#${gradId})`,
        stroke: "rgba(255,255,255,0.26)",
        "stroke-width": 0.9,
      })
    );

    // Frosted acrylic gloss + depth overlay
    g.appendChild(
      svgEl("path", {
        d: diffuserPath,
        fill: "url(#d50-acrylic-sheen)",
      })
    );

    // Specular ridge highlights on the triangular peak and outer optical edge
    g.appendChild(
      svgEl("polyline", {
        points: "22,188 35,260 22,332",
        fill: "none",
        stroke: "rgba(255,255,255,0.46)",
        "stroke-width": 1.25,
        "stroke-linecap": "round",
        "stroke-linejoin": "round",
      })
    );
    g.appendChild(
      svgEl("line", {
        x1: 7.5,
        y1: 24,
        x2: 7.5,
        y2: 496,
        stroke: "rgba(255,255,255,0.28)",
        "stroke-width": 1.1,
        "stroke-linecap": "round",
      })
    );

    // 4. Interactive per-LED hit zones aligned cleanly with the 8 diffuser gradient stops
    const hitGroup = svgEl("g", { class: "d50-hit-zones" });
    for (let k = 0; k < 8; k++) {
      const flatIdx = s * 8 + k;
      const y = 20 + k * 60;
      const hit = svgEl("rect", {
        x: 3,
        y,
        width: 37,
        height: 58,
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
