export interface SliderOptions {
  label: string;
  min: number;
  max: number;
  step?: number;
  unit?: string;
  value: number;
  snappedSteps?: number[];
  stepLabels?: Record<number, string>;
  disabled?: boolean;
  onInput: (val: number) => void;
  onCommit: (val: number) => void;
}

export interface SliderHandle {
  element: HTMLElement;
  setValue(v: number): void;
  setDisabled(disabled: boolean): void;
}

export function createXpgSlider(opts: SliderOptions): SliderHandle {
  const wrap = document.createElement("div");
  wrap.className = "xpg-slider-group";
  if (opts.disabled) wrap.classList.add("is-disabled");

  const header = document.createElement("div");
  header.className = "mini-title slider-title-row";
  const titleText = document.createElement("span");
  titleText.textContent = opts.label;
  const badge = document.createElement("span");
  badge.className = "slider-tier-badge";
  header.append(titleText, badge);

  const pillTrack = document.createElement("div");
  pillTrack.className = "slider-wrap";

  const pill = document.createElement("div");
  pill.className = "slider-pill";

  const numInput = document.createElement("input");
  numInput.type = "number";
  numInput.min = String(opts.min);
  numInput.max = String(opts.max);
  numInput.className = "slider-pill-input";

  const unitSpan = document.createElement("span");
  unitSpan.textContent = opts.unit ?? "%";

  pill.append(numInput, unitSpan);

  const trackBox = document.createElement("div");
  trackBox.className = "slide-container";

  const range = document.createElement("input");
  range.type = "range";
  range.className = "xpg-range";
  range.min = String(opts.min);
  range.max = String(opts.max);
  range.step = String(opts.step ?? 1);
  trackBox.appendChild(range);

  const bounds = document.createElement("div");
  bounds.className = "slider-bounds";
  const minLbl = document.createElement("span");
  minLbl.textContent = `${opts.min}${opts.unit ?? "%"}`;
  const maxLbl = document.createElement("span");
  maxLbl.textContent = `${opts.max}${opts.unit ?? "%"}`;
  bounds.append(minLbl, maxLbl);

  pillTrack.append(pill, trackBox, bounds);
  wrap.append(header, pillTrack);

  let current = opts.value;

  const snapValue = (raw: number): number => {
    const clamped = Math.max(opts.min, Math.min(opts.max, Math.round(raw)));
    if (!opts.snappedSteps || opts.snappedSteps.length === 0) {
      return clamped;
    }
    let best = opts.snappedSteps[0]!;
    let bestDist = Math.abs(clamped - best);
    for (const candidate of opts.snappedSteps) {
      const dist = Math.abs(clamped - candidate);
      if (dist < bestDist) {
        best = candidate;
        bestDist = dist;
      }
    }
    return best;
  };

  const syncVisual = (val: number) => {
    current = snapValue(val);
    range.value = String(current);
    numInput.value = String(current);
    const span = Math.max(1, opts.max - opts.min);
    const ratio = (current - opts.min) / span;
    const pct = ratio * 100;
    // Align floating pill arrow dead-center over the 12px circular slider thumb.
    pill.style.left = `calc(${pct}% + ${6 - ratio * 12}px)`;
    range.style.background = `linear-gradient(to right, var(--xpg-crimson) 0%, var(--xpg-crimson) ${pct}%, #4c4c52 ${pct}%, #4c4c52 100%)`;
    const tier = opts.stepLabels?.[current];
    badge.textContent = tier ?? "";
    badge.style.display = tier ? "inline-flex" : "none";
  };

  range.addEventListener("input", () => {
    syncVisual(Number(range.value));
    opts.onInput(current);
  });

  range.addEventListener("change", () => {
    syncVisual(Number(range.value));
    opts.onCommit(current);
  });

  const commitText = () => {
    const parsed = Number(numInput.value);
    if (Number.isFinite(parsed)) {
      syncVisual(parsed);
      opts.onInput(current);
      opts.onCommit(current);
    } else {
      syncVisual(current);
    }
  };

  numInput.addEventListener("blur", commitText);
  numInput.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      numInput.blur();
    }
  });

  syncVisual(opts.value);

  return {
    element: wrap,
    setValue: syncVisual,
    setDisabled(disabled: boolean) {
      wrap.classList.toggle("is-disabled", disabled);
    },
  };
}
