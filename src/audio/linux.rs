//! One worker owns the PulseAudio connection, streams and routing events.
//! PipeWire exposes the same protocol through pipewire-pulse. If neither
//! daemon is available, use the machine's ALSA devices through CPAL.
use super::{render, Shared};
use anyhow::{bail, ensure, Context as _, Result};
use cpal::{
    platform::{AlsaDevice, AlsaHost, AlsaStream},
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat, StreamConfig,
};
use crossbeam_channel::Receiver;
use libpulse_binding as pulse;
use pulse::{
    callbacks::ListResult,
    context::{subscribe::InterestMaskSet, Context, State},
    mainloop::standard::Mainloop,
    stream::{self, Stream},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const RATE: u32 = 48_000;
const BLOCK: usize = 480 * 2;
const WAIT: Duration = Duration::from_millis(750);

struct Sink {
    name: String,
    label: String,
}

#[derive(Default)]
struct Devices {
    default: String,
    sinks: Vec<Sink>,
}

impl Devices {
    fn label_duplicates(&mut self) {
        let mut labels = std::collections::HashMap::new();
        for s in &self.sinks {
            *labels.entry(s.label.clone()).or_insert(0) += 1;
        }
        for s in &mut self.sinks {
            if labels[&s.label] > 1 {
                s.label = format!("{} ({})", s.label, s.name);
            }
        }
    }

    fn select(&self, requested: &str) -> Option<&str> {
        if !requested.is_empty() {
            return self
                .sinks
                .iter()
                .find(|s| s.label == requested)
                .map(|s| s.name.as_str());
        }
        self.sinks
            .iter()
            .find(|s| s.name == self.default)
            .or_else(|| self.sinks.first())
            .map(|s| s.name.as_str())
    }
}

struct Server {
    context: Context,
    mainloop: Mainloop,
    dirty: Rc<Cell<bool>>,
}
impl Server {
    fn connect() -> Result<Self> {
        let mainloop = Mainloop::new().context("无法初始化 PulseAudio")?;
        let mut context = Context::new(&mainloop, crate::APP_NAME).context("无法创建音频连接")?;
        context.connect(None, pulse::context::FlagSet::NOAUTOSPAWN, None)?;
        let dirty = Rc::new(Cell::new(true));
        let mut server = Self {
            context,
            mainloop,
            dirty: dirty.clone(),
        };
        server.wait(|ctx| ctx.get_state() == State::Ready)?;
        server
            .context
            .set_subscribe_callback(Some(Box::new(move |_, _, _| dirty.set(true))));
        server
            .context
            .subscribe(InterestMaskSet::SERVER | InterestMaskSet::SINK, |_| {});
        Ok(server)
    }

    fn pump(&mut self) -> Result<()> {
        ensure!(
            self.mainloop.iterate(false).is_success()
                && !matches!(self.context.get_state(), State::Failed | State::Terminated),
            "音频服务连接中断"
        );
        Ok(())
    }
    fn wait(&mut self, done: impl Fn(&Context) -> bool) -> Result<()> {
        let start = Instant::now();
        while !done(&self.context) {
            ensure!(start.elapsed() < WAIT, "音频服务响应超时");
            self.pump()?;
            if !done(&self.context) {
                thread::sleep(Duration::from_millis(1));
            }
        }
        Ok(())
    }

    fn devices(&mut self) -> Result<Devices> {
        self.dirty.set(false);
        let result = Rc::new(RefCell::new(Devices::default()));
        let sink_info = result.clone();
        let server_info = result.clone();
        let op = self.context.introspect().get_server_info(move |server| {
            server_info.borrow_mut().default = server
                .default_sink_name
                .as_deref()
                .unwrap_or_default()
                .into();
        });
        let list = self.context.introspect().get_sink_info_list(move |entry| {
            if let ListResult::Item(s) = entry {
                if let Some(name) = s.name.as_deref() {
                    sink_info.borrow_mut().sinks.push(Sink {
                        name: name.into(),
                        label: s
                            .description
                            .as_deref()
                            .filter(|v| !v.is_empty())
                            .unwrap_or(name)
                            .into(),
                    })
                }
            }
        });
        self.wait(|_| {
            op.get_state() != pulse::operation::State::Running
                && list.get_state() != pulse::operation::State::Running
        })?;
        let mut devices = result.take();
        devices.label_duplicates();
        Ok(devices)
    }

    fn open(&mut self, name: &str) -> Result<Stream> {
        let spec = pulse::sample::Spec {
            format: pulse::sample::Format::F32le,
            channels: 2,
            rate: RATE,
        };
        let attrs = pulse::def::BufferAttr {
            maxlength: u32::MAX,
            tlength: (BLOCK * 4 * 6) as u32,
            prebuf: u32::MAX,
            minreq: (BLOCK * 4) as u32,
            fragsize: u32::MAX,
        };
        let mut stream =
            Stream::new(&mut self.context, "Music", &spec, None).context("无法创建音频流")?;
        // Select the sink explicitly so the server's remembered per-app routing
        // cannot silently override the user's choice of the system default.
        stream.connect_playback(
            Some(name),
            Some(&attrs),
            stream::FlagSet::ADJUST_LATENCY | stream::FlagSet::DONT_MOVE,
            None,
            None,
        )?;
        self.wait(|_| stream.get_state() != stream::State::Creating)?;
        ensure!(
            stream.get_state() == stream::State::Ready,
            "无法打开声音输出设备"
        );
        Ok(stream)
    }
}

pub fn devices() -> Vec<String> {
    if let Ok(list) = Server::connect().and_then(|mut s| s.devices()) {
        return list.sinks.into_iter().map(|s| s.label).collect();
    }
    cpal::default_host()
        .output_devices()
        .into_iter()
        .flatten()
        .filter_map(|d| d.name().ok())
        .filter(|n| !matches!(n.as_str(), "null" | "default"))
        .collect()
}

struct Playback {
    stream: Stream,
    server: Server,
    name: String,
    level: f32,
    last_check: Instant,
    startup_fallback: bool,
}
impl Playback {
    fn new(mut server: Server, requested: &str, initial: bool) -> Result<Self> {
        let devices = server.devices()?;
        // Match Windows' startup fallback for a stale saved preference. During
        // playback, keep a fixed route silent if that device goes away.
        let name = devices
            .select(requested)
            .or_else(|| if initial { devices.select("") } else { None })
            .context("未找到声音输出设备")?;
        let stream = server.open(name)?;
        Ok(Self {
            server,
            stream,
            name: name.to_string(),
            level: 0.,
            last_check: Instant::now(),
            startup_fallback: devices.select(requested).is_none(),
        })
    }

    fn tick(&mut self, shared: &Shared, id: u64, requested: &str) -> Result<Duration> {
        self.server.pump()?;
        ensure!(
            self.stream.get_state() == stream::State::Ready,
            "声音输出设备断开"
        );
        if self.server.dirty.get() || self.last_check.elapsed() > Duration::from_secs(4) {
            self.last_check = Instant::now();
            let devices = self.server.devices()?;
            self.startup_fallback &= devices.select(requested).is_none();
            let name = devices
                .select(if self.startup_fallback { "" } else { requested })
                .context("未找到声音输出设备")?;
            if name != self.name {
                self.stream = self.server.open(name)?;
                self.name = name.to_owned();
                self.level = 0.;
            }
        }
        let paused = shared.inner.lock().paused;
        if paused != self.stream.is_corked()? {
            if paused {
                self.stream.cork(None);
                self.stream.flush(None);
                self.level = 0.;
            } else {
                self.stream.uncork(None);
            }
        }
        if paused {
            return Ok(Duration::from_millis(80));
        }
        // Drivers can negotiate a buffer smaller than the requested block.
        // Fill the last partial block too, respecting stereo frame alignment.
        let available = self.stream.writable_size().context("音频流不可写")?;
        let mut left = (available / 8 * 2).min(BLOCK * 6);
        while left > 0 {
            let count = left.min(BLOCK);
            left -= count;
            let mut samples = [0f32; BLOCK];
            render(
                shared,
                id,
                &mut self.level,
                2,
                1. / (RATE as f32 * 0.0075),
                &mut samples[..count],
            );
            let mut bytes = [0u8; BLOCK * 4];
            for (out, sample) in bytes
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(&samples[..count])
            {
                out.copy_from_slice(&sample.to_le_bytes());
            }
            self.stream
                .write_copy(&bytes[..count * 4], 0, stream::SeekMode::Relative)?;
        }
        Ok(Duration::from_millis(4))
    }
}

fn alsa_stream<T: cpal::SizedSample + cpal::FromSample<f32>>(
    device: &AlsaDevice,
    config: &StreamConfig,
    shared: Arc<Shared>,
    id: u64,
) -> Result<AlsaStream> {
    let channels = usize::from(config.channels);
    let slew = 1. / (config.sample_rate.0 as f32 * 0.0075);
    let mut level = 0.;
    let errors = shared.clone();
    let stream = device.build_output_stream(
        config,
        move |buffer: &mut [T], _| render(&shared, id, &mut level, channels, slew, buffer),
        move |_| {
            let mut q = errors.inner.lock();
            if q.stream_id == id {
                q.stream_id = 0;
                let _ = errors.route_changed.try_send(());
            }
        },
        None,
    )?;
    stream.play()?;
    Ok(stream)
}
fn alsa(shared: &Arc<Shared>, id: u64, requested: &str) -> Result<(AlsaStream, u32)> {
    let host = AlsaHost::new()?;
    let device = if requested.is_empty() {
        None
    } else {
        host.output_devices()?
            .find(|d| d.name().is_ok_and(|n| n == requested))
    }
    .or_else(|| host.default_output_device())
    .context("未找到声音输出设备")?;
    let supported = device.default_output_config()?;
    let config = supported.config();
    macro_rules! open {
        ($t:ty) => {
            alsa_stream::<$t>(&device, &config, shared.clone(), id)?
        };
    }
    let stream = match supported.sample_format() {
        SampleFormat::F32 => open!(f32),
        SampleFormat::I16 => open!(i16),
        SampleFormat::U16 => open!(u16),
        SampleFormat::I32 => open!(i32),
        SampleFormat::F64 => open!(f64),
        _ => bail!("输出格式不受支持，请切换播放设备"),
    };
    Ok((stream, config.sample_rate.0))
}

enum Endpoint {
    Pulse(Box<Playback>),
    Alsa { _stream: AlsaStream },
}
fn open(
    shared: &Arc<Shared>,
    id: u64,
    requested: &str,
    require_server: bool,
) -> Result<(Endpoint, u32)> {
    match Server::connect() {
        Ok(server) => Ok((
            Endpoint::Pulse(Box::new(Playback::new(server, requested, id == 1)?)),
            RATE,
        )),
        Err(e) if require_server => Err(e),
        Err(_) => {
            let (stream, rate) = alsa(shared, id, requested)?;
            Ok((Endpoint::Alsa { _stream: stream }, rate))
        }
    }
}

pub(super) fn start(shared: Arc<Shared>, changes: Receiver<()>) -> Result<()> {
    let (ready, first) = crossbeam_channel::bounded(1);
    thread::Builder::new()
        .name("AuralisMusic-output".into())
        .spawn(move || {
            let mut active = None;
            let mut selected = String::new();
            let mut require_server = false;
            let mut id = 0;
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
                if active.is_none() || requested != selected || shared.inner.lock().stream_id == 0 {
                    id += 1;
                    let result = open(&shared, id, &requested, require_server);
                    if id == 1 && result.is_err() {
                        let _ = ready.send(result.map(|_| ()));
                        break;
                    }
                    let mut q = shared.inner.lock();
                    if q.stop {
                        break;
                    }
                    if let Ok((endpoint, rate)) = result {
                        require_server = matches!(endpoint, Endpoint::Pulse(_));
                        q.activate(id, rate);
                        drop(q);
                        shared.wake.notify_one();
                        active = Some(endpoint);
                        selected = requested;
                        unavailable = None;
                        notified = false;
                        if id == 1 {
                            let _ = ready.send(Ok(()));
                        }
                    } else {
                        q.stream_id = 0;
                        let since = unavailable.get_or_insert_with(Instant::now);
                        if !notified && since.elapsed() >= Duration::from_secs(1) {
                            q.device_notice =
                                Some("音频输出暂不可用，正在重连，可在播放设置中切换设备".into());
                            notified = true;
                        }
                        drop(q);
                        active = None;
                        let _ = changes.recv_timeout(Duration::from_millis(400));
                        continue;
                    }
                }
                if let Some(Endpoint::Pulse(p)) = &mut active {
                    let wait = p.tick(&shared, id, &selected).unwrap_or_else(|_| {
                        shared.inner.lock().stream_id = 0;
                        Duration::from_millis(200)
                    });
                    if shared.inner.lock().stream_id == 0 {
                        active = None;
                    }
                    let _ = changes.recv_timeout(wait);
                } else if changes.recv().is_err() {
                    break;
                }
            }
        })?;
    first
        .recv_timeout(Duration::from_secs(4))
        .context("声音输出设备启动超时")?
}
