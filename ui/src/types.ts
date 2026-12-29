export interface Rgb {
  r: number;
  g: number;
  b: number;
}

export type HardwareMode =
  | "off"
  | "static"
  | "breathing"
  | "color_cycle"
  | "rainbow_wave"
  | "comet"
  | "moving_flash"
  | "strobing"
  | "wave"
  | "glowing_yo_yo"
  | "starry_night"
  | "hardware_default";

export type WaveDirection =
  | "downward"
  | "upward"
  | "right_to_left"
  | "left_to_right"
  | "lower_left"
  | "lower_right"
  | "upper_left"
  | "upper_right";

export type LinearDirection = "default" | "opposite" | "back_and_forth";

export type CanvasMode =
  | "per_led_static"
  | "color_cycle"
  | "breathing"
  | "color_wave"
  | "ripple"
  | "fire"
  | "rain"
  | "reactive"
  | "audio_reactive";

export interface HardwareConfig {
  mode: HardwareMode;
  color: Rgb;
  brightness: number;
  speed: number;
  spectrum: boolean;
  wave_direction: WaveDirection;
  linear_direction: LinearDirection;
}

export interface CanvasConfig {
  mode: CanvasMode;
  per_led: Rgb[];
  active_mask: boolean[];
  palette: Rgb[];
  spectrum: boolean;
  brightness: number;
  speed: number;
  angle: number;
  bandwidth: number;
  audio_sensitivity: number;
}

export type LightingMode =
  | ({ kind: "hardware" } & HardwareConfig)
  | ({ kind: "canvas" } & CanvasConfig);

export interface Profile {
  id: number;
  name: string;
  lighting: LightingMode;
}

export type BackendKind = "auto" | "pawnio" | "ene-com" | "mock";

export interface AppSettings {
  backend: BackendKind;
  start_with_windows: boolean;
  start_minimized: boolean;
}

export interface HalCapabilities {
  supports_flash_save: boolean;
  supports_spd_read: boolean;
  requires_elevation: boolean;
}

export interface StickInfo {
  index: number;
  name: string;
  smbus_addr7: number;
  led_count: number;
  chip_id: string;
}

export interface SmbiosMemoryDevice {
  device_locator: string;
  bank_locator: string;
  manufacturer: string;
  part_number: string;
  serial_number: string;
  size_mb: number;
  speed_mts: number;
  configured_speed_mts: number;
  configured_voltage_mv: number;
  memory_type: string;
  xpg_model_hint: string | null;
}

export interface SpdTimingProfile {
  name: string;
  frequency_mts: number;
  cl: number;
  trcd: number;
  trp: number;
  tras: number;
  trc: number;
  voltage_v: number;
}

export interface SpdModuleInfo {
  manufacturer: string;
  part_number: string;
  serial_hex: string;
  capacity_gb: number;
  dram_type: string;
  xpg_model_hint: string | null;
  profiles: SpdTimingProfile[];
}

export interface DramHardwareSnapshot {
  backend_name: string;
  capabilities: HalCapabilities;
  sticks: StickInfo[];
  smbios: SmbiosMemoryDevice[];
  spd: SpdModuleInfo[];
  is_elevated: boolean;
  xpg_prime_running: boolean;
}

export interface AppBootstrapState {
  active_id: number;
  profiles: Profile[];
  settings: AppSettings;
  hardware: DramHardwareSnapshot;
  preview_frame: Rgb[][];
  audio_bands: number[];
}

export const DEFAULT_SWATCHES: Rgb[] = [
  { r: 255, g: 0, b: 0 },
  { r: 189, g: 63, b: 0 },
  { r: 126, g: 126, b: 0 },
  { r: 63, g: 189, b: 0 },
  { r: 0, g: 255, b: 0 },
  { r: 0, g: 189, b: 0 },
  { r: 0, g: 127, b: 127 },
  { r: 0, g: 63, b: 189 },
];

export const SPECTRUM_STOPS: Rgb[] = [
  { r: 255, g: 0, b: 128 },
  { r: 255, g: 0, b: 255 },
  { r: 128, g: 0, b: 255 },
  { r: 0, g: 0, b: 255 },
  { r: 0, g: 128, b: 255 },
  { r: 0, g: 255, b: 255 },
  { r: 0, g: 255, b: 128 },
  { r: 0, g: 255, b: 0 },
  { r: 128, g: 255, b: 0 },
  { r: 255, g: 255, b: 0 },
  { r: 255, g: 128, b: 0 },
  { r: 255, g: 0, b: 0 },
];
