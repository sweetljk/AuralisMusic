//! The selected render endpoint can change independently of the track.
//! Build and retire WASAPI streams away from the audio callback and the UI.
use super::{Shared, WasapiDevice, WasapiHost, FFT};
use anyhow::{bail, Context, Result};
use cpal::{
    platform::WasapiStream,
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, SampleFormat, SizedSample, StreamConfig,
};
use crossbeam_channel::{Receiver, Sender};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    Foundation::{EventRegistrationToken, TypedEventHandler},
    Media::Devices::MediaDevice,
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

// This guard stays on the output thread. Never enumerate or release devices
// inside the Windows event callback. Just signal a fresh lookup.
struct Notifications(Option<EventRegistrationToken>);
impl Notifications {
    fn listen(tx: Sender<()>) -> Option<Self> {
        // SAFETY: Fresh worker thread, paired with RoUninitialize in Drop.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok()?;
        let token =
            MediaDevice::DefaultAudioRenderDeviceChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx.try_send(());
                Ok(())
            }))
            .ok();
        Some(Self(token))
    }
}
impl Drop for Notifications {
    fn drop(&mut self) {
        if let Some(token) = self.0 {
            let _ = MediaDevice::RemoveDefaultAudioRenderDeviceChanged(token);
        }
        // SAFETY: Only created after a successful RoInitialize on this thread.
        unsafe { RoUninitialize() }
    }
}

struct Endpoint {
    device: WasapiDevice,
    failed: Arc<AtomicBool>,
    rate: u32,
    _stream: WasapiStream,
}
impl Endpoint {
    fn open(device: WasapiDevice, shared: &Arc<Shared>, id: u64) -> Result<Self> {
        let supported = device
            .default_output_config()
            .context("无法取得声音输出格式")?;
        let config = supported.config();
        let failed = Arc::new(AtomicBool::new(false));
        let (ready, first_buffer) = crossbeam_channel::bounded(1);
        macro_rules! stream {
            ($t:ty) => {
                device_stream::<$t>(&device, &config, shared.clone(), id, failed.clone(), ready)
            };
        }
        let stream = match supported.sample_format() {
            SampleFormat::F32 => stream!(f32),
            SampleFormat::I16 => stream!(i16),
            SampleFormat::U16 => stream!(u16),
            SampleFormat::I32 => stream!(i32),
            SampleFormat::F64 => stream!(f64),
            _ => bail!("输出格式不受支持，请切换播放设备"),
        }
        .context("无法打开声音输出设备")?;
        stream.play().context("音频设备启动失败")?;
        // CPAL queues Play asynchronously. On a handoff, confirm that Windows
        // is actually requesting data before moving the cursor to the new sink.
        // Only the output worker waits; initial playback keeps its fast path.
        if id != 1 {
            first_buffer
                .recv_timeout(Duration::from_millis(1500))
                .context("音频设备未就绪")?;
            if failed.load(Ordering::Acquire) {
                bail!("音频设备不可用");
            }
        }
        Ok(Self {
            device,
            failed,
            rate: config.sample_rate.0,
            _stream: stream,
        })
    }
}
fn named(host: &WasapiHost, name: &str) -> Option<WasapiDevice> {
    host.output_devices()
        .ok()?
        .find(|d| d.name().is_ok_and(|n| n == name))
}

pub(super) fn start(
    shared: Arc<Shared>,
    changes: Receiver<()>,
    default: impl Fn(&WasapiHost) -> Option<WasapiDevice> + Send + 'static,
) -> Result<()> {
    let host = WasapiHost::new()?;
    let mut selected = shared.inner.lock().requested.clone();
    // Keep the existing startup fallback for a saved device missing at launch.
    let first = if selected.is_empty() {
        default(&host)
    } else {
        named(&host, &selected).or_else(|| default(&host))
    }
    .context("未找到声音输出设备")?;
    let first = Endpoint::open(first, &shared, 1)?;
    shared.inner.lock().activate(1, first.rate);
    thread::Builder::new()
        .name("AuralisMusic-output".into())
        .spawn(move || {
            let listener = Notifications::listen(shared.route_changed.clone());
            // A periodic check also covers dropped notifications and audio service restarts.
            let check = if listener.as_ref().is_some_and(|n| n.0.is_some()) {
                Duration::from_secs(1)
            } else {
                Duration::from_millis(400)
            };
            let mut active = Some(first);
            let mut id = 1;
            let mut unavailable = None;
            let mut notified = false;
            loop {
                let requested = {
                    let q = shared.inner.lock();
                    if q.stop {
                        break;
                    }
                    q.requested.clone()
                };
                if active
                    .as_ref()
                    .is_some_and(|a| a.failed.load(Ordering::Acquire))
                {
                    shared.inner.lock().stream_id = 0;
                    active = None;
                }
                if active.is_some() && !requested.is_empty() && requested == selected {
                    // Fixed outputs ignore changes to Windows' default.
                    if changes.recv().is_err() {
                        break;
                    }
                    continue;
                }
                let device = if requested.is_empty() {
                    default(&host)
                } else {
                    named(&host, &requested)
                };
                // WasapiDevice compares IMMDevice endpoint IDs, not friendly names.
                if active
                    .as_ref()
                    .zip(device.as_ref())
                    .is_some_and(|(a, d)| a.device == *d)
                {
                    selected = requested;
                } else {
                    id += 1;
                    let replacement = device.and_then(|d| Endpoint::open(d, &shared, id).ok());
                    // The default may have changed again while a slow device
                    // (e.g. Bluetooth) was opening. Never commit a stale target.
                    if requested.is_empty()
                        && replacement
                            .as_ref()
                            .is_some_and(|next| default(&host).as_ref() != Some(&next.device))
                    {
                        continue;
                    }
                    {
                        let mut q = shared.inner.lock();
                        if q.stop {
                            break;
                        }
                        if q.requested != requested {
                            continue;
                        }
                        if let Some(next) = &replacement {
                            q.activate(id, next.rate);
                            selected = requested;
                            unavailable = None;
                            notified = false;
                        } else {
                            // No endpoint during a hand-off. Keep the current track
                            // and pause consumption instead of advancing the playlist.
                            q.stream_id = 0;
                            let since = unavailable.get_or_insert_with(Instant::now);
                            if !notified && since.elapsed() >= Duration::from_secs(1) {
                                q.device_notice = Some(
                                    "音频输出暂不可用，正在重连，可在播放设置中切换设备".into(),
                                );
                                notified = true;
                            }
                        }
                    }
                    shared.wake.notify_one();
                    // CPAL joins its callback thread on drop. Never hold the PCM lock here.
                    active = replacement;
                }
                let wait = if active.is_none() {
                    // Discard a failed candidate's own error wake-up. Without
                    // this a driver rejecting Start could cause a tight loop.
                    let _ = changes.try_recv();
                    if shared.inner.lock().stop {
                        break;
                    }
                    Duration::from_millis(300)
                } else {
                    check
                };
                let _ = changes.recv_timeout(wait);
            }
        })?;
    Ok(())
}

fn device_stream<T: SizedSample + FromSample<f32>>(
    device: &WasapiDevice,
    config: &StreamConfig,
    state: Arc<Shared>,
    id: u64,
    failed: Arc<AtomicBool>,
    ready: Sender<()>,
) -> Result<WasapiStream> {
    let mut ready = Some(ready);
    let notify = state.route_changed.clone();
    let channels = config.channels as usize;
    let mut level = 0f32;
    let slew = 1. / (0.0075 * config.sample_rate.0 as f32);
    let stream = device.build_output_stream(
        config,
        move |buffer: &mut [T], _| {
            buffer.fill(T::from_sample(0.));
            if let Some(first) = ready.take() {
                let _ = first.try_send(());
            }
            let Some(mut q) = state.inner.try_lock() else {
                return;
            };
            if q.stream_id != id || q.stop || q.paused {
                level = 0.;
                return;
            }
            let target = q.volume * if q.normalize { q.gain } else { 1. };
            for frame in buffer.chunks_exact_mut(channels) {
                let Some(sample) = q.pcm.pop_front() else {
                    break;
                };
                level += (target - level).clamp(-slew, slew);
                let [l, r] = sample.v;
                let v = |x: f32| T::from_sample((x * level).clamp(-1., 1.));
                if channels == 1 {
                    frame[0] = v((l + r) * 0.5)
                } else {
                    frame[0] = v(l);
                    frame[1] = v(r)
                }
                q.pos = sample.ms;
                let n = q.index;
                q.wave[n] = (l + r) * 0.5;
                q.index = (n + 1) % FFT;
            }
            drop(q);
            state.wake.notify_one();
        },
        move |_| {
            // Errors belong to this stream only. A late callback from a
            // retired endpoint must never stop the new stream or the decoder.
            failed.store(true, Ordering::Release);
            let _ = notify.try_send(());
        },
        None,
    )?;
    Ok(stream)
}
