use crate::protocol::{encode_binary_frame, now_ms, MSG_AUDIO_PC_MIC, TARGET_AUDIO_SAMPLE_RATE};
use crate::state::{BridgeState, DEFAULT_NOISE_GATE};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::thread;

const CHUNK_SAMPLES_16K: usize = 320; // 20 ms @ 16 kHz mono
const GATE_HOLD_FRAMES: u32 = 14; // 280 ms hold prevents mid-word chopping
const GATE_RELEASE_FRAMES: u32 = 3; // 60 ms smooth fade-out tail
const JITTER_PREFILL_SAMPLES: usize = 640; // 40 ms pre-fill after silence prevents crackles

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub name: String,
    pub is_default: bool,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDevicesResponse {
    pub inputs: Vec<AudioDeviceInfo>,
    pub outputs: Vec<AudioDeviceInfo>,
}

pub enum AudioCommand {
    Reconfigure,
    Stop,
}

/// Smooth hysteresis + auto-calibrating noise gate preventing voice breakup and BT echo chatter.
pub struct AdaptiveNoiseGate {
    ambient_floor: f32,
    hold_remaining: u32,
    release_remaining: u32,
    calibrating: bool,
    cal_peak_rms: f32,
}

impl AdaptiveNoiseGate {
    pub fn new() -> Self {
        Self {
            ambient_floor: 0.015,
            hold_remaining: 0,
            release_remaining: 0,
            calibrating: false,
            cal_peak_rms: 0.0,
        }
    }

    /// Evaluates one 20ms audio frame. Returns `(gain_multiplier, is_open, effective_threshold, calibrated_gate_opt)`.
    pub fn step(
        &mut self,
        rms: f32,
        user_gate: f32,
        auto_enabled: bool,
        bt_guard_active: bool,
        calibrating_now: bool,
    ) -> (f32, bool, f32, Option<f32>) {
        // Handle 2-second ambient noise floor calibration window
        let mut calibrated_result = None;
        if calibrating_now {
            if !self.calibrating {
                self.calibrating = true;
                self.cal_peak_rms = rms;
            } else {
                self.cal_peak_rms = self.cal_peak_rms.max(rms);
            }
        } else if self.calibrating {
            self.calibrating = false;
            self.ambient_floor = self.cal_peak_rms.clamp(0.005, 0.16);
            let recommended = (self.cal_peak_rms * 2.1 + 0.025).clamp(0.04, 0.20);
            calibrated_result = Some(recommended);
        }

        // Compute adaptive threshold (keeps Bluetooth sink stable and adapts to room hiss)
        let mut effective_open = user_gate;
        if auto_enabled {
            let adaptive_floor = (self.ambient_floor * 2.25 + 0.024).clamp(0.03, 0.18);
            effective_open = effective_open.max(adaptive_floor);
        }
        if bt_guard_active {
            // Prevents Bluetooth A2DP/HFP acoustic feedback & packet breakdown
            effective_open = effective_open.max(DEFAULT_NOISE_GATE);
        }
        // Hysteresis close threshold sits 22% below open threshold so speech never chatters
        let effective_close = (effective_open * 0.78).max(0.004);

        let currently_open = self.hold_remaining > 0;
        let speech_detected = if currently_open {
            rms >= effective_close
        } else {
            rms >= effective_open
        };

        let env_gain = if speech_detected {
            self.hold_remaining = GATE_HOLD_FRAMES;
            self.release_remaining = GATE_RELEASE_FRAMES;
            1.0
        } else if self.hold_remaining > 0 {
            self.hold_remaining -= 1;
            1.0
        } else if self.release_remaining > 0 {
            let g = self.release_remaining as f32 / (GATE_RELEASE_FRAMES as f32 + 1.0);
            self.release_remaining -= 1;
            g
        } else {
            // Quiet frame: smoothly track ambient noise floor EMA
            if rms < effective_open * 0.95 {
                self.ambient_floor = self.ambient_floor * 0.96 + rms * 0.04;
            }
            0.0
        };

        (env_gain, env_gain > 0.0, effective_open, calibrated_result)
    }

    pub fn ambient_floor(&self) -> f32 {
        self.ambient_floor
    }
}

pub struct AudioController {
    tx: Sender<AudioCommand>,
}

impl AudioController {
    pub fn spawn(state: Arc<BridgeState>) -> Self {
        let (tx, rx) = mpsc::channel::<AudioCommand>();
        thread::Builder::new()
            .name("mirrorbridge-audio".into())
            .spawn(move || {
                let mut active_input: Option<Stream> = None;
                let mut active_output: Option<Stream> = None;

                // Auto-start audio pipelines immediately on launch
                start_streams(&state, &mut active_input, &mut active_output);

                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        AudioCommand::Reconfigure => {
                            drop(active_input.take());
                            drop(active_output.take());
                            start_streams(&state, &mut active_input, &mut active_output);
                        }
                        AudioCommand::Stop => {
                            drop(active_input.take());
                            drop(active_output.take());
                            state.set_mic_rms(0.0);
                            state.set_speaker_rms(0.0);
                        }
                    }
                }
            })
            .expect("failed to spawn audio worker thread");

        Self { tx }
    }

    pub fn reconfigure(&self) {
        let _ = self.tx.send(AudioCommand::Reconfigure);
    }

    pub fn stop(&self) {
        let _ = self.tx.send(AudioCommand::Stop);
    }
}

pub fn list_audio_devices() -> AudioDevicesResponse {
    let host = cpal::default_host();
    let default_in_name = host.default_input_device().and_then(|d| d.name().ok());
    let default_out_name = host.default_output_device().and_then(|d| d.name().ok());

    let mut inputs = Vec::new();
    if let Ok(devs) = host.input_devices() {
        for dev in devs {
            if let Ok(name) = dev.name() {
                let cfg = dev.default_input_config().ok();
                inputs.push(AudioDeviceInfo {
                    is_default: default_in_name.as_deref() == Some(name.as_str()),
                    sample_rate: cfg.as_ref().map(|c| c.sample_rate().0).unwrap_or(48000),
                    channels: cfg.as_ref().map(|c| c.channels()).unwrap_or(1),
                    name,
                });
            }
        }
    }

    let mut outputs = Vec::new();
    if let Ok(devs) = host.output_devices() {
        for dev in devs {
            if let Ok(name) = dev.name() {
                let cfg = dev.default_output_config().ok();
                outputs.push(AudioDeviceInfo {
                    is_default: default_out_name.as_deref() == Some(name.as_str()),
                    sample_rate: cfg.as_ref().map(|c| c.sample_rate().0).unwrap_or(48000),
                    channels: cfg.as_ref().map(|c| c.channels()).unwrap_or(2),
                    name,
                });
            }
        }
    }

    AudioDevicesResponse { inputs, outputs }
}

/// Names of the input and output devices `start_streams` would pick right now: the user's choice if it
/// is connected, otherwise the system default.
#[cfg(target_os = "macos")]
pub fn resolved_device_names(
    cfg: &crate::state::BridgeConfig,
) -> (Option<String>, Option<String>) {
    let host = cpal::default_host();
    let input = cfg
        .audio_input_device
        .clone()
        .filter(|w| {
            host.input_devices()
                .is_ok_and(|mut l| l.any(|d| d.name().ok().as_ref() == Some(w)))
        })
        .or_else(|| host.default_input_device().and_then(|d| d.name().ok()));
    let output = cfg
        .audio_output_device
        .clone()
        .filter(|w| {
            host.output_devices()
                .is_ok_and(|mut l| l.any(|d| d.name().ok().as_ref() == Some(w)))
        })
        .or_else(|| host.default_output_device().and_then(|d| d.name().ok()));
    (input, output)
}

/// Plays synthesized 16 kHz mono PCM16 audio out of a specific named PC output speaker
/// (for example, Laptop Built-in Speakers sitting next to an unrooted phone's microphone while
/// the user wears headphones). Resamples linearly to the chosen device's native sample rate & channels.
pub fn play_pcm16_16k_on_output_device(
    device_name: &str,
    samples_16k: &[i16],
    active_flag: &std::sync::atomic::AtomicBool,
) -> Result<(), String> {
    if samples_16k.is_empty() {
        return Err("No audio samples to play".to_string());
    }
    let host = cpal::default_host();
    let device = if device_name == "__default__" || device_name.trim().is_empty() {
        host.default_output_device()
            .ok_or_else(|| "No default PC output speaker available".to_string())?
    } else {
        host.output_devices()
            .map_err(|e| format!("Failed listing audio outputs: {}", e))?
            .find(|d| d.name().ok().as_deref() == Some(device_name))
            .ok_or_else(|| format!("Selected speaker '{}' not found", device_name))?
    };

    let supported = device
        .default_output_config()
        .map_err(|e| format!("Output config unavailable: {}", e))?;
    let dst_rate = supported.sample_rate().0.max(8000);
    let channels = supported.channels().max(1) as usize;
    let sample_format = supported.sample_format();
    let cfg: StreamConfig = supported.into();

    // Linearly resample 16 kHz mono i16 -> dst_rate mono f32
    let ratio = dst_rate as f64 / TARGET_AUDIO_SAMPLE_RATE as f64;
    let total_frames = ((samples_16k.len() as f64) * ratio).ceil() as usize;
    let mut mono_out = Vec::with_capacity(total_frames + (dst_rate as usize / 8));
    for i in 0..total_frames {
        let src_pos = i as f64 / ratio;
        let idx = (src_pos.floor() as usize).min(samples_16k.len() - 1);
        let next = (idx + 1).min(samples_16k.len() - 1);
        let frac = (src_pos - idx as f64) as f32;
        let s0 = samples_16k[idx] as f32 / 32768.0;
        let s1 = samples_16k[next] as f32 / 32768.0;
        mono_out.push((s0 + (s1 - s0) * frac).clamp(-0.98, 0.98));
    }
    // 120 ms silent tail so hardware buffer flushes cleanly before stream closes
    mono_out.resize(mono_out.len() + (dst_rate as usize / 8), 0.0);

    let buf = Arc::new(mono_out);
    let cursor = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let buf_cb = buf.clone();
    let cur_cb = cursor.clone();

    let err_fn = |err| {
        eprintln!("Pointer speaker playback error: {}", err);
    };

    let stream = match sample_format {
        SampleFormat::F32 => device
            .build_output_stream(
                &cfg,
                move |data: &mut [f32], _| {
                    let mut pos = cur_cb.load(Ordering::Relaxed);
                    for frame in data.chunks_mut(channels) {
                        let s = if pos < buf_cb.len() {
                            let v = buf_cb[pos];
                            pos += 1;
                            v
                        } else {
                            0.0
                        };
                        for ch in frame.iter_mut() {
                            *ch = s;
                        }
                    }
                    cur_cb.store(pos, Ordering::Relaxed);
                },
                err_fn,
                None,
            )
            .map_err(|e| format!("Failed opening speaker F32 stream: {}", e))?,
        SampleFormat::I16 => device
            .build_output_stream(
                &cfg,
                move |data: &mut [i16], _| {
                    let mut pos = cur_cb.load(Ordering::Relaxed);
                    for frame in data.chunks_mut(channels) {
                        let s = if pos < buf_cb.len() {
                            let v = (buf_cb[pos] * 32767.0) as i16;
                            pos += 1;
                            v
                        } else {
                            0
                        };
                        for ch in frame.iter_mut() {
                            *ch = s;
                        }
                    }
                    cur_cb.store(pos, Ordering::Relaxed);
                },
                err_fn,
                None,
            )
            .map_err(|e| format!("Failed opening speaker I16 stream: {}", e))?,
        other => {
            return Err(format!(
                "Unsupported speaker sample format: {:?}",
                other
            ))
        }
    };

    stream
        .play()
        .map_err(|e| format!("Failed starting speaker playback: {}", e))?;

    let max_wait = std::time::Duration::from_secs_f64(
        (buf.len() as f64 / dst_rate as f64) + 1.5,
    );
    let started = std::time::Instant::now();
    while cursor.load(Ordering::Relaxed) < buf.len()
        && active_flag.load(Ordering::Relaxed)
        && started.elapsed() < max_wait
    {
        thread::sleep(std::time::Duration::from_millis(25));
    }

    drop(stream);
    Ok(())
}

/// Downmixes interleaved multi-channel f32 samples and resamples linearly to 16 kHz mono f32.
pub fn downsample_to_16k_mono(
    interleaved: &[f32],
    channels: usize,
    src_rate: u32,
    out: &mut Vec<f32>,
) {
    if channels == 0 || src_rate == 0 || interleaved.is_empty() {
        return;
    }
    let frame_count = interleaved.len() / channels;
    if frame_count == 0 {
        return;
    }

    let mut mono = Vec::with_capacity(frame_count);
    for frame in interleaved.chunks_exact(channels) {
        let sum: f32 = frame.iter().copied().sum();
        mono.push(sum / channels as f32);
    }

    if src_rate == TARGET_AUDIO_SAMPLE_RATE {
        out.extend_from_slice(&mono);
        return;
    }

    let ratio = src_rate as f64 / TARGET_AUDIO_SAMPLE_RATE as f64;
    let target_len = ((frame_count as f64) / ratio).floor() as usize;
    for i in 0..target_len {
        let pos = i as f64 * ratio;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        let s0 = mono[idx.min(frame_count - 1)];
        let s1 = mono[(idx + 1).min(frame_count - 1)];
        out.push(s0 + (s1 - s0) * frac);
    }
}

/// Computes root-mean-square amplitude in `0.0..=1.0`.
pub fn compute_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|s| s * s).sum();
    (sum_sq / samples.len() as f32).sqrt().min(1.0)
}

pub fn f32_to_pcm16_le(samples: &[f32], gain: f32) -> (Vec<u8>, Vec<i16>) {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    let mut ints = Vec::with_capacity(samples.len());
    for &s in samples {
        let scaled = (s * gain).clamp(-1.0, 1.0);
        let q = (scaled * i16::MAX as f32) as i16;
        ints.push(q);
        bytes.extend_from_slice(&q.to_le_bytes());
    }
    (bytes, ints)
}

fn start_streams(
    state: &Arc<BridgeState>,
    active_input: &mut Option<Stream>,
    active_output: &mut Option<Stream>,
) {
    let host = cpal::default_host();
    let cfg = state.config.read().clone();

    // 1. PC Microphone -> Phone AI input stream
    let in_dev = cfg
        .audio_input_device
        .as_deref()
        .and_then(|wanted| {
            host.input_devices()
                .ok()?
                .find(|d| d.name().ok().as_deref() == Some(wanted))
        })
        .or_else(|| host.default_input_device());

    if let Some(dev) = in_dev {
        match dev.default_input_config() {
            Ok(supported) => {
                let sample_format = supported.sample_format();
                let stream_cfg: StreamConfig = supported.into();
                let channels = stream_cfg.channels as usize;
                let src_rate = stream_cfg.sample_rate.0;
                let dev_name = dev.name().unwrap_or_else(|_| "Default Mic".into());

                match build_input_stream(&dev, &stream_cfg, sample_format, channels, src_rate, state.clone()) {
                    Ok(stream) => {
                        if let Err(e) = stream.play() {
                            state.push_log("warn", "audio", format!("Failed to start mic stream: {}", e));
                        } else {
                            state.push_log(
                                "info",
                                "audio",
                                format!("PC Mic active: {} ({} Hz, {} ch -> 16 kHz mono)", dev_name, src_rate, channels),
                            );
                            *active_input = Some(stream);
                        }
                    }
                    Err(e) => state.push_log("warn", "audio", format!("Mic stream error: {}", e)),
                }
            }
            Err(e) => state.push_log("warn", "audio", format!("No default mic config: {}", e)),
        }
    } else {
        state.push_log("warn", "audio", "No PC microphone detected");
    }

    // 2. Phone AI Voice -> PC Headset output stream
    let out_dev = cfg
        .audio_output_device
        .as_deref()
        .and_then(|wanted| {
            host.output_devices()
                .ok()?
                .find(|d| d.name().ok().as_deref() == Some(wanted))
        })
        .or_else(|| host.default_output_device());

    if let Some(dev) = out_dev {
        match dev.default_output_config() {
            Ok(supported) => {
                let sample_format = supported.sample_format();
                let stream_cfg: StreamConfig = supported.into();
                let channels = stream_cfg.channels as usize;
                let dst_rate = stream_cfg.sample_rate.0;
                let dev_name = dev.name().unwrap_or_else(|_| "Default Headset".into());

                match build_output_stream(&dev, &stream_cfg, sample_format, channels, dst_rate, state.clone()) {
                    Ok(stream) => {
                        if let Err(e) = stream.play() {
                            state.push_log("warn", "audio", format!("Failed to start headset output: {}", e));
                        } else {
                            state.push_log(
                                "info",
                                "audio",
                                format!("PC Headset output active: {} ({} Hz, {} ch)", dev_name, dst_rate, channels),
                            );
                            *active_output = Some(stream);
                        }
                    }
                    Err(e) => state.push_log("warn", "audio", format!("Headset stream error: {}", e)),
                }
            }
            Err(e) => state.push_log("warn", "audio", format!("No default headset config: {}", e)),
        }
    } else {
        state.push_log("warn", "audio", "No PC audio output device detected");
    }
}

fn process_mic_f32(
    interleaved: &[f32],
    channels: usize,
    src_rate: u32,
    pending_16k: &mut Vec<f32>,
    gate: &mut AdaptiveNoiseGate,
    state: &BridgeState,
) {
    downsample_to_16k_mono(interleaved, channels, src_rate, pending_16k);
    while pending_16k.len() >= CHUNK_SAMPLES_16K {
        let chunk: Vec<f32> = pending_16k.drain(..CHUNK_SAMPLES_16K).collect();
        let rms = compute_rms(&chunk);
        state.set_mic_rms(rms);

        let (threshold, auto_gate, mic_enabled, mic_gain) = {
            let cfg = state.config.read();
            let allowed = cfg.mic_to_phone_enabled && !cfg.mic_muted
                && (!cfg.ptt_mode || cfg.ptt_pressed);
            (cfg.mic_noise_gate, cfg.auto_noise_gate, allowed, cfg.mic_gain)
        };
        let bt_guard = state.bt_echo_guard_active.load(Ordering::Relaxed);
        let cal_now = state.calibration_until_ms.load(Ordering::Relaxed) > now_ms();

        let (env_gain, is_open, effective_gate, calibrated_opt) = gate.step(
            rms,
            threshold,
            auto_gate,
            bt_guard,
            cal_now,
        );

        state.set_ambient_floor(gate.ambient_floor());
        state.set_effective_gate(effective_gate);
        state.gate_open.store(is_open, Ordering::Relaxed);

        if let Some(recommended) = calibrated_opt {
            state.config.write().mic_noise_gate = recommended;
            state.push_log(
                "info",
                "audio",
                format!(
                    "Noise gate calibrated to {} (ambient floor {})",
                    (recommended * 1000.0).round() as u32,
                    (gate.ambient_floor() * 1000.0).round() as u32
                ),
            );
        }

        let active = state.streaming_active.load(Ordering::Relaxed)
            && mic_enabled
            && !state.mic_injecting.load(Ordering::Relaxed)
            && !cal_now
            && is_open;

        if active {
            let (pcm_bytes, pcm_i16) = f32_to_pcm16_le(&chunk, mic_gain * env_gain);
            let ts = now_ms();
            let frame = Arc::new(encode_binary_frame(MSG_AUDIO_PC_MIC, ts, &pcm_bytes));
            let _ = state.pc_mic_tx.send(frame);
            let _ = state.direct_mic_tx.send(Arc::new(pcm_i16));
            state.audio_tx_packets.fetch_add(1, Ordering::Relaxed);
            state
                .audio_bytes_window
                .fetch_add(pcm_bytes.len() as u64, Ordering::Relaxed);
        }
    }
}

fn build_input_stream(
    dev: &cpal::Device,
    cfg: &StreamConfig,
    fmt: SampleFormat,
    channels: usize,
    src_rate: u32,
    state: Arc<BridgeState>,
) -> Result<Stream, String> {
    let err_state = state.clone();
    let err_fn = move |err| {
        err_state.push_log("warn", "audio", format!("Input audio callback error: {}", err));
    };

    let mut pending_16k = Vec::<f32>::with_capacity(CHUNK_SAMPLES_16K * 4);
    let mut gate = AdaptiveNoiseGate::new();

    match fmt {
        SampleFormat::F32 => dev
            .build_input_stream(
                cfg,
                move |data: &[f32], _| {
                    process_mic_f32(data, channels, src_rate, &mut pending_16k, &mut gate, &state);
                },
                err_fn,
                None,
            )
            .map_err(|e| e.to_string()),
        SampleFormat::I16 => dev
            .build_input_stream(
                cfg,
                move |data: &[i16], _| {
                    let f32_buf: Vec<f32> = data.iter().map(|&s| s as f32 / 32768.0).collect();
                    process_mic_f32(&f32_buf, channels, src_rate, &mut pending_16k, &mut gate, &state);
                },
                err_fn,
                None,
            )
            .map_err(|e| e.to_string()),
        SampleFormat::U16 => dev
            .build_input_stream(
                cfg,
                move |data: &[u16], _| {
                    let f32_buf: Vec<f32> = data
                        .iter()
                        .map(|&s| (s as f32 - 32768.0) / 32768.0)
                        .collect();
                    process_mic_f32(&f32_buf, channels, src_rate, &mut pending_16k, &mut gate, &state);
                },
                err_fn,
                None,
            )
            .map_err(|e| e.to_string()),
        other => Err(format!("Unsupported input sample format: {:?}", other)),
    }
}

fn fill_output_f32(
    out: &mut [f32],
    channels: usize,
    dst_rate: u32,
    phase: &mut f64,
    last_sample: &mut f32,
    next_sample: &mut f32,
    primed: &mut bool,
    state: &BridgeState,
) {
    let frames = out.len() / channels.max(1);
    let step = TARGET_AUDIO_SAMPLE_RATE as f64 / dst_rate.max(1) as f64;
    let (gain, enabled) = {
        let cfg = state.config.read();
        (cfg.output_gain, cfg.phone_to_pc_enabled)
    };

    let mut ring = state.phone_audio_ring.lock();
    if !*primed {
        if ring.len() >= JITTER_PREFILL_SAMPLES {
            *primed = true;
        }
    }

    let mut sum_sq = 0.0f32;
    for f in 0..frames {
        let mono_val = if !enabled || !*primed {
            *last_sample *= 0.92;
            *next_sample = 0.0;
            *last_sample
        } else {
            *phase += step;
            while *phase >= 1.0 {
                *phase -= 1.0;
                *last_sample = *next_sample;
                match ring.pop_front() {
                    Some(s) => *next_sample = s as f32 / 32768.0,
                    None => {
                        // Gentle decay instead of harsh discontinuity on jitter underrun
                        *next_sample = *last_sample * 0.85;
                        *primed = false;
                    }
                }
            }
            let interp = *last_sample + (*next_sample - *last_sample) * (*phase as f32);
            (interp * gain).clamp(-0.98, 0.98)
        };
        sum_sq += mono_val * mono_val;
        for ch in 0..channels {
            out[f * channels + ch] = mono_val;
        }
    }
    drop(ring);

    if frames > 0 {
        state.set_speaker_rms((sum_sq / frames as f32).sqrt().min(1.0));
    }
}

fn build_output_stream(
    dev: &cpal::Device,
    cfg: &StreamConfig,
    fmt: SampleFormat,
    channels: usize,
    dst_rate: u32,
    state: Arc<BridgeState>,
) -> Result<Stream, String> {
    let err_state = state.clone();
    let err_fn = move |err| {
        err_state.push_log("warn", "audio", format!("Output audio callback error: {}", err));
    };

    let mut phase = 0.0f64;
    let mut last_s = 0.0f32;
    let mut next_s = 0.0f32;
    let mut primed = false;

    match fmt {
        SampleFormat::F32 => dev
            .build_output_stream(
                cfg,
                move |data: &mut [f32], _| {
                    fill_output_f32(
                        data,
                        channels,
                        dst_rate,
                        &mut phase,
                        &mut last_s,
                        &mut next_s,
                        &mut primed,
                        &state,
                    );
                },
                err_fn,
                None,
            )
            .map_err(|e| e.to_string()),
        SampleFormat::I16 => dev
            .build_output_stream(
                cfg,
                move |data: &mut [i16], _| {
                    let mut tmp = vec![0.0f32; data.len()];
                    fill_output_f32(
                        &mut tmp,
                        channels,
                        dst_rate,
                        &mut phase,
                        &mut last_s,
                        &mut next_s,
                        &mut primed,
                        &state,
                    );
                    for (dst, src) in data.iter_mut().zip(tmp.iter()) {
                        *dst = (*src * 32767.0) as i16;
                    }
                },
                err_fn,
                None,
            )
            .map_err(|e| e.to_string()),
        other => Err(format!("Unsupported output sample format: {:?}", other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downsamples_48khz_stereo_to_16khz_mono() {
        let mut stereo = Vec::with_capacity(480 * 2);
        for i in 0..480 {
            let v = (i as f32 / 480.0) * 0.5;
            stereo.push(v);
            stereo.push(v);
        }
        let mut out = Vec::new();
        downsample_to_16k_mono(&stereo, 2, 48_000, &mut out);
        assert_eq!(out.len(), 160);
        assert!(compute_rms(&out) > 0.1);
    }

    #[test]
    fn pcm16_clamps_without_overflow() {
        let (bytes, ints) = f32_to_pcm16_le(&[2.5, -2.5, 0.0], 1.0);
        assert_eq!(bytes.len(), 6);
        assert_eq!(ints[0], i16::MAX);
        assert_eq!(ints[1], -i16::MAX);
        assert_eq!(ints[2], 0);
    }

    #[test]
    fn adaptive_gate_holds_speech_and_enforces_bt_floor() {
        let mut gate = AdaptiveNoiseGate::new();
        // Low ambient noise stays closed under BT guard (floor >= 0.12)
        let (g0, open0, eff0, _) = gate.step(0.05, 0.02, true, true, false);
        assert!(!open0);
        assert_eq!(g0, 0.0);
        assert!(eff0 >= 0.12);

        // Strong speech opens the gate
        let (g1, open1, _, _) = gate.step(0.22, 0.12, true, true, false);
        assert!(open1);
        assert_eq!(g1, 1.0);

        // Brief syllable dip stays cleanly open during 280ms hold window
        let (g2, open2, _, _) = gate.step(0.02, 0.12, true, true, false);
        assert!(open2);
        assert_eq!(g2, 1.0);
    }

    #[test]
    fn gate_calibration_computes_safe_threshold_above_ambient() {
        let mut gate = AdaptiveNoiseGate::new();
        for _ in 0..20 {
            let (_, _, _, cal) = gate.step(0.04, 0.12, true, false, true);
            assert!(cal.is_none());
        }
        let (_, _, _, cal) = gate.step(0.04, 0.12, true, false, false);
        let recommended = cal.expect("calibration should emit recommended gate");
        assert!(recommended > 0.09 && recommended < 0.15);
    }
}
