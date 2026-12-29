//! On-demand Windows WASAPI loopback audio capture and 256-point radix-2 FFT spectrum analyzer.
//!
//! Spawns a worker thread ONLY while [`AudioReactive`](d50_protocol::CanvasMode::AudioReactive)
//! is active and releases all Core Audio handles immediately on drop or `stop()`.

use d50_protocol::LEDS_PER_STICK;
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};

const FFT_SIZE: usize = 256;

/// Manages an optional background WASAPI loopback capture stream.
pub struct AudioMonitor {
    bands: Arc<Mutex<[f32; LEDS_PER_STICK]>>,
    running: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Default for AudioMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioMonitor {
    /// Creates an inactive monitor with zero threads or COM handles allocated.
    pub fn new() -> Self {
        Self {
            bands: Arc::new(Mutex::new([0.0; LEDS_PER_STICK])),
            running: Arc::new(AtomicBool::new(false)),
            worker: None,
        }
    }

    /// Starts WASAPI loopback capture if not already running.
    pub fn start(&mut self) {
        if self.worker.is_some() {
            return;
        }
        self.running.store(true, Ordering::SeqCst);
        let running = Arc::clone(&self.running);
        let bands = Arc::clone(&self.bands);
        match thread::Builder::new()
            .name("wasapi-audio-fft".to_string())
            .spawn(move || audio_worker(&running, &bands))
        {
            Ok(h) => self.worker = Some(h),
            Err(e) => {
                self.running.store(false, Ordering::SeqCst);
                tracing::warn!("failed to spawn WASAPI audio thread: {e}");
            }
        }
    }

    /// Stops WASAPI loopback capture and releases all COM objects.
    pub fn stop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
        if let Ok(mut guard) = self.bands.lock() {
            *guard = [0.0; LEDS_PER_STICK];
        }
    }

    /// Returns the latest smoothed 8-band spectrum `[0.0..=1.0]`.
    pub fn bands(&self) -> [f32; LEDS_PER_STICK] {
        self.bands.lock().map_or([0.0; LEDS_PER_STICK], |g| *g)
    }
}

impl Drop for AudioMonitor {
    fn drop(&mut self) {
        self.stop();
    }
}

struct ComGuard;

impl Drop for ComGuard {
    fn drop(&mut self) {
        // SAFETY: Paired with `CoInitializeEx` on this worker thread.
        unsafe { CoUninitialize() };
    }
}

struct FormatGuard(*mut WAVEFORMATEX);

impl Drop for FormatGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `GetMixFormat` allocation is freed with `CoTaskMemFree`.
            unsafe { CoTaskMemFree(Some(self.0.cast())) };
        }
    }
}

fn audio_worker(running: &Arc<AtomicBool>, bands_out: &Arc<Mutex<[f32; LEDS_PER_STICK]>>) {
    if let Err(err) = run_wasapi_loop(running, bands_out) {
        tracing::warn!("WASAPI loopback capture stopped: {err:?}");
    }
}

fn run_wasapi_loop(
    running: &AtomicBool,
    bands_out: &Mutex<[f32; LEDS_PER_STICK]>,
) -> windows::core::Result<()> {
    // SAFETY: Standard Win32 COM initialization for Core Audio on a dedicated thread.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let _com = ComGuard;

    // SAFETY: Instantiates Windows `MMDeviceEnumerator` COM object.
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    // SAFETY: Queries default multimedia playback endpoint for loopback recording.
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)? };
    // SAFETY: Activates `IAudioClient` interface on endpoint.
    let audio_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None)? };

    // SAFETY: `GetMixFormat` allocates a `WAVEFORMATEX` via `CoTaskMemAlloc` freed below.
    let format_ptr = unsafe { audio_client.GetMixFormat()? };
    let _fmt_guard = FormatGuard(format_ptr);
    // SAFETY: `format_ptr` is non-null after `GetMixFormat()?`.
    let fmt = unsafe { &*format_ptr };
    let channels = (fmt.nChannels as usize).max(1);
    let block_align = (fmt.nBlockAlign as usize).max(1);
    let bits_per_sample = fmt.wBitsPerSample;

    // SAFETY: Initializes shared-mode loopback stream using system mix format.
    unsafe {
        audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            0,
            0,
            format_ptr,
            None,
        )?;
    }

    // SAFETY: Retrieves capture service from initialized `IAudioClient`.
    let capture: IAudioCaptureClient = unsafe { audio_client.GetService()? };
    // SAFETY: Starts capture streaming.
    unsafe { audio_client.Start()? };

    let mut ring = [0.0_f32; FFT_SIZE];
    let mut ring_pos = 0usize;
    let mut smoothed = [0.0_f32; LEDS_PER_STICK];

    while running.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(16));
        // SAFETY: Queries next queued packet frame count.
        let mut packet_len = unsafe { capture.GetNextPacketSize().unwrap_or(0) };

        while packet_len > 0 && running.load(Ordering::Relaxed) {
            let mut data_ptr: *mut u8 = std::ptr::null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;

            // SAFETY: Acquires read buffer from WASAPI capture ring.
            let hr = unsafe {
                capture.GetBuffer(
                    &raw mut data_ptr,
                    &raw mut frames,
                    &raw mut flags,
                    None,
                    None,
                )
            };
            if hr.is_err() {
                break;
            }

            let frame_count = frames as usize;
            if (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null() {
                for _ in 0..frame_count {
                    ring[ring_pos] = 0.0;
                    ring_pos = (ring_pos + 1) % FFT_SIZE;
                }
            } else {
                let byte_len = frame_count.saturating_mul(block_align);
                // SAFETY: `data_ptr` is valid for `frame_count * block_align` bytes until `ReleaseBuffer`.
                let raw = unsafe { std::slice::from_raw_parts(data_ptr, byte_len) };
                push_pcm_to_ring(
                    raw,
                    frame_count,
                    channels,
                    block_align,
                    bits_per_sample,
                    &mut ring,
                    &mut ring_pos,
                );
            }

            // SAFETY: Releases capture buffer back to WASAPI.
            let _ = unsafe { capture.ReleaseBuffer(frames) };
            // SAFETY: Checks whether additional packets are buffered.
            packet_len = unsafe { capture.GetNextPacketSize().unwrap_or(0) };
        }

        let ordered = reorder_ring(&ring, ring_pos);
        let raw_bands = compute_8band_spectrum(&ordered);
        for (dst, src) in smoothed.iter_mut().zip(raw_bands.iter()) {
            *dst = if *src > *dst {
                *dst * 0.35 + *src * 0.65
            } else {
                *dst * 0.80 + *src * 0.20
            };
        }
        if let Ok(mut guard) = bands_out.lock() {
            *guard = smoothed;
        }
    }

    // SAFETY: Stops WASAPI stream cleanly prior to `Drop`.
    unsafe {
        let _ = audio_client.Stop();
    }
    Ok(())
}

fn push_pcm_to_ring(
    raw: &[u8],
    frames: usize,
    channels: usize,
    block_align: usize,
    bits_per_sample: u16,
    ring: &mut [f32; FFT_SIZE],
    ring_pos: &mut usize,
) {
    for f in 0..frames {
        let frame_start = f * block_align;
        let mut mono = 0.0_f32;
        if bits_per_sample == 32 && block_align >= channels * 4 {
            for c in 0..channels {
                let o = frame_start + c * 4;
                if let Some(chunk) = raw.get(o..o + 4) {
                    mono += f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                }
            }
            mono /= channels as f32;
        } else if bits_per_sample == 16 && block_align >= channels * 2 {
            for c in 0..channels {
                let o = frame_start + c * 2;
                if let Some(chunk) = raw.get(o..o + 2) {
                    mono += f32::from(i16::from_le_bytes([chunk[0], chunk[1]])) / 32768.0;
                }
            }
            mono /= channels as f32;
        }
        ring[*ring_pos] = mono.clamp(-1.0, 1.0);
        *ring_pos = (*ring_pos + 1) % FFT_SIZE;
    }
}

fn reorder_ring(ring: &[f32; FFT_SIZE], head: usize) -> [f32; FFT_SIZE] {
    let mut out = [0.0_f32; FFT_SIZE];
    let tail = FFT_SIZE - head;
    out[..tail].copy_from_slice(&ring[head..]);
    out[tail..].copy_from_slice(&ring[..head]);
    out
}

/// Computes 8 perceptually spaced spectral energy bands `[0.0..=1.0]` from 256 PCM samples.
pub fn compute_8band_spectrum(samples: &[f32; FFT_SIZE]) -> [f32; LEDS_PER_STICK] {
    // 8 logarithmic bin spans across DC..Nyquist (128 bins at ~187 Hz/bin for 48 kHz audio).
    const BIN_RANGES: [(usize, usize); LEDS_PER_STICK] = [
        (1, 2),
        (2, 4),
        (4, 7),
        (7, 12),
        (12, 20),
        (20, 35),
        (35, 64),
        (64, 120),
    ];

    let mut real = [0.0_f32; FFT_SIZE];
    let mut imag = [0.0_f32; FFT_SIZE];

    // Apply Hann window to minimize spectral leakage.
    for (i, (&s, dst)) in samples.iter().zip(real.iter_mut()).enumerate() {
        let w = 0.5 * (1.0 - (TAU * i as f32 / (FFT_SIZE - 1) as f32).cos());
        *dst = s * w;
    }

    fft_radix2(&mut real, &mut imag);

    let mut bands = [0.0_f32; LEDS_PER_STICK];
    for (band_idx, &(lo, hi)) in BIN_RANGES.iter().enumerate() {
        let mut peak = 0.0_f32;
        for bin in lo..hi {
            let mag = real[bin].hypot(imag[bin]) / (FFT_SIZE as f32 * 0.25);
            if mag > peak {
                peak = mag;
            }
        }
        // Gentle log compression so quiet and loud tracks both animate crisply.
        bands[band_idx] = (peak * 6.0).ln_1p().min(2.2) / 2.2;
    }
    bands
}

fn fft_radix2(real: &mut [f32; FFT_SIZE], imag: &mut [f32; FFT_SIZE]) {
    let n = FFT_SIZE;
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            real.swap(i, j);
            imag.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let half = len / 2;
        let angle = -TAU / len as f32;
        for start in (0..n).step_by(len) {
            for k in 0..half {
                let theta = angle * k as f32;
                let (sin_t, cos_t) = theta.sin_cos();
                let even = start + k;
                let odd = even + half;
                let tr = real[odd] * cos_t - imag[odd] * sin_t;
                let ti = real[odd] * sin_t + imag[odd] * cos_t;
                real[odd] = real[even] - tr;
                imag[odd] = imag[even] - ti;
                real[even] += tr;
                imag[even] += ti;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_detects_low_frequency_sine_in_lowest_bands() {
        let mut samples = [0.0_f32; FFT_SIZE];
        // Bin 2 frequency (~375 Hz at 48 kHz)
        for (i, s) in samples.iter_mut().enumerate() {
            *s = (TAU * 2.0 * i as f32 / FFT_SIZE as f32).sin();
        }
        let bands = compute_8band_spectrum(&samples);
        assert!(
            bands[1] > 0.6,
            "expected strong energy in band 1, got {bands:?}"
        );
        assert!(
            bands[7] < 0.05,
            "expected near-zero treble energy, got {bands:?}"
        );
    }
}
