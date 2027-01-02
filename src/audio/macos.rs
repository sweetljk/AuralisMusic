//! CoreAudio HAL output. The audio unit is always tied to a specific device.
//! The control thread follows the default only while that option is selected.
use super::{render, Shared};
use anyhow::{ensure, Context, Result};
use coreaudio::audio_unit::{
    audio_format::LinearPcmFlags,
    macos_helpers as hal,
    render_callback::{self, data},
    AudioUnit, Element, IOType, SampleFormat, Scope, StreamFormat,
};
use crossbeam_channel::{Receiver, RecvTimeoutError};
use objc2_audio_toolbox::kAudioOutputUnitProperty_CurrentDevice;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

pub fn devices() -> Vec<String> {
    let mut names: Vec<_> = hal::get_audio_device_ids()
        .unwrap_or_default()
        .into_iter()
        .filter(|id| hal::get_audio_device_supports_scope(*id, Scope::Output).unwrap_or(false))
        .filter_map(|id| hal::get_device_name(id).ok())
        .filter(|name| !name.trim().is_empty())
        .collect();
    names.sort();
    names.dedup();
    names
}

fn resolve(name: &str) -> Option<u32> {
    if name.is_empty() {
        hal::get_default_device_id(false).filter(|id| *id != 0)
    } else {
        hal::get_device_id_from_name(name, false)
    }
}

struct Endpoint {
    device: u32,
    rate: u32,
    unit: AudioUnit,
    rendered: Arc<AtomicBool>,
    last_buffer: Instant,
}

impl Endpoint {
    fn open(device: u32, shared: &Arc<Shared>, id: u64) -> Result<Self> {
        // DefaultOutput would also migrate an explicitly pinned device when it
        // happens to be the current default. Use HALOutput for both paths.
        let mut unit = AudioUnit::new_uninitialized(IOType::HalOutput)?;
        unit.set_property(
            kAudioOutputUnitProperty_CurrentDevice,
            Scope::Global,
            Element::Output,
            Some(&device),
        )?;
        let hw = unit.stream_format(Scope::Output, Element::Output)?;
        ensure!(
            (8000.0..=768000.0).contains(&hw.sample_rate) && hw.channels > 0,
            "CoreAudio 输出格式暂不可用"
        );
        let rate = hw.sample_rate.round() as u32;
        // Set the client format only. Never change the hardware rate or take
        // exclusive access from other applications.
        unit.set_stream_format(
            StreamFormat {
                sample_rate: hw.sample_rate,
                sample_format: SampleFormat::F32,
                flags: LinearPcmFlags::IS_FLOAT | LinearPcmFlags::IS_PACKED,
                channels: hw.channels.min(2),
            },
            Scope::Input,
            Element::Output,
        )?;
        let rendered = Arc::new(AtomicBool::new(false));
        let pulse = rendered.clone();
        let state = shared.clone();
        let mut level = 0.0;
        let slew = 1. / (0.0075 * rate as f32);
        type Args = render_callback::Args<data::Interleaved<f32>>;
        unit.set_render_callback(move |args: Args| {
            pulse.store(true, Ordering::Relaxed);
            render(
                &state,
                id,
                &mut level,
                args.data.channels,
                slew,
                args.data.buffer,
            );
            Ok(())
        })?;
        unit.initialize()?;
        unit.start()?;
        Ok(Self {
            device,
            rate,
            unit,
            rendered,
            last_buffer: Instant::now(),
        })
    }

    fn healthy(&mut self) -> bool {
        if self.rendered.swap(false, Ordering::Relaxed) {
            self.last_buffer = Instant::now();
        }
        // The same device ID can acquire a new sample rate, for example
        // after a Bluetooth headset switches profiles.
        self.last_buffer.elapsed() < Duration::from_secs(2)
            && self
                .unit
                .stream_format(Scope::Output, Element::Output)
                .is_ok_and(|hw| hw.sample_rate.round() as u32 == self.rate)
    }
}

pub(super) fn start(shared: Arc<Shared>, changes: Receiver<()>) -> Result<()> {
    let saved = shared.inner.lock().requested.clone();
    let mut route = super::macos_route::Route::new(saved.clone());
    let device = route
        .resolve(&saved, resolve)
        .context("未找到声音输出设备")?;
    let first = Endpoint::open(device, &shared, 1)?;
    shared.inner.lock().activate(1, first.rate);
    thread::Builder::new()
        .name("AuralisMusic-CoreAudio".into())
        .spawn(move || {
            let mut active = Some(first);
            let mut id = 1;
            let mut unavailable = None;
            let mut notified = false;
            loop {
                if let Err(RecvTimeoutError::Disconnected) =
                    changes.recv_timeout(Duration::from_millis(400))
                {
                    break;
                }
                let requested = {
                    let q = shared.inner.lock();
                    if q.stop {
                        break;
                    }
                    q.requested.clone()
                };
                let desired = route.resolve(&requested, resolve);
                if active
                    .as_mut()
                    .is_some_and(|stream| Some(stream.device) == desired && stream.healthy())
                {
                    continue;
                }
                id += 1;
                let next = desired.and_then(|device| Endpoint::open(device, &shared, id).ok());
                {
                    let mut q = shared.inner.lock();
                    if q.stop {
                        break;
                    }
                    if q.requested != requested {
                        continue;
                    }
                    if let Some(stream) = &next {
                        q.activate(id, stream.rate);
                        unavailable = None;
                        notified = false;
                    } else {
                        q.stream_id = 0;
                        let since = unavailable.get_or_insert_with(Instant::now);
                        if !notified && since.elapsed() >= Duration::from_secs(1) {
                            q.device_notice =
                                Some("音频输出暂不可用，正在重连，可在播放设置中切换设备".into());
                            notified = true;
                        }
                    }
                }
                shared.wake.notify_one();
                // AudioUnit stops and joins the render callback on drop.
                // Retire it after unlocking the queue.
                active = next;
            }
        })?;
    Ok(())
}
