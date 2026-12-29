import type { DramHardwareSnapshot, SpdTimingProfile } from "../types";

export interface InfoPanelHandle {
  element: HTMLElement;
  update(hw: DramHardwareSnapshot): void;
}

export function createInfoPanel(): InfoPanelHandle {
  const root = document.createElement("div");
  root.className = "info-panel";

  const leftCol = document.createElement("div");
  leftCol.className = "info-left-col";

  const summaryWrap = document.createElement("div");
  summaryWrap.className = "info-summary";

  const tableWrap = document.createElement("div");
  tableWrap.className = "dram-profile-wrap";

  const ocWrap = document.createElement("div");
  ocWrap.className = "oc-wrap";

  const hintTooltip = document.createElement("div");
  hintTooltip.className = "hint-tooltip-fixed";
  hintTooltip.style.display = "none";

  leftCol.append(summaryWrap, tableWrap);
  root.append(leftCol, ocWrap, hintTooltip);

  const render = (hw: DramHardwareSnapshot) => {
    const smbios = hw.smbios;
    const spdList = hw.spd;
    const primarySmbios = smbios[0];
    const primarySpd = spdList[0];

    const memType = primarySpd?.dram_type || primarySmbios?.memory_type || "DDR4";
    const totalMb = smbios.reduce((acc, m) => acc + m.size_mb, 0);
    const totalGb = totalMb > 0 ? Math.round(totalMb / 1024) : spdList.reduce((a, s) => a + s.capacity_gb, 0);
    const perStick =
      smbios.length > 1
        ? `(${smbios.map((m) => Math.round(m.size_mb / 1024)).join("+")})`
        : "";
    const curMts = primarySmbios?.configured_speed_mts || 0;
    const maxProfile = primarySpd?.profiles[primarySpd.profiles.length - 1];
    const ratedMts = maxProfile?.frequency_mts || primarySmbios?.speed_mts || curMts;

    summaryWrap.replaceChildren(
      makeInfoBlock("Type", `${memType} - ${ratedMts}`),
      makeInfoBlock("Total Size", `${totalGb} GB`, perStick),
      makeInfoBlock(
        "Current Clock / Voltage",
        curMts > 0
          ? `${curMts} MT/s @ ${(
              (primarySmbios?.configured_voltage_mv || 1200) / 1000
            ).toFixed(2)} V`
          : "Unknown"
      ),
      makeInfoBlock(
        "Part Number",
        primarySpd?.part_number || primarySmbios?.part_number || "AX4U36008G18I-BT50"
      )
    );

    // Profile table (Current + JEDEC + XMP 2.0)
    const profiles: Array<SpdTimingProfile & { isCurrent?: boolean }> = [];
    if (curMts > 0) {
      profiles.push({
        name: "Current",
        frequency_mts: curMts,
        cl: 0,
        trcd: 0,
        trp: 0,
        tras: 0,
        trc: 0,
        voltage_v: (primarySmbios?.configured_voltage_mv || 1200) / 1000,
        isCurrent: true,
      });
    }
    if (primarySpd && primarySpd.profiles.length > 0) {
      profiles.push(...primarySpd.profiles);
    } else {
      profiles.push(
        {
          name: "JEDEC DDR4-2666",
          frequency_mts: 2666,
          cl: 19,
          trcd: 19,
          trp: 19,
          tras: 43,
          trc: 62,
          voltage_v: 1.2,
        },
        {
          name: "XMP 2.0 Profile 1",
          frequency_mts: 3600,
          cl: 18,
          trcd: 20,
          trp: 20,
          tras: 42,
          trc: 62,
          voltage_v: 1.35,
        }
      );
    }

    const table = document.createElement("table");
    table.className = "dram-profile-table";
    const tbody = document.createElement("tbody");

    const addRow = (title: string, cells: Array<{ text: string; highlight?: boolean }>) => {
      const tr = document.createElement("tr");
      const th = document.createElement("td");
      th.className = "sticky-col";
      th.textContent = title;
      tr.appendChild(th);
      for (const cell of cells) {
        const td = document.createElement("td");
        td.textContent = cell.text;
        if (cell.highlight) td.className = "profile-match";
        tr.appendChild(td);
      }
      tbody.appendChild(tr);
    };

    const isMatched = (p: SpdTimingProfile & { isCurrent?: boolean }) =>
      !p.isCurrent && curMts > 0 && Math.abs(curMts - p.frequency_mts) <= 160;

    addRow(
      "Profile",
      profiles.map((p) => ({ text: p.name, highlight: isMatched(p) }))
    );
    addRow(
      "Frequency",
      profiles.map((p) => ({ text: `${p.frequency_mts} MT/s` }))
    );
    addRow(
      "Timing",
      profiles.map((p) => ({
        text: p.cl > 0 ? `${p.cl}-${p.trcd}-${p.trp}-${p.tras}` : "Active",
      }))
    );
    addRow(
      "tRC",
      profiles.map((p) => ({ text: p.trc > 0 ? String(p.trc) : "—" }))
    );
    addRow(
      "Voltage",
      profiles.map((p) => ({ text: `${p.voltage_v.toFixed(2)} V` }))
    );

    table.appendChild(tbody);
    tableWrap.replaceChildren(table);

    // OC Status Card (matches XPG Prime's Overclocking Enabled / Disabled card)
    const jedecFreq = profiles.find((p) => !p.isCurrent)?.frequency_mts ?? 2666;
    let ocState: "on" | "off-warn" | "off-normal" = "off-normal";
    if (curMts > jedecFreq + 20) ocState = "on";
    else if (curMts > 0 && curMts < jedecFreq - 20) ocState = "off-warn";

    const card = document.createElement("div");
    card.className = `oc-status ${ocState === "off-warn" ? "oc-border-red" : "oc-border-green"}`;

    const hdr = document.createElement("div");
    hdr.className = "oc-header";
    const lbl = document.createElement("span");
    lbl.className =
      ocState === "on"
        ? "oc-label oc-label-green"
        : ocState === "off-warn"
        ? "oc-label oc-label-red"
        : "oc-label oc-label-gray";
    lbl.textContent = ocState === "on" ? "Overclocking Enabled" : "Overclocking Disabled";
    hdr.appendChild(lbl);

    const msg = document.createElement("div");
    msg.className = "oc-message";
    const msgText =
      ocState === "on"
        ? "Currently running overclocked"
        : ocState === "off-warn"
        ? "Memory frequency is currently below default."
        : "XMP/EXPO may not be enabled. You can enable it in the BIOS for the full experience.";
    const tipText =
      ocState === "on"
        ? "If the system is unstable, it is recommended to test at the default frequency first."
        : ocState === "off-warn"
        ? "This may occur when other hardware devices are incompatible or restricted."
        : "Please confirm your motherboard manufacturer settings to enable XMP/EXPO.";

    const infoIcon = document.createElement("span");
    infoIcon.className = "hint-icon";
    infoIcon.textContent = "?";
    infoIcon.addEventListener("mouseenter", (e) => {
      hintTooltip.textContent = tipText;
      hintTooltip.style.left = `${e.clientX + 12}px`;
      hintTooltip.style.top = `${e.clientY + 12}px`;
      hintTooltip.style.display = "block";
    });
    infoIcon.addEventListener("mousemove", (e) => {
      hintTooltip.style.left = `${e.clientX + 12}px`;
      hintTooltip.style.top = `${e.clientY + 12}px`;
    });
    infoIcon.addEventListener("mouseleave", () => {
      hintTooltip.style.display = "none";
    });

    msg.append(document.createTextNode(msgText + " "), infoIcon);
    card.append(hdr, msg);
    ocWrap.replaceChildren(card);
  };

  return {
    element: root,
    update: render,
  };
}

function makeInfoBlock(title: string, value: string, sub?: string): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "info-block";
  const t = document.createElement("div");
  t.className = "info-title";
  t.textContent = title;
  const v = document.createElement("div");
  v.className = "info-value";
  v.textContent = value;
  wrap.append(t, v);
  if (sub) {
    const s = document.createElement("div");
    s.className = "info-sub";
    s.textContent = sub;
    wrap.appendChild(s);
  }
  return wrap;
}
