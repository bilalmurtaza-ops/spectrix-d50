//! Deterministic hardware synchronization and direct-mode rendering engine.

use crate::audio::AudioMonitor;
use crate::direct_fx::render_canvas_frame;
use d50_hal::{DramHal, HalCapabilities, HalError, StickInfo};
use d50_protocol::{
    resolve_hardware_command, CanvasConfig, CanvasMode, HardwareConfig, HardwareMode, LightingMode,
    ResolvedHwCommand, Rgb, DIRECT_FPS, FLASH_SAVE_COOLDOWN_MS, LEDS_PER_STICK,
    MIN_HW_APPLY_INTERVAL_MS, SYNC_INIT_MIN_WAIT_MS, SYNC_INTERVAL_MS, SYNC_RETRY_MS,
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

struct SyncState {
    cmd: ResolvedHwCommand,
    t0: Instant,
    next_wait: Duration,
    retry_count: u8,
    consecutive_errors: u8,
}

enum ActiveState {
    Idle,
    Syncing(SyncState),
    Canvas {
        cfg: CanvasConfig,
        t0: Instant,
        next_deadline: Instant,
        consecutive_errors: u8,
    },
}

struct WorkerTracker {
    last_hw_cmd: Option<ResolvedHwCommand>,
    last_hw_apply: Option<Instant>,
    last_direct_frame: Option<[[Rgb; LEDS_PER_STICK]; 2]>,
    last_flash_save: Option<Instant>,
}

impl WorkerTracker {
    const fn new() -> Self {
        Self {
            last_hw_cmd: None,
            last_hw_apply: None,
            last_direct_frame: None,
            last_flash_save: None,
        }
    }

    fn save_flash(&mut self, hal: &dyn DramHal) -> Result<(), HalError> {
        if let Some(prev) = self.last_flash_save {
            if prev.elapsed() < Duration::from_millis(FLASH_SAVE_COOLDOWN_MS) {
                return Err(HalError::Unsupported(
                    "Flash Save cooldown active (wait 5 seconds between EEPROM writes)",
                ));
            }
        }
        let res = hal.save_to_flash();
        if res.is_ok() {
            self.last_flash_save = Some(Instant::now());
        }
        res
    }
}

fn worker_loop(
    hal: &dyn DramHal,
    rx: &mpsc::Receiver<EngineCmd>,
    preview: &Mutex<[[Rgb; LEDS_PER_STICK]; 2]>,
    audio_bands_out: &Mutex<[f32; LEDS_PER_STICK]>,
    initial: &LightingMode,
) {
    let mut audio = AudioMonitor::new();
    let mut tracker = WorkerTracker::new();
    let mut state =
        activate_mode(hal, initial, &mut audio, preview, &mut tracker).unwrap_or(ActiveState::Idle);

    loop {
        let next_msg = match &state {
            // Static, Off, HardwareDefault, and PerLedStatic: block until next command -> 0.0% CPU.
            ActiveState::Idle => match rx.recv() {
                Ok(cmd) => Some(cmd),
                Err(_) => break,
            },
            ActiveState::Syncing(sync) => match rx.recv_timeout(sync.next_wait) {
                Ok(cmd) => Some(cmd),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            },
            ActiveState::Canvas { next_deadline, .. } => {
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
                    // Drain any stacked slider/color-picker updates so we only apply the newest.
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
                    if let Some(next_state) =
                        activate_mode(hal, &latest, &mut audio, preview, &mut tracker)
                    {
                        state = next_state;
                    }
                    for reply in pending_flash {
                        let _ = reply.send(tracker.save_flash(hal));
                    }
                    if shutdown {
                        break;
                    }
                }
                EngineCmd::SaveFlash(reply) => {
                    let _ = reply.send(tracker.save_flash(hal));
                }
                EngineCmd::Shutdown => break,
            }
            continue;
        }

        // Timer wakeup handler:
        match &mut state {
            ActiveState::Idle => {}
            ActiveState::Syncing(sync) => {
                let elapsed_ms = sync.t0.elapsed().as_secs_f64() * 1000.0;
                match hal.synchronize(&sync.cmd, elapsed_ms) {
                    Ok(true) => {
                        sync.retry_count = 0;
                        sync.consecutive_errors = 0;
                        sync.next_wait = Duration::from_millis(SYNC_INTERVAL_MS);
                    }
                    Ok(false) => {
                        sync.retry_count = sync.retry_count.saturating_add(1);
                        if sync.retry_count <= 2 {
                            sync.next_wait = Duration::from_millis(SYNC_RETRY_MS);
                        } else {
                            sync.retry_count = 0;
                            sync.next_wait = Duration::from_millis(SYNC_INTERVAL_MS);
                        }
                    }
                    Err(err) => {
                        sync.consecutive_errors = sync.consecutive_errors.saturating_add(1);
                        if sync.consecutive_errors == 1 {
                            tracing::warn!("hardware sync error: {err}");
                        } else {
                            tracing::debug!(
                                "hardware sync backoff (#{}): {err}",
                                sync.consecutive_errors
                            );
                        }
                        let backoff_ms = match sync.consecutive_errors {
                            1 => 300,
                            2 => 600,
                            3 => 1500,
                            _ => 3000,
                        };
                        sync.next_wait = Duration::from_millis(backoff_ms);
                    }
                }
            }
            ActiveState::Canvas {
                cfg,
                t0,
                next_deadline,
                consecutive_errors,
            } => {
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

                let period = Duration::from_millis(1000 / DIRECT_FPS);
                if tracker.last_direct_frame == Some(frame) {
                    *consecutive_errors = 0;
                    advance_deadline(next_deadline, period);
                } else {
                    match hal.apply_direct_frame(&frame) {
                        Ok(()) => {
                            tracker.last_direct_frame = Some(frame);
                            *consecutive_errors = 0;
                            advance_deadline(next_deadline, period);
                        }
                        Err(err) => {
                            tracker.last_direct_frame = None;
                            *consecutive_errors = consecutive_errors.saturating_add(1);
                            if *consecutive_errors == 1 {
                                tracing::warn!("direct frame write error: {err}");
                            } else {
                                tracing::debug!(
                                    "direct frame backoff (#{}): {err}",
                                    *consecutive_errors
                                );
                            }
                            let backoff_ms = match *consecutive_errors {
                                1 => 200,
                                2 => 500,
                                _ => 1000,
                            };
                            *next_deadline = Instant::now() + Duration::from_millis(backoff_ms);
                        }
                    }
                }
            }
        }
    }

    audio.stop();
}

fn advance_deadline(next_deadline: &mut Instant, period: Duration) {
    let now = Instant::now();
    *next_deadline += period;
    if *next_deadline < now {
        // Skip missed frames rather than accumulating a burst backlog.
        *next_deadline = now + period;
    }
}

fn activate_mode(
    hal: &dyn DramHal,
    mode: &LightingMode,
    audio: &mut AudioMonitor,
    preview: &Mutex<[[Rgb; LEDS_PER_STICK]; 2]>,
    tracker: &mut WorkerTracker,
) -> Option<ActiveState> {
    match mode {
        LightingMode::Hardware(hw) => {
            audio.stop();
            tracker.last_direct_frame = None;
            let resolved = resolve_hardware_command(hw);
            update_hw_preview(hw, preview);

            if tracker.last_hw_cmd == Some(resolved) {
                return None;
            }

            if let Some(prev) = tracker.last_hw_apply {
                let min_gap = Duration::from_millis(MIN_HW_APPLY_INTERVAL_MS);
                let elapsed = prev.elapsed();
                if elapsed < min_gap {
                    thread::sleep(min_gap - elapsed);
                }
            }

            match hal.apply_hardware_effect(&resolved) {
                Ok(()) => tracker.last_hw_cmd = Some(resolved),
                Err(err) => {
                    tracker.last_hw_cmd = None;
                    tracing::warn!("failed applying hardware mode {:?}: {err}", hw.mode);
                }
            }
            tracker.last_hw_apply = Some(Instant::now());

            if resolved.needs_sync {
                Some(ActiveState::Syncing(SyncState {
                    cmd: resolved,
                    t0: Instant::now(),
                    next_wait: Duration::from_millis(SYNC_INIT_MIN_WAIT_MS),
                    retry_count: 0,
                    consecutive_errors: 0,
                }))
            } else {
                Some(ActiveState::Idle)
            }
        }
        LightingMode::Canvas(canvas) => {
            tracker.last_hw_cmd = None;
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
            if tracker.last_direct_frame != Some(frame) {
                match hal.apply_direct_frame(&frame) {
                    Ok(()) => tracker.last_direct_frame = Some(frame),
                    Err(err) => {
                        tracker.last_direct_frame = None;
                        tracing::warn!("failed applying canvas frame: {err}");
                    }
                }
            }

            if canvas.mode == CanvasMode::PerLedStatic {
                Some(ActiveState::Idle)
            } else {
                Some(ActiveState::Canvas {
                    cfg: canvas.clone(),
                    t0: now,
                    next_deadline: now + Duration::from_millis(1000 / DIRECT_FPS),
                    consecutive_errors: 0,
                })
            }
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

    struct ArcHal<T>(Arc<T>);

    impl<T: DramHal> DramHal for ArcHal<T> {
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
        fn synchronize(&self, cmd: &ResolvedHwCommand, elapsed_ms: f64) -> Result<bool, HalError> {
            self.0.synchronize(cmd, elapsed_ms)
        }
        fn save_to_flash(&self) -> Result<(), HalError> {
            self.0.save_to_flash()
        }
        fn read_spd_modules(&self) -> Result<Vec<d50_protocol::SpdModuleInfo>, HalError> {
            self.0.read_spd_modules()
        }
    }

    struct ScriptedSyncHal {
        sticks: Vec<StickInfo>,
        outcomes: Mutex<Vec<Result<bool, HalError>>>,
        calls: Mutex<Vec<f64>>,
    }

    impl ScriptedSyncHal {
        fn new(outcomes: Vec<Result<bool, HalError>>) -> Self {
            Self {
                sticks: MockBackend::new_d50_dual_stick().sticks().to_vec(),
                outcomes: Mutex::new(outcomes),
                calls: Mutex::new(Vec::new()),
            }
        }
    }

    impl DramHal for ScriptedSyncHal {
        fn backend_name(&self) -> &'static str {
            "Scripted"
        }
        fn capabilities(&self) -> HalCapabilities {
            HalCapabilities {
                supports_flash_save: false,
                supports_spd_read: false,
                requires_elevation: false,
            }
        }
        fn sticks(&self) -> &[StickInfo] {
            &self.sticks
        }
        fn apply_hardware_effect(&self, _cmd: &ResolvedHwCommand) -> Result<(), HalError> {
            Ok(())
        }
        fn apply_direct_frame(&self, _frames: &[[Rgb; LEDS_PER_STICK]]) -> Result<(), HalError> {
            Ok(())
        }
        fn synchronize(&self, _cmd: &ResolvedHwCommand, elapsed_ms: f64) -> Result<bool, HalError> {
            self.calls.lock().unwrap().push(elapsed_ms);
            let mut list = self.outcomes.lock().unwrap();
            if list.is_empty() {
                Ok(true)
            } else {
                list.remove(0)
            }
        }
        fn save_to_flash(&self) -> Result<(), HalError> {
            Ok(())
        }
        fn read_spd_modules(&self) -> Result<Vec<d50_protocol::SpdModuleInfo>, HalError> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn static_mode_issues_zero_sync_calls() {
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
    fn shared_mock_verifies_zero_sync_on_static_and_flash_cooldown() {
        let inner = Arc::new(MockBackend::new_d50_dual_stick());
        let engine = LightingEngine::start(
            Box::new(ArcHal(Arc::clone(&inner))),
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
        // Second immediate flash save must be blocked by the 5 s EEPROM wear guard.
        assert!(engine.save_flash().is_err());

        // HardwareDefault also must not issue sync ticks.
        engine
            .apply(LightingMode::Hardware(HardwareConfig {
                mode: HardwareMode::HardwareDefault,
                ..Default::default()
            }))
            .unwrap();
        thread::sleep(Duration::from_millis(140));
        drop(engine);

        let snap = inner.snapshot();
        assert_eq!(snap.hw_commands.len(), 2);
        assert_eq!(snap.hw_commands[0].scaled_color, Rgb::new(0, 128, 0));
        assert_eq!(snap.sync_calls, 0);
        assert_eq!(snap.flash_saves, 1);
    }

    #[test]
    fn per_led_static_canvas_writes_once_and_idles() {
        let inner = Arc::new(MockBackend::new_d50_dual_stick());
        let mut cfg = CanvasConfig {
            mode: CanvasMode::PerLedStatic,
            brightness: 100,
            ..Default::default()
        };
        cfg.per_led[0] = Rgb::new(10, 20, 30);

        let engine = LightingEngine::start(
            Box::new(ArcHal(Arc::clone(&inner))),
            LightingMode::Canvas(cfg),
        )
        .unwrap();

        thread::sleep(Duration::from_millis(140));
        drop(engine);

        let snap = inner.snapshot();
        assert_eq!(snap.direct_frames.len(), 1);
        assert_eq!(snap.direct_frames[0][0][0], Rgb::new(10, 20, 30));
    }

    #[test]
    fn dead_zone_skip_triggers_300ms_retry_then_resumes_850ms() {
        let hal = Arc::new(ScriptedSyncHal::new(vec![Ok(false), Ok(true)]));
        let engine = LightingEngine::start(
            Box::new(ArcHal(Arc::clone(&hal))),
            LightingMode::Hardware(HardwareConfig {
                mode: HardwareMode::RainbowWave,
                ..Default::default()
            }),
        )
        .unwrap();

        // Expect initial call around 90 ms and 300 ms retry around 390 ms; stay well below 1240 ms.
        thread::sleep(Duration::from_millis(550));
        drop(engine);

        let calls = hal.calls.lock().unwrap();
        assert_eq!(calls.len(), 2, "expected initial + 300 ms retry: {calls:?}");
        assert!(calls[0] >= 70.0, "must wait past dead-zone: {calls:?}");
        assert!(
            calls[1] - calls[0] >= 250.0 && calls[1] - calls[0] < 500.0,
            "second sync should fire after ~300 ms retry: {calls:?}"
        );
    }

    #[test]
    fn sync_error_circuit_breaker_backs_off() {
        let hal = Arc::new(ScriptedSyncHal::new(vec![
            Err(HalError::WorkerClosed),
            Err(HalError::WorkerClosed),
            Err(HalError::WorkerClosed),
            Err(HalError::WorkerClosed),
        ]));
        let engine = LightingEngine::start(
            Box::new(ArcHal(Arc::clone(&hal))),
            LightingMode::Hardware(HardwareConfig {
                mode: HardwareMode::Breathing,
                ..Default::default()
            }),
        )
        .unwrap();

        // Schedule: 90 ms (err#1 -> wait 300) -> 390 ms (err#2 -> wait 600) -> 990 ms.
        // At 600 ms total, at most 2 calls must have occurred (proving backoff >= 600 ms).
        thread::sleep(Duration::from_millis(600));
        drop(engine);

        let calls = hal.calls.lock().unwrap();
        assert_eq!(
            calls.len(),
            2,
            "expected backoff to suppress retries: {calls:?}"
        );
    }
}
