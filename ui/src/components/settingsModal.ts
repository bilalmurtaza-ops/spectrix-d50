import type { AppSettings, BackendKind, DramHardwareSnapshot } from "../types";
import { ICON_CLOSE } from "../utils/icons";

export interface SettingsModalHandle {
  open(settings: AppSettings, hw: DramHardwareSnapshot): void;
}

export function createSettingsModal(
  onSave: (next: AppSettings) => void
): SettingsModalHandle {
  const backdrop = document.createElement("div");
  backdrop.className = "modal-backdrop";
  backdrop.style.display = "none";

  const dialog = document.createElement("div");
  dialog.className = "modal-dialog";

  const header = document.createElement("div");
  header.className = "modal-header";
  const title = document.createElement("h2");
  title.textContent = "SPECTRIX D50 Settings";
  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "modal-close";
  closeBtn.setAttribute("aria-label", "Close");
  closeBtn.innerHTML = ICON_CLOSE;
  const close = () => {
    document.removeEventListener("keydown", onKey);
    backdrop.style.display = "none";
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") close();
  };
  closeBtn.addEventListener("click", close);
  header.append(title, closeBtn);

  const body = document.createElement("div");
  body.className = "modal-body";

  const statusCard = document.createElement("div");
  statusCard.className = "modal-status-card";

  const backendRow = document.createElement("div");
  backendRow.className = "modal-field";
  const backendLbl = document.createElement("label");
  backendLbl.textContent = "Hardware Backend Preference (restart takes effect)";
  const backendSelect = document.createElement("select");
  backendSelect.className = "xpg-select";
  for (const [val, lbl] of [
    ["auto", "Auto (PawnIO SMBus if Elevated, else ENE COM HAL)"],
    ["pawnio", "PawnIO Direct SMBus (Requires Admin)"],
    ["ene-com", "ENE COM HAL (No Admin Required)"],
    ["mock", "Mock Simulator (2×8 D50 Virtual)"],
  ] as const) {
    const o = document.createElement("option");
    o.value = val;
    o.textContent = lbl;
    backendSelect.appendChild(o);
  }
  backendRow.append(backendLbl, backendSelect);

  const makeToggle = (label: string) => {
    const row = document.createElement("label");
    row.className = "xpg-checkbox-row";
    const input = document.createElement("input");
    input.type = "checkbox";
    const box = document.createElement("span");
    box.className = "checkmark";
    const text = document.createElement("span");
    text.className = "checkbox-text";
    text.textContent = label;
    row.append(input, box, text);
    return { row, input };
  };

  const autostart = makeToggle("Start automatically with Windows");
  const minimized = makeToggle("Start minimized in system tray (0 MB WebView2 until opened)");

  const footer = document.createElement("div");
  footer.className = "modal-footer";
  const applyBtn = document.createElement("button");
  applyBtn.type = "button";
  applyBtn.className = "xpg-btn-primary";
  applyBtn.textContent = "Save Settings";
  footer.appendChild(applyBtn);

  body.append(statusCard, backendRow, autostart.row, minimized.row);
  dialog.append(header, body, footer);
  backdrop.appendChild(dialog);
  document.body.appendChild(backdrop);

  backdrop.addEventListener("click", (e) => {
    if (e.target === backdrop) close();
  });

  applyBtn.addEventListener("click", () => {
    onSave({
      backend: backendSelect.value as BackendKind,
      start_with_windows: autostart.input.checked,
      start_minimized: minimized.input.checked,
    });
    close();
  });

  return {
    open(settings, hw) {
      backendSelect.value = settings.backend;
      autostart.input.checked = settings.start_with_windows;
      minimized.input.checked = settings.start_minimized;

      const addrStr = hw.sticks
        .map((s) =>
          s.smbus_addr7 > 0 ? `#${s.index + 1} (0x${s.smbus_addr7.toString(16).toUpperCase()})` : `#${s.index + 1}`
        )
        .join(", ");

      statusCard.replaceChildren();
      const rows: ReadonlyArray<readonly [string, string]> = [
        ["Active Backend", `${hw.backend_name} (${hw.is_elevated ? "Administrator" : "Standard User"})`],
        ["Detected Sticks", `${hw.sticks.length} sticks — ${addrStr || "None"}`],
        ["Hardware Flash Save", hw.capabilities.supports_flash_save ? "Available" : "Requires PawnIO (Admin)"],
        ["SPD EEPROM Read", hw.capabilities.supports_spd_read ? "Available" : "Via SMBIOS Fallback"],
      ];
      for (const [k, v] of rows) {
        const line = document.createElement("div");
        line.className = "status-line";
        const lk = document.createElement("span");
        lk.className = "status-k";
        lk.textContent = k;
        const lv = document.createElement("span");
        lv.className = "status-v";
        lv.textContent = v;
        line.append(lk, lv);
        statusCard.appendChild(line);
      }

      document.addEventListener("keydown", onKey);
      backdrop.style.display = "flex";
    },
  };
}
