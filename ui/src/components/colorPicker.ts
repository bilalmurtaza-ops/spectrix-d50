import { DEFAULT_SWATCHES, type Rgb } from "../types";
import { clampByte, hexToRgb, hsvToRgb, rgbCss, rgbToHex, rgbToHsv } from "../utils/color";

export interface ColorPickerOptions {
  color: Rgb;
  onPreview: (color: Rgb) => void;
  onCommit: (color: Rgb) => void;
}

export interface ColorPickerHandle {
  element: HTMLElement;
  setColor(c: Rgb): void;
  setDisabled(disabled: boolean): void;
}

export function createColorPicker(opts: ColorPickerOptions): ColorPickerHandle {
  const root = document.createElement("div");
  root.className = "color-picker-panel";

  // 1. 8 XPG Swatches
  const swatchesRow = document.createElement("div");
  swatchesRow.className = "swatch-row";
  const swatches = DEFAULT_SWATCHES.map((c) => ({ ...c }));
  let activeSwatch = 0;

  const swatchEls: HTMLElement[] = swatches.map((sw, idx) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "swatch-btn";
    btn.style.backgroundColor = rgbCss(sw);
    btn.title = `#${rgbToHex(sw)}`;
    btn.addEventListener("click", () => {
      activeSwatch = idx;
      const picked = swatches[idx]!;
      updateFromRgb(picked, true);
      opts.onCommit(picked);
    });
    swatchesRow.appendChild(btn);
    return btn;
  });

  // 2. #HEX + R / G / B inputs (exact XPG Prime layout)
  const inputsRow = document.createElement("div");
  inputsRow.className = "color-inputs-row";

  const hashLbl = document.createElement("span");
  hashLbl.className = "color-lbl";
  hashLbl.textContent = "#";

  const hexInput = document.createElement("input");
  hexInput.maxLength = 6;
  hexInput.className = "hex-input";

  const makeChannel = (label: string) => {
    const lbl = document.createElement("span");
    lbl.className = "color-lbl channel-lbl";
    lbl.textContent = label;
    const inp = document.createElement("input");
    inp.maxLength = 3;
    inp.className = "channel-input";
    return { lbl, inp };
  };

  const rField = makeChannel("R");
  const gField = makeChannel("G");
  const bField = makeChannel("B");

  inputsRow.append(
    hashLbl,
    hexInput,
    rField.lbl,
    rField.inp,
    gField.lbl,
    gField.inp,
    bField.lbl,
    bField.inp
  );

  // 3. 2D Saturation/Value Box + Vertical Hue Bar
  const pickerBody = document.createElement("div");
  pickerBody.className = "picker-body";

  const svBox = document.createElement("div");
  svBox.className = "sv-box";
  const svWhite = document.createElement("div");
  svWhite.className = "sv-overlay-white";
  const svBlack = document.createElement("div");
  svBlack.className = "sv-overlay-black";
  const svCursor = document.createElement("div");
  svCursor.className = "sv-cursor";
  svBox.append(svWhite, svBlack, svCursor);

  const hueBar = document.createElement("div");
  hueBar.className = "hue-bar";
  const hueThumb = document.createElement("div");
  hueThumb.className = "hue-thumb";
  hueBar.appendChild(hueThumb);

  pickerBody.append(svBox, hueBar);
  root.append(swatchesRow, inputsRow, pickerBody);

  let hsv = rgbToHsv(opts.color);

  const refreshSwatchHighlight = () => {
    swatchEls.forEach((el, idx) => {
      el.classList.toggle("is-active", idx === activeSwatch);
    });
  };

  const syncUi = (rgb: Rgb) => {
    hexInput.value = rgbToHex(rgb);
    rField.inp.value = String(rgb.r);
    gField.inp.value = String(rgb.g);
    bField.inp.value = String(rgb.b);

    const pureHue = hsvToRgb(hsv.h, 1, 1);
    svBox.style.backgroundColor = rgbCss(pureHue);
    svCursor.style.left = `${hsv.s * 100}%`;
    svCursor.style.top = `${(1 - hsv.v) * 100}%`;
    hueThumb.style.top = `${(hsv.h / 360) * 100}%`;

    if (swatchEls[activeSwatch]) {
      swatches[activeSwatch] = { ...rgb };
      swatchEls[activeSwatch]!.style.backgroundColor = rgbCss(rgb);
    }
    refreshSwatchHighlight();
  };

  const updateFromRgb = (rgb: Rgb, syncHsv: boolean) => {
    if (syncHsv) {
      const next = rgbToHsv(rgb);
      if (next.s > 0.001) hsv.h = next.h;
      hsv.s = next.s;
      hsv.v = next.v;
    }
    syncUi(rgb);
  };

  const handleSvDrag = (clientX: number, clientY: number, commit: boolean) => {
    const rect = svBox.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    hsv.s = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
    hsv.v = Math.max(0, Math.min(1, 1 - (clientY - rect.top) / rect.height));
    const rgb = hsvToRgb(hsv.h, hsv.s, hsv.v);
    syncUi(rgb);
    if (commit) opts.onCommit(rgb);
    else opts.onPreview(rgb);
  };

  const handleHueDrag = (clientY: number, commit: boolean) => {
    const rect = hueBar.getBoundingClientRect();
    if (rect.height <= 0) return;
    const ratio = Math.max(0, Math.min(1, (clientY - rect.top) / rect.height));
    hsv.h = ratio * 360;
    const rgb = hsvToRgb(hsv.h, hsv.s, hsv.v);
    syncUi(rgb);
    if (commit) opts.onCommit(rgb);
    else opts.onPreview(rgb);
  };

  const attachDrag = (
    target: HTMLElement,
    onMove: (e: PointerEvent, commit: boolean) => void
  ) => {
    target.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      target.setPointerCapture(e.pointerId);
      onMove(e, false);

      const move = (me: PointerEvent) => onMove(me, false);
      const up = (ue: PointerEvent) => {
        target.releasePointerCapture(ue.pointerId);
        target.removeEventListener("pointermove", move);
        target.removeEventListener("pointerup", up);
        onMove(ue, true);
      };
      target.addEventListener("pointermove", move);
      target.addEventListener("pointerup", up);
    });
  };

  attachDrag(svBox, (e, commit) => handleSvDrag(e.clientX, e.clientY, commit));
  attachDrag(hueBar, (e, commit) => handleHueDrag(e.clientY, commit));

  hexInput.addEventListener("input", () => {
    const parsed = hexToRgb(hexInput.value);
    if (parsed) {
      updateFromRgb(parsed, true);
      opts.onCommit(parsed);
    }
  });

  const onRgbInput = () => {
    const rgb: Rgb = {
      r: clampByte(Number(rField.inp.value)),
      g: clampByte(Number(gField.inp.value)),
      b: clampByte(Number(bField.inp.value)),
    };
    updateFromRgb(rgb, true);
    opts.onCommit(rgb);
  };

  for (const field of [rField.inp, gField.inp, bField.inp]) {
    field.addEventListener("change", onRgbInput);
    field.addEventListener("keydown", (e) => {
      if (e.key === "Enter") field.blur();
    });
  }

  updateFromRgb(opts.color, true);

  return {
    element: root,
    setColor(c: Rgb) {
      updateFromRgb(c, true);
    },
    setDisabled(disabled: boolean) {
      root.classList.toggle("is-disabled", disabled);
    },
  };
}
