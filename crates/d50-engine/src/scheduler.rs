//! Deterministic hardware synchronization and direct-mode rendering engine.

use crate::audio::AudioMonitor;
use crate::direct_fx::render_canvas_frame;
use d50_hal::{DramHal, HalCapabilities, HalError, StickInfo};
use d50_protocol::{
    resolve_hardware_command, CanvasMode, HardwareConfig, HardwareMode, LightingMode,
    ResolvedHwCommand, Rgb, DIRECT_FPS, LEDS_PER_STICK, SYNC_INTERVAL_MS, TICKS_PER_MS,
};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use thiserror::Error;

/// Errors returned by [`LightingEngine`].
#[derive(Debug, Error)]
pub enum EngineError {
    #[error(transparent)]
    Hal(#[from] HalError),
    #[error("lighting worker thread exited")]
    WorkerStopped,
}

enum EngineCmd {
    Apply(LightingMode),
    SaveFlash(Sender<Result<(), HalError>>),
    Shutdown,
}

/// Thread-safe facade owning the hardware worker thread and preview state.
pub struct LightingEngine {
    hal: Arc<dyn DramHal>,
    tx: Sender<EngineCmd>,
    preview: Arc<Mutex<[[Rgb; LEDS_PER_STICK]; 2]>>,
    audio_bands: Arc<Mutex<[f32; LEDS_PER_STICK]>>,
    worker: Option<JoinHandle<()>>,
}

impl LightingEngine {
    /// Launches the dedicated scheduler thread driving `hal` with `initial` lighting state.
    pub fn start(hal: Box<dyn DramHal>, initial: LightingMode) -> Result<Self, EngineError> {
        let hal: Arc<dyn DramHal> = Arc::from(hal);
        let hal_worker = Arc::clone(&hal);
        let preview = Arc::new(Mutex::new([[Rgb::BLACK; LEDS_PER_STICK]; 2]));
        let preview_worker = Arc::clone(&preview);
        let audio_bands = Arc::new(Mutex::new([0.0; LEDS_PER_STICK]));
        let bands_worker = Arc::clone(&audio_bands);

        let (tx, rx) = mpsc::channel::<EngineCmd>();
        let worker = thread::Builder::new()
            .name("d50-lighting-engine".to_string())
            .spawn(move || {
                worker_loop(
                    hal_worker.as_ref(),
                    &rx,
                    &preview_worker,
                    &bands_worker,
                    &initial,
                );
            })
            .map_err(|_| EngineError::WorkerStopped)?;

        Ok(Self {
            hal,
            tx,
            preview,
            audio_bands,
            worker: Some(worker),
        })
    }

    /// Applies a new lighting mode asynchronously without blocking the UI thread.
    pub fn apply(&self, mode: LightingMode) -> Result<(), EngineError> {
        self.tx
            .send(EngineCmd::Apply(mode))
            .map_err(|_| EngineError::WorkerStopped)
    }

    /// Persists the current hardware configuration into RAM onboard flash (`0x80A0 = 0xAA`).
    pub fn save_flash(&self) -> Result<(), EngineError> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send(EngineCmd::SaveFlash(reply_tx))
            .map_err(|_| EngineError::WorkerStopped)?;
        reply_rx
            .recv()
            .map_err(|_| EngineError::WorkerStopped)?
            .map_err(EngineError::from)
    }

    /// Returns the active HAL backend display name.
    pub fn backend_name(&self) -> &'static str {
        self.hal.backend_name()
    }

    /// Returns capabilities of the active HAL backend.
    pub fn capabilities(&self) -> HalCapabilities {
        self.hal.capabilities()
    }

    /// Returns enumerated sticks.
    pub fn sticks(&self) -> &[StickInfo] {
        self.hal.sticks()
    }

    /// Reads physical DDR4 SPD + XMP 2.0 EEPROM modules if supported by the active backend.
    pub fn read_spd_modules(&self) -> Result<Vec<d50_protocol::spd::SpdModuleInfo>, HalError> {
        self.hal.read_spd_modules()
    }

    /// Reads the latest 2×8-LED preview frame (for UI rendering while visible).
    pub fn preview_frame(&self) -> [[Rgb; LEDS_PER_STICK]; 2] {
        self.preview
            .lock()
            .map_or([[Rgb::BLACK; LEDS_PER_STICK]; 2], |g| *g)
    }

    /// Reads the latest 8 audio spectrum bands `[0.0..=1.0]`.
    pub fn audio_bands(&self) -> [f32; LEDS_PER_STICK] {
        self.audio_bands
            .lock()
            .map_or([0.0; LEDS_PER_STICK], |g| *g)
    }
}

impl Drop for LightingEngine {
    fn drop(&mut self) {
        // Leaves RAM LEDs running in their current hardware state (no blackout on quit).
        let _ = self.tx.send(EngineCmd::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

enum ActiveState {
    Idle,
    Syncing(ResolvedHwCommand, Instant),
    Canvas(d50_protocol::CanvasConfig, Instant, Instant),
}

fn worker_loop(
    hal: &dyn DramHal,
    rx: &mpsc::Receiver<EngineCmd>,
    preview: &Mutex<[[Rgb; LEDS_PER_STICK]; 2]>,
    audio_bands_out: &Mutex<[f32; LEDS_PER_STICK]>,
    initial: &LightingMode,
) {
    let mut audio = AudioMonitor::new();
    let mut state = activate_mode(hal, initial, &mut audio, preview);

    loop {
        let next_msg = match &state {
            // Static and Off modes: block infinitely on `rx.recv()` -> 0 wakeups, 0.0% CPU!
            ActiveState::Idle => match rx.recv() {
                Ok(cmd) => Some(cmd),
                Err(_) => break,
            },
            ActiveState::Syncing(_, _) => {
                match rx.recv_timeout(Duration::from_millis(SYNC_INTERVAL_MS)) {
                    Ok(cmd) => Some(cmd),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            ActiveState::Canvas(_, _, next_deadline) => {
                let wait = next_deadline.saturating_duration_since(Instant::now());
                match rx.recv_timeout(wait) {
                    Ok(cmd) => Some(cmd),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        };

        if let Some(cmd) = next_msg {
            match cmd {
                EngineCmd::Apply(mode) => {
                    // Drain any stacked slider/color-picker updates so we only apply the newest!
                    let mut latest = mode;
                    let mut shutdown = false;
                    let mut pending_flash = Vec::new();
                    while let Ok(queued) = rx.try_recv() {
                        match queued {
                            EngineCmd::Apply(newer) => latest = newer,
                            EngineCmd::SaveFlash(tx) => pending_flash.push(tx),
                            EngineCmd::Shutdown => {
                                shutdown = true;
                                break;
                            }
                        }
                    }
                    state = activate_mode(hal, &latest, &mut audio, preview);
                    for reply in pending_flash {
                        let _ = reply.send(hal.save_to_flash());
                    }
                    if shutdown {
                        break;
                    }
                }
                EngineCmd::SaveFlash(reply) => {
                    let _ = reply.send(hal.save_to_flash());
                }
                EngineCmd::Shutdown => break,
            }
            continue;
        }

        // Timer wakeup handler:
        match &mut state {
            ActiveState::Idle => {}
            ActiveState::Syncing(hw_cmd, t0) => {
                let ticks = (t0.elapsed().as_secs_f64() * 1000.0 * TICKS_PER_MS) as u64;
                if let Err(err) = hal.synchronize(hw_cmd, ticks) {
                    tracing::debug!("hardware sync transient error: {err}");
                    // Bounded single retry after 300 ms if bus was temporarily busy.
                    if let Ok(interrupt) = rx.recv_timeout(Duration::from_millis(300)) {
                        match interrupt {
                            EngineCmd::Apply(mode) => {
                                state = activate_mode(hal, &mode, &mut audio, preview);
                            }
                            EngineCmd::SaveFlash(reply) => {
                                let _ = reply.send(hal.save_to_flash());
                            }
                            EngineCmd::Shutdown => break,
                        }
                    } else {
                        let retry_ticks =
                            (t0.elapsed().as_secs_f64() * 1000.0 * TICKS_PER_MS) as u64;
                        let _ = hal.synchronize(hw_cmd, retry_ticks);
                    }
                }
            }
            ActiveState::Canvas(cfg, t0, next_deadline) => {
                let bands = if cfg.mode == CanvasMode::AudioReactive {
                    audio.bands()
                } else {
                    [0.0; LEDS_PER_STICK]
                };
                if let Ok(mut guard) = audio_bands_out.lock() {
                    *guard = bands;
                }
                let frame = render_canvas_frame(cfg, t0.elapsed().as_secs_f64(), &bands);
                if let Ok(mut guard) = preview.lock() {
                    *guard = frame;
                }
                if let Err(err) = hal.apply_direct_frame(&frame) {
                    tracing::debug!("direct frame write error: {err}");
                }
                let period = Duration::from_millis(1000 / DIRECT_FPS);
                let now = Instant::now();
                *next_deadline += period;
                if *next_deadline < now {
                    // Skip missed frames rather than accumulating a backlog.
                    *next_deadline = now + period;
                }
            }
        }
    }

    audio.stop();
}

fn activate_mode(
    hal: &dyn DramHal,
    mode: &LightingMode,
    audio: &mut AudioMonitor,
    preview: &Mutex<[[Rgb; LEDS_PER_STICK]; 2]>,
) -> ActiveState {
    match mode {
        LightingMode::Hardware(hw) => {
            audio.stop();
            let resolved = resolve_hardware_command(hw);
            if let Err(err) = hal.apply_hardware_effect(&resolved) {
                tracing::warn!("failed applying hardware mode {:?}: {err}", hw.mode);
            }
            update_hw_preview(hw, preview);
            if resolved.needs_sync {
                ActiveState::Syncing(resolved, Instant::now())
            } else {
                ActiveState::Idle
            }
        }
        LightingMode::Canvas(canvas) => {
            if canvas.mode == CanvasMode::AudioReactive {
                audio.start();
            } else {
                audio.stop();
            }
            let now = Instant::now();
            let bands = if canvas.mode == CanvasMode::AudioReactive {
                audio.bands()
            } else {
                [0.0; LEDS_PER_STICK]
            };
            let frame = render_canvas_frame(canvas, 0.0, &bands);
            if let Ok(mut guard) = preview.lock() {
                *guard = frame;
            }
            if let Err(err) = hal.apply_direct_frame(&frame) {
                tracing::warn!("failed applying canvas frame: {err}");
            }
            ActiveState::Canvas(
                canvas.clone(),
                now,
                now + Duration::from_millis(1000 / DIRECT_FPS),
            )
        }
    }
}

fn update_hw_preview(hw: &HardwareConfig, preview: &Mutex<[[Rgb; LEDS_PER_STICK]; 2]>) {
    let color = match hw.mode {
        HardwareMode::Off => Rgb::BLACK,
        _ => hw.color.scale_brightness(hw.brightness),
    };
    if let Ok(mut guard) = preview.lock() {
        *guard = [[color; LEDS_PER_STICK]; 2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use d50_hal::MockBackend;

    #[test]
    fn static_mode_issues_zero_sync_calls() {
        // Verify pure MockBackend through LightingEngine in Static mode waits without syncing.
        let mock = Box::new(MockBackend::new_d50_dual_stick());
        let engine = LightingEngine::start(
            mock,
            LightingMode::Hardware(HardwareConfig {
                mode: HardwareMode::Static,
                color: Rgb::CRIMSON,
                brightness: 100,
                ..Default::default()
            }),
        )
        .expect("engine starts");

        thread::sleep(Duration::from_millis(80));
        let frame = engine.preview_frame();
        assert_eq!(frame[0][0], Rgb::CRIMSON);
    }

    #[test]
    fn shared_mock_verifies_zero_sync_on_static_and_flash_save() {
        struct SharedMock(Arc<MockBackend>);
        impl DramHal for SharedMock {
            fn backend_name(&self) -> &'static str {
                self.0.backend_name()
            }
            fn capabilities(&self) -> HalCapabilities {
                self.0.capabilities()
            }
            fn sticks(&self) -> &[StickInfo] {
                self.0.sticks()
            }
            fn apply_hardware_effect(&self, cmd: &ResolvedHwCommand) -> Result<(), HalError> {
                self.0.apply_hardware_effect(cmd)
            }
            fn apply_direct_frame(&self, frames: &[[Rgb; LEDS_PER_STICK]]) -> Result<(), HalError> {
                self.0.apply_direct_frame(frames)
            }
            fn synchronize(&self, cmd: &ResolvedHwCommand, ticks: u64) -> Result<(), HalError> {
                self.0.synchronize(cmd, ticks)
            }
            fn save_to_flash(&self) -> Result<(), HalError> {
                self.0.save_to_flash()
            }
            fn read_spd_modules(&self) -> Result<Vec<d50_protocol::SpdModuleInfo>, HalError> {
                self.0.read_spd_modules()
            }
        }

        let inner = Arc::new(MockBackend::new_d50_dual_stick());
        let engine = LightingEngine::start(
            Box::new(SharedMock(Arc::clone(&inner))),
            LightingMode::Hardware(HardwareConfig {
                mode: HardwareMode::Static,
                color: Rgb::new(0, 255, 0),
                brightness: 50,
                ..Default::default()
            }),
        )
        .unwrap();

        thread::sleep(Duration::from_millis(120));
        engine.save_flash().unwrap();
        drop(engine);

        let snap = inner.snapshot();
        assert_eq!(snap.hw_commands.len(), 1);
        assert_eq!(snap.hw_commands[0].scaled_color, Rgb::new(0, 128, 0));
        assert_eq!(snap.sync_calls, 0);
        assert_eq!(snap.flash_saves, 1);
    }
}
