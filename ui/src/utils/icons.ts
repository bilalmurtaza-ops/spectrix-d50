/**
 * Crisp, uniform inline SVG icons (zero external dependencies, sharp at any Windows DPI).
 */

export const ICON_GEAR = `<svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <circle cx="12" cy="12" r="3.2" />
  <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z" />
</svg>`;

export const ICON_MINIMIZE = `<svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="square" aria-hidden="true">
  <line x1="1" y1="6" x2="11" y2="6" />
</svg>`;

export const ICON_CLOSE = `<svg viewBox="0 0 12 12" width="11" height="11" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" aria-hidden="true">
  <line x1="1.5" y1="1.5" x2="10.5" y2="10.5" />
  <line x1="10.5" y1="1.5" x2="1.5" y2="10.5" />
</svg>`;

export const ICON_MORE = `<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
  <circle cx="5.5" cy="12" r="1.8" />
  <circle cx="12" cy="12" r="1.8" />
  <circle cx="18.5" cy="12" r="1.8" />
</svg>`;

export const ICON_CHEVRON_RIGHT = `<svg viewBox="0 0 12 12" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <polyline points="4,2 8,6 4,10" />
</svg>`;

export const ICON_BIDIR = `<svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <line x1="5" y1="13" x2="5" y2="3" />
  <polyline points="2.5,5.5 5,3 7.5,5.5" />
  <line x1="11" y1="3" x2="11" y2="13" />
  <polyline points="8.5,10.5 11,13 13.5,10.5" />
</svg>`;

/** Renders a crisp centered vector arrow rotated clockwise from Up (0° = ↑, 90° = →, 180° = ↓, 270° = ←). */
export function arrowSvg(rotateDeg: number, size = 14): string {
  return `<svg viewBox="0 0 16 16" width="${size}" height="${size}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" style="transform:rotate(${rotateDeg}deg)">
    <line x1="8" y1="13" x2="8" y2="3" />
    <polyline points="4,7 8,3 12,7" />
  </svg>`;
}
