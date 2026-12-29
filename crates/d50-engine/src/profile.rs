//! Atomic profile persistence, CRUD, and XPG Prime profile import/export compatibility.

use d50_hal::BackendKind;
use d50_protocol::{
    CanvasConfig, HardwareConfig, HardwareMode, LightingMode, LinearDirection, Rgb, WaveDirection,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Errors raised during profile or settings storage operations.
#[derive(Debug, Error)]
pub enum ProfileError {
    #[error("profile I/O failure: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid profile JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("profile id {0} not found")]
    NotFound(u32),
    #[error("cannot remove the last remaining profile")]
    CannotRemoveLast,
    #[error("profile name must be 1..=32 visible characters")]
    InvalidName,
}

/// Named lighting profile persisted to disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: u32,
    pub name: String,
    pub lighting: LightingMode,
}

/// Persistent application preferences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub backend: BackendKind,
    pub start_with_windows: bool,
    pub start_minimized: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            backend: BackendKind::Auto,
            start_with_windows: false,
            start_minimized: false,
        }
    }
}

/// Complete disk-backed collection of user profiles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileStore {
    pub active_id: u32,
    pub profiles: Vec<Profile>,
}

impl Default for ProfileStore {
    fn default() -> Self {
        Self {
            active_id: 1,
            profiles: vec![
                Profile {
                    id: 1,
                    name: "XPG Profile 1".to_string(),
                    lighting: LightingMode::Hardware(HardwareConfig {
                        mode: HardwareMode::RainbowWave,
                        color: Rgb::new(255, 0, 0),
                        brightness: 50,
                        speed: 50,
                        spectrum: true,
                        wave_direction: WaveDirection::Downward,
                        linear_direction: LinearDirection::Default,
                    }),
                },
                Profile {
                    id: 2,
                    name: "User 1".to_string(),
                    lighting: LightingMode::Hardware(HardwareConfig {
                        mode: HardwareMode::Static,
                        color: Rgb::DEFAULT_ORCHID,
                        brightness: 100,
                        speed: 50,
                        spectrum: false,
                        wave_direction: WaveDirection::Downward,
                        linear_direction: LinearDirection::Default,
                    }),
                },
            ],
        }
    }
}

impl ProfileStore {
    /// Returns `%APPDATA%\SpectrixD50` (or temporary directory fallback).
    pub fn config_dir() -> PathBuf {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("SpectrixD50");
        }
        std::env::temp_dir().join("SpectrixD50")
    }

    /// Loads `profiles.json` from `dir`, falling back cleanly to defaults if absent or corrupt.
    pub fn load_from_dir(dir: &Path) -> Self {
        let path = dir.join("profiles.json");
        match fs::read_to_string(&path) {
            Ok(raw) => match serde_json::from_str::<Self>(&raw) {
                Ok(mut store) if !store.profiles.is_empty() => {
                    if !store.profiles.iter().any(|p| p.id == store.active_id) {
                        store.active_id = store.profiles[0].id;
                    }
                    store
                }
                _ => Self::default(),
            },
            Err(_) => Self::default(),
        }
    }

    /// Atomically writes `profiles.json` inside `dir` via temp-file + rename.
    pub fn save_to_dir(&self, dir: &Path) -> Result<(), ProfileError> {
        fs::create_dir_all(dir)?;
        let target = dir.join("profiles.json");
        let tmp = dir.join("profiles.json.tmp");
        let json = serde_json::to_string_pretty(self)?;
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &target)?;
        Ok(())
    }

    /// Loads `settings.json` from `dir`.
    pub fn load_settings(dir: &Path) -> AppSettings {
        let path = dir.join("settings.json");
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// Atomically writes `settings.json` inside `dir`.
    pub fn save_settings(dir: &Path, settings: &AppSettings) -> Result<(), ProfileError> {
        fs::create_dir_all(dir)?;
        let target = dir.join("settings.json");
        let tmp = dir.join("settings.json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(settings)?)?;
        fs::rename(&tmp, &target)?;
        Ok(())
    }

    /// Returns a reference to the active profile.
    pub fn active(&self) -> &Profile {
        self.profiles
            .iter()
            .find(|p| p.id == self.active_id)
            .unwrap_or(&self.profiles[0])
    }

    /// Selects an existing profile by `id`.
    pub fn select(&mut self, id: u32) -> Result<&Profile, ProfileError> {
        if !self.profiles.iter().any(|p| p.id == id) {
            return Err(ProfileError::NotFound(id));
        }
        self.active_id = id;
        Ok(self.active())
    }

    /// Updates lighting on the active profile.
    pub fn update_active_lighting(&mut self, lighting: LightingMode) {
        if let Some(p) = self.profiles.iter_mut().find(|p| p.id == self.active_id) {
            p.lighting = lighting;
        }
    }

    /// Creates a new profile cloned from defaults or optional name, returning its ID.
    pub fn create(&mut self, requested_name: Option<&str>) -> &Profile {
        let next_id = self.profiles.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        let base_name = requested_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(|| format!("User {next_id}"), ToOwned::to_owned);
        let unique_name = self.unique_name(&base_name);

        let template = self.active().lighting.clone();
        self.profiles.push(Profile {
            id: next_id,
            name: unique_name,
            lighting: template,
        });
        self.active_id = next_id;
        self.active()
    }

    /// Renames a profile after validating non-empty length <= 32 characters.
    pub fn rename(&mut self, id: u32, new_name: &str) -> Result<(), ProfileError> {
        let trimmed = new_name.trim();
        let visible_len = trimmed.chars().filter(|c| !c.is_whitespace()).count();
        if visible_len == 0 || trimmed.chars().count() > 32 {
            return Err(ProfileError::InvalidName);
        }
        let target = self
            .profiles
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or(ProfileError::NotFound(id))?;
        target.name = trimmed.to_string();
        Ok(())
    }

    /// Removes a profile by `id` (refuses to delete the final profile).
    pub fn remove(&mut self, id: u32) -> Result<&Profile, ProfileError> {
        if self.profiles.len() <= 1 {
            return Err(ProfileError::CannotRemoveLast);
        }
        let idx = self
            .profiles
            .iter()
            .position(|p| p.id == id)
            .ok_or(ProfileError::NotFound(id))?;
        self.profiles.remove(idx);
        if self.active_id == id {
            let fallback_idx = idx.saturating_sub(1).min(self.profiles.len() - 1);
            self.active_id = self.profiles[fallback_idx].id;
        }
        Ok(self.active())
    }

    /// Exports one profile as pretty JSON.
    pub fn export_json(&self, id: u32) -> Result<String, ProfileError> {
        let profile = self
            .profiles
            .iter()
            .find(|p| p.id == id)
            .ok_or(ProfileError::NotFound(id))?;
        Ok(serde_json::to_string_pretty(profile)?)
    }

    /// Imports either a native `Profile` JSON or a legacy XPG Prime `XPG_DramProfile.json`.
    pub fn import_json(&mut self, raw: &str) -> Result<&Profile, ProfileError> {
        let imported = if let Ok(p) = serde_json::from_str::<Profile>(raw) {
            p
        } else {
            parse_legacy_xpg_profile(raw)?
        };
        let next_id = self.profiles.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        let unique = self.unique_name(imported.name.trim());
        self.profiles.push(Profile {
            id: next_id,
            name: if unique.is_empty() {
                format!("Imported {next_id}")
            } else {
                unique
            },
            lighting: imported.lighting,
        });
        self.active_id = next_id;
        Ok(self.active())
    }

    fn unique_name(&self, candidate: &str) -> String {
        if !self.profiles.iter().any(|p| p.name == candidate) {
            return candidate.to_string();
        }
        let mut idx = 1usize;
        loop {
            let attempt = format!("{candidate}-{idx}");
            if !self.profiles.iter().any(|p| p.name == attempt) {
                return attempt;
            }
            idx += 1;
        }
    }
}

/// Decodes legacy XPG Prime exported profile format `{ filename: "DramProfile", value: { ... } }`.
fn parse_legacy_xpg_profile(raw: &str) -> Result<Profile, ProfileError> {
    #[derive(Deserialize)]
    struct LegacyColor {
        #[serde(rename = "R")]
        r: u8,
        #[serde(rename = "G")]
        g: u8,
        #[serde(rename = "B")]
        b: u8,
    }
    #[derive(Deserialize)]
    struct LegacyLighting {
        #[serde(rename = "iEffect")]
        effect: u32,
        #[serde(rename = "iBrightness", default = "default_50")]
        brightness: u8,
        #[serde(rename = "iSpeed", default = "default_50")]
        speed: u8,
        #[serde(rename = "iLightingMode", default)]
        lighting_mode: serde_json::Value,
        #[serde(rename = "Direction", default)]
        direction: u8,
        #[serde(rename = "Color", default)]
        color: Vec<LegacyColor>,
    }
    #[derive(Deserialize)]
    struct LegacyContent {
        #[serde(rename = "dramLighting")]
        dram_lighting: LegacyLighting,
    }
    #[derive(Deserialize)]
    struct LegacyValue {
        name: String,
        #[serde(rename = "SyncFlag", default)]
        sync_flag: serde_json::Value,
        content: LegacyContent,
    }
    #[derive(Deserialize)]
    struct LegacyWrapper {
        value: LegacyValue,
    }
    const fn default_50() -> u8 {
        50
    }

    let wrapper: LegacyWrapper = serde_json::from_str(raw)?;
    let dl = wrapper.value.content.dram_lighting;
    let is_canvas = matches!(wrapper.value.sync_flag, serde_json::Value::Bool(true))
        || wrapper.value.sync_flag.as_u64() == Some(1);
    let spectrum = matches!(dl.lighting_mode, serde_json::Value::Bool(true))
        || dl.lighting_mode.as_u64() == Some(1);
    let color = dl
        .color
        .first()
        .map_or(Rgb::CRIMSON, |c| Rgb::new(c.r, c.g, c.b));

    let lighting = if is_canvas {
        LightingMode::Canvas(CanvasConfig::default())
    } else {
        let mode = match dl.effect {
            3 => HardwareMode::Static,
            11 => HardwareMode::Breathing,
            10 => HardwareMode::ColorCycle,
            15 => HardwareMode::Comet,
            17 => HardwareMode::MovingFlash,
            _ => HardwareMode::RainbowWave,
        };
        LightingMode::Hardware(HardwareConfig {
            mode,
            color,
            brightness: dl.brightness.min(100),
            speed: dl.speed.min(100),
            spectrum,
            wave_direction: WaveDirection::from_u8(dl.direction),
            linear_direction: LinearDirection::from_u8(dl.direction),
        })
    };

    Ok(Profile {
        id: 0,
        name: wrapper.value.name,
        lighting,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_crud_and_atomic_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("d50_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);

        let mut store = ProfileStore::default();
        assert_eq!(store.profiles.len(), 2);

        let created_id = store.create(Some("Gaming")).id;
        store.rename(created_id, "Gaming Crimson").unwrap();
        store.save_to_dir(&tmp).unwrap();

        let loaded = ProfileStore::load_from_dir(&tmp);
        assert_eq!(loaded.profiles.len(), 3);
        assert_eq!(loaded.active().name, "Gaming Crimson");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn imports_legacy_xpg_dram_profile() {
        let legacy = r#"{
          "filename": "DramProfile",
          "value": {
            "name": "Old XPG",
            "SyncFlag": 0,
            "content": {
              "dramLighting": {
                "iEffect": 3,
                "iLightingMode": 0,
                "iBrightness": 80,
                "iSpeed": 50,
                "Color": [{"R": 220, "G": 77, "B": 223}],
                "Direction": 0
              }
            }
          }
        }"#;
        let mut store = ProfileStore::default();
        let imported = store.import_json(legacy).unwrap();
        assert_eq!(imported.name, "Old XPG");
        match &imported.lighting {
            LightingMode::Hardware(hw) => {
                assert_eq!(hw.mode, HardwareMode::Static);
                assert_eq!(hw.color, Rgb::new(220, 77, 223));
                assert_eq!(hw.brightness, 80);
            }
            LightingMode::Canvas(_) => panic!("expected hardware mode"),
        }
    }
}
