//! Native JSON-RPC IPC bridge between the `WebView2` UI and the Rust lighting engine.

use crate::autostart;
use d50_engine::{AppSettings, LightingEngine, Profile, ProfileStore};
use d50_hal::{
    create_backend, is_process_elevated, is_xpg_prime_running, read_smbios_memory_devices,
    BackendKind, HalCapabilities, MockBackend, SmbiosMemoryDevice, StickInfo,
};
use d50_protocol::spd::SpdModuleInfo;
use d50_protocol::{LightingMode, Rgb, LEDS_PER_STICK};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Hardware capability and module telemetry snapshot exposed to the Information tab and Settings modal.
#[derive(Debug, Clone, Serialize)]
pub struct DramHardwareSnapshot {
    pub backend_name: String,
    pub capabilities: HalCapabilities,
    pub sticks: Vec<StickInfo>,
    pub smbios: Vec<SmbiosMemoryDevice>,
    pub spd: Vec<SpdModuleInfo>,
    pub is_elevated: bool,
    pub xpg_prime_running: bool,
}

/// Complete bootstrap payload consumed by `ui/src/main.ts`.
#[derive(Debug, Clone, Serialize)]
pub struct AppBootstrapState {
    pub active_id: u32,
    pub profiles: Vec<Profile>,
    pub settings: AppSettings,
    pub hardware: DramHardwareSnapshot,
    pub preview_frame: [[Rgb; LEDS_PER_STICK]; 2],
    pub audio_bands: [f32; LEDS_PER_STICK],
}

/// Window-level action requested by the custom frameless titlebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowAction {
    Minimize,
    CloseToTray,
    StartDrag,
}

/// Mutable application state owned exclusively by the main event loop thread.
pub struct AppRuntime {
    pub config_dir: PathBuf,
    pub store: ProfileStore,
    pub settings: AppSettings,
    pub engine: LightingEngine,
    pub hardware: DramHardwareSnapshot,
    pub preview_active: Arc<AtomicBool>,
}

impl AppRuntime {
    /// Loads persisted settings/profiles, opens the active HAL, and starts the scheduler thread.
    pub fn initialize(backend_override: Option<BackendKind>) -> Result<Self, String> {
        let config_dir = ProfileStore::config_dir();
        let mut settings = ProfileStore::load_settings(&config_dir);
        settings.start_with_windows = autostart::is_start_with_windows_enabled();
        if let Some(kind) = backend_override {
            settings.backend = kind;
        }
        let store = ProfileStore::load_from_dir(&config_dir);
        let initial_lighting = store.active().lighting.clone();

        let (engine, spd) = start_engine_with_fallback(settings.backend, initial_lighting)?;
        let preview_active = Arc::new(AtomicBool::new(matches!(
            store.active().lighting,
            LightingMode::Canvas(_)
        )));
        let hardware = build_snapshot(&engine, spd);

        Ok(Self {
            config_dir,
            store,
            settings,
            engine,
            hardware,
            preview_active,
        })
    }

    /// Refreshes lightweight volatile hardware flags (`xpg_prime_running`, etc.) and builds state.
    pub fn state_snapshot(&mut self) -> AppBootstrapState {
        self.hardware.xpg_prime_running = is_xpg_prime_running();
        AppBootstrapState {
            active_id: self.store.active_id,
            profiles: self.store.profiles.clone(),
            settings: self.settings.clone(),
            hardware: self.hardware.clone(),
            preview_frame: self.engine.preview_frame(),
            audio_bands: self.engine.audio_bands(),
        }
    }

    /// Applies lighting mode, updates active profile, persists to disk, and updates preview flag.
    pub fn apply_lighting(&mut self, lighting: LightingMode) -> Result<(), String> {
        self.preview_active.store(
            matches!(lighting, LightingMode::Canvas(_)),
            Ordering::SeqCst,
        );
        self.engine
            .apply(lighting.clone())
            .map_err(|e| format!("failed to apply lighting: {e}"))?;
        self.store.update_active_lighting(lighting);
        self.store
            .save_to_dir(&self.config_dir)
            .map_err(|e| format!("failed to save profile store: {e}"))
    }

    /// Switches to `Off` mode immediately (used by tray quick action).
    pub fn turn_off(&mut self) -> Result<(), String> {
        let off = LightingMode::Hardware(d50_protocol::HardwareConfig {
            mode: d50_protocol::HardwareMode::Off,
            ..Default::default()
        });
        self.apply_lighting(off)
    }

    /// Builds a JSON push notification containing the latest Canvas frame & audio bands.
    pub fn preview_push_script(&self) -> Option<String> {
        if !matches!(self.store.active().lighting, LightingMode::Canvas(_)) {
            return None;
        }
        let payload = json!({
            "event": "preview",
            "frame": self.engine.preview_frame(),
            "audio_bands": self.engine.audio_bands(),
        });
        serde_json::to_string(&payload)
            .ok()
            .map(|s| format!("window.__D50_PUSH__ && window.__D50_PUSH__({s});"))
    }
}

#[derive(Debug, Deserialize)]
struct RpcRequest {
    id: u64,
    method: String,
    #[serde(default)]
    params: Value,
}

/// Processes a single JSON message from `window.ipc.postMessage`, returning JS reply + optional window action.
pub fn handle_ipc_message(
    runtime: &mut AppRuntime,
    raw: &str,
) -> (Option<String>, Option<WindowAction>) {
    let req: RpcRequest = match serde_json::from_str(raw) {
        Ok(r) => r,
        Err(err) => {
            tracing::warn!("invalid IPC JSON payload: {err}");
            return (None, None);
        }
    };

    if req.method == "window_action" {
        let action_str = req
            .params
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("");
        let win_action = match action_str {
            "minimize" => Some(WindowAction::Minimize),
            "close" => Some(WindowAction::CloseToTray),
            "drag" => Some(WindowAction::StartDrag),
            _ => None,
        };
        return (Some(format_reply(req.id, true, &Value::Null)), win_action);
    }

    let result = dispatch_rpc(runtime, &req.method, &req.params);
    let script = match result {
        Ok(data) => format_reply(req.id, true, &data),
        Err(err) => format_reply(req.id, false, &Value::String(err)),
    };
    (Some(script), None)
}

fn dispatch_rpc(runtime: &mut AppRuntime, method: &str, params: &Value) -> Result<Value, String> {
    match method {
        "get_state" => Ok(to_json_value(&runtime.state_snapshot())?),
        "set_lighting" => {
            let lighting_val = params
                .get("lighting")
                .ok_or_else(|| "missing `lighting` parameter".to_string())?;
            let lighting: LightingMode = serde_json::from_value(lighting_val.clone())
                .map_err(|e| format!("invalid lighting payload: {e}"))?;
            runtime.apply_lighting(lighting)?;
            Ok(to_json_value(&runtime.state_snapshot())?)
        }
        "save_flash" => {
            runtime
                .engine
                .save_flash()
                .map_err(|e| format!("flash save unavailable: {e}"))?;
            Ok(json!({ "message": "Saved current lighting state to D50 onboard flash." }))
        }
        "profile_select" => {
            let id = param_u32(params, "id")?;
            runtime.store.select(id).map_err(|e| e.to_string())?;
            let active_lighting = runtime.store.active().lighting.clone();
            runtime.apply_lighting(active_lighting)?;
            Ok(to_json_value(&runtime.state_snapshot())?)
        }
        "profile_create" => {
            let name = params.get("name").and_then(Value::as_str);
            runtime.store.create(name);
            let active_lighting = runtime.store.active().lighting.clone();
            runtime.apply_lighting(active_lighting)?;
            Ok(to_json_value(&runtime.state_snapshot())?)
        }
        "profile_rename" => {
            let id = param_u32(params, "id")?;
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing `name` parameter".to_string())?;
            runtime.store.rename(id, name).map_err(|e| e.to_string())?;
            runtime
                .store
                .save_to_dir(&runtime.config_dir)
                .map_err(|e| e.to_string())?;
            Ok(to_json_value(&runtime.state_snapshot())?)
        }
        "profile_remove" => {
            let id = param_u32(params, "id")?;
            runtime.store.remove(id).map_err(|e| e.to_string())?;
            let active_lighting = runtime.store.active().lighting.clone();
            runtime.apply_lighting(active_lighting)?;
            Ok(to_json_value(&runtime.state_snapshot())?)
        }
        "profile_import" => {
            let path = rfd::FileDialog::new()
                .add_filter("XPG Profile JSON", &["json"])
                .set_title("Import SPECTRIX D50 Profile")
                .pick_file()
                .ok_or_else(|| "Import cancelled".to_string())?;
            let raw = std::fs::read_to_string(&path)
                .map_err(|e| format!("failed to read `{}`: {e}", path.display()))?;
            runtime
                .store
                .import_json(&raw)
                .map_err(|e| format!("invalid profile JSON: {e}"))?;
            let active_lighting = runtime.store.active().lighting.clone();
            runtime.apply_lighting(active_lighting)?;
            Ok(to_json_value(&runtime.state_snapshot())?)
        }
        "profile_export" => {
            let id = param_u32(params, "id")?;
            let json_str = runtime.store.export_json(id).map_err(|e| e.to_string())?;
            let profile_name = runtime
                .store
                .profiles
                .iter()
                .find(|p| p.id == id)
                .map_or_else(|| "d50-profile".to_string(), |p| sanitize_filename(&p.name));
            let Some(path) = rfd::FileDialog::new()
                .add_filter("Profile JSON", &["json"])
                .set_file_name(format!("{profile_name}.json"))
                .set_title("Export SPECTRIX D50 Profile")
                .save_file()
            else {
                return Ok(json!({ "path": "" }));
            };
            std::fs::write(&path, json_str)
                .map_err(|e| format!("failed to write `{}`: {e}", path.display()))?;
            Ok(json!({ "path": path.display().to_string() }))
        }
        "update_settings" => {
            let raw_settings = params
                .get("settings")
                .ok_or_else(|| "missing `settings` parameter".to_string())?;
            let new_settings: AppSettings = serde_json::from_value(raw_settings.clone())
                .map_err(|e| format!("invalid settings payload: {e}"))?;

            if new_settings.start_with_windows != runtime.settings.start_with_windows {
                autostart::set_start_with_windows(new_settings.start_with_windows)?;
            }

            let backend_changed = new_settings.backend != runtime.settings.backend;
            runtime.settings = new_settings;
            ProfileStore::save_settings(&runtime.config_dir, &runtime.settings)
                .map_err(|e| format!("failed to save settings: {e}"))?;

            if backend_changed {
                let active_lighting = runtime.store.active().lighting.clone();
                let (new_engine, spd) =
                    start_engine_with_fallback(runtime.settings.backend, active_lighting)?;
                runtime.engine = new_engine;
                runtime.hardware = build_snapshot(&runtime.engine, spd);
            }
            Ok(to_json_value(&runtime.state_snapshot())?)
        }
        other => Err(format!("unknown IPC method `{other}`")),
    }
}

fn start_engine_with_fallback(
    backend: BackendKind,
    initial_lighting: LightingMode,
) -> Result<(LightingEngine, Vec<SpdModuleInfo>), String> {
    let hal = match create_backend(backend) {
        Ok(b) => b,
        Err(err) => {
            tracing::warn!(
                "primary backend `{}` unavailable ({err}); falling back to Mock simulator",
                backend.as_str()
            );
            Box::new(MockBackend::new_d50_dual_stick())
        }
    };

    let engine = LightingEngine::start(hal, initial_lighting)
        .map_err(|e| format!("failed to launch lighting engine: {e}"))?;
    let spd = engine.read_spd_modules().unwrap_or_default();
    Ok((engine, spd))
}

fn build_snapshot(engine: &LightingEngine, spd: Vec<SpdModuleInfo>) -> DramHardwareSnapshot {
    DramHardwareSnapshot {
        backend_name: engine.backend_name().to_string(),
        capabilities: engine.capabilities(),
        sticks: engine.sticks().to_vec(),
        smbios: read_smbios_memory_devices(),
        spd,
        is_elevated: is_process_elevated(),
        xpg_prime_running: is_xpg_prime_running(),
    }
}

fn param_u32(params: &Value, key: &str) -> Result<u32, String> {
    params
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| format!("missing or invalid `{key}` parameter"))
}

fn to_json_value<T: Serialize>(value: &T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| format!("serialization failed: {e}"))
}

fn format_reply(id: u64, ok: bool, payload: &Value) -> String {
    let json = serde_json::to_string(payload).unwrap_or_else(|_| "null".to_string());
    format!("window.__D50_REPLY__ && window.__D50_REPLY__({id},{ok},{json});")
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "d50-profile".to_string()
    } else {
        cleaned
    }
}
