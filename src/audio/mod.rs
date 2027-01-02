//! WASAPI on Windows, CoreAudio on macOS, PulseAudio/PipeWire or ALSA on Linux.
//! The device callback reads a short pre-rendered queue;
//! network access, disk reads, resampling and filters run on other threads.
mod decode;
mod dsp;
#[cfg(any(target_os = "macos", test))]
mod macos_route;
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
mod output;
pub use decode::{inspect, prepare, supported, Prepared, EXTENSIONS};
pub use dsp::{preamp_db, LABELS};
#[cfg(unix)]
pub use output::devices;

use crate::model::{Settings, Tune};
use anyhow::Result;
#[cfg(windows)]
use cpal::{
    platform::{WasapiDevice, WasapiHost},
    traits::{DeviceTrait, HostTrait},
};
use dsp::Dsp;
use parking_lot::{Condvar, Mutex};
use rustfft::{num_complex::Complex32, Fft, FftPlanner};
use std::{collections::VecDeque, sync::Arc, thread, time::Duration};

type Frame = [f32; 2];
const FFT: usize = 2048;
pub const BANDS: usize = 32;
#[cfg(windows)]
pub fn devices() -> Vec<String> {
    cpal::default_host()
        .output_devices()
        .into_iter()
        .flatten()
        .filter_map(|d| d.name().ok())
        .collect()
}
#[derive(Clone, Copy)]
struct Sample {
    v: Frame,
    ms: u64,
}
struct Queue {
    pcm: VecDeque<Sample>,
    pos: u64,
    seek: Option<u64>,
    paused: bool,
    eof: bool,
    // A push-based output can still have the end of the track in its server
    // buffer when the decoder queue is empty.
    buffered: bool,
    #[cfg(target_os = "linux")]
    flush: bool,
    stop: bool,
    err: Option<String>,
    // The decoder and the song outlive any individual output stream.
    requested: String,
    stream_id: u64,
    rate: u32,
    device_notice: Option<String>,
    volume: f32,
    normalize: bool,
    gain: f32,
    tune: Tune,
    wave: [f32; FFT],
    index: usize,
}
impl Queue {
    fn new(prefs: &Settings, tune: &Tune, gain: f32, pos: u64, paused: bool) -> Self {
        Self {
            pcm: VecDeque::new(),
            requested: prefs.device_name.clone(),
            stream_id: 0,
            rate: 0,
            device_notice: None,
            pos,
            seek: (pos > 0).then_some(pos),
            paused,
            eof: false,
            buffered: false,
            #[cfg(target_os = "linux")]
            flush: false,
            stop: false,
            err: None,
            volume: prefs.volume,
            normalize: prefs.normalize,
            gain,
            tune: tune.clone(),
            wave: [0.; FFT],
            index: 0,
        }
    }
    fn activate(&mut self, id: u64, rate: u32) {
        // Queued samples are already in the previous endpoint's format.
        // Preserve them at equal rates; otherwise re-render from the playback
        // cursor (a pending user seek takes priority over buffered audio).
        if self.rate != 0 && self.rate != rate && (!self.eof || !self.pcm.is_empty()) {
            self.reset(self.seek.unwrap_or(self.pos));
        }
        self.rate = rate;
        self.stream_id = id;
        self.buffered = false;
        self.device_notice = None;
    }
    fn reset(&mut self, pos: u64) {
        self.seek = Some(pos);
        self.pos = pos;
        self.eof = false;
        self.buffered = false;
        #[cfg(target_os = "linux")]
        {
            self.flush = true;
        }
        self.pcm.clear();
        self.index = 0;
        self.wave.fill(0.);
    }
}
struct Shared {
    inner: Mutex<Queue>,
    wake: Condvar,
    // A single wake-up is enough for a burst of device changes.
    route_changed: crossbeam_channel::Sender<()>,
}
// Device callbacks always have to return a complete buffer. The PulseAudio
// worker can instead submit only the frames available in the decoder queue.
fn render<T: dasp_sample::Sample + dasp_sample::FromSample<f32>>(
    state: &Shared,
    id: u64,
    level: &mut f32,
    channels: usize,
    slew: f32,
    buffer: &mut [T],
) {
    buffer.fill(T::from_sample(0.));
    #[cfg(windows)]
    let guard = state.inner.try_lock();
    #[cfg(unix)]
    let guard = state.inner.try_lock_for(Duration::from_millis(1));
    let Some(mut q) = guard else {
        return;
    };
    mix_frames(&mut q, id, level, channels, slew, buffer);
    drop(q);
    state.wake.notify_one();
}

fn mix_frames<T: dasp_sample::Sample + dasp_sample::FromSample<f32>>(
    q: &mut Queue,
    id: u64,
    level: &mut f32,
    channels: usize,
    slew: f32,
    buffer: &mut [T],
) {
    if q.stream_id != id || q.stop || q.paused {
        *level = 0.;
        return;
    }
    let target = q.volume * if q.normalize { q.gain } else { 1. };
    for frame in buffer.chunks_exact_mut(channels) {
        let Some(sample) = q.pcm.pop_front() else {
            break;
        };
        *level += (target - *level).clamp(-slew, slew);
        let [l, r] = sample.v;
        let v = |x: f32| T::from_sample((x * *level).clamp(-1., 1.));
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
}
fn produce(mut input: decode::Input, shared: &Shared) -> Result<()> {
    let rate = input.rate;
    let mut core = {
        let q = shared.inner.lock();
        Dsp::new(rate, q.rate, q.tune.clone(), 0.)
    };
    let mut block = vec![];
    loop {
        let (seek, tune, device) = {
            let mut q = shared.inner.lock();
            while !q.stop
                && (q.stream_id == 0
                    || (q.seek.is_none() && (q.pcm.len() >= q.rate as usize / 7 || q.eof)))
            {
                shared.wake.wait_for(&mut q, Duration::from_millis(120));
            }
            if q.stop {
                return Ok(());
            }
            (q.seek.take(), q.tune.clone(), q.rate)
        };
        if let Some(pos) = seek {
            let f = pos.saturating_mul(rate as u64) / 1000;
            input.seek(f)?;
            core = Dsp::new(rate, device, tune, f.max(input.base) as f64)
        } else {
            core.configure(tune)
        }
        let start = core.cursor;
        core.render(&mut input, &mut block)?;
        let step = core.step();
        let mut q = shared.inner.lock();
        if q.seek.is_some() || q.stop {
            continue;
        }
        if block.is_empty() {
            q.eof = true;
            continue;
        }
        q.pcm.extend(block.iter().enumerate().map(|(i, &v)| Sample {
            v,
            ms: ((start + i as f64 * step) * 1000. / rate as f64) as u64,
        }));
    }
}
struct Output {
    shared: Arc<Shared>,
}
impl Drop for Output {
    fn drop(&mut self) {
        self.shared.inner.lock().stop = true;
        self.shared.wake.notify_one();
        let _ = self.shared.route_changed.try_send(());
    }
}
pub struct Player {
    output: Option<Output>,
    fft: Arc<dyn Fft<f32>>,
    bins: Vec<Complex32>,
    scratch: Vec<Complex32>,
    bands: [f32; BANDS],
}
impl Player {
    pub fn new() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(FFT);
        Self {
            output: None,
            bins: vec![Complex32::default(); FFT],
            scratch: vec![Complex32::default(); fft.get_inplace_scratch_len()],
            fft,
            bands: [0.; BANDS],
        }
    }
    pub fn start(
        &mut self,
        track: Prepared,
        prefs: &Settings,
        tune: &Tune,
        pos: u64,
        paused: bool,
    ) -> Result<()> {
        self.start_on(
            track,
            prefs,
            tune,
            pos,
            paused,
            #[cfg(windows)]
            WasapiHost::default_output_device,
        )
    }
    fn start_on(
        &mut self,
        track: Prepared,
        prefs: &Settings,
        tune: &Tune,
        pos: u64,
        paused: bool,
        #[cfg(windows)] default_device: impl Fn(&WasapiHost) -> Option<WasapiDevice> + Send + 'static,
    ) -> Result<()> {
        self.stop();
        let (route_changed, changes) = crossbeam_channel::bounded(1);
        let shared = Arc::new(Shared {
            inner: Mutex::new(Queue::new(prefs, tune, track.gain, pos, paused)),
            wake: Condvar::new(),
            route_changed,
        });
        let output = Output {
            shared: shared.clone(),
        };
        output::start(
            shared.clone(),
            changes,
            #[cfg(windows)]
            default_device,
        )?;
        let worker = shared;
        thread::Builder::new()
            .name("AuralisMusic-audio".into())
            .spawn(move || {
                if let Err(err) = produce(track.input, &worker) {
                    worker.inner.lock().err = Some(err.to_string())
                }
            })?;
        self.output = Some(output);
        Ok(())
    }
    pub fn stop(&mut self) {
        self.output.take();
        self.bands.fill(0.)
    }
    pub fn active(&self) -> bool {
        self.output.is_some()
    }
    pub fn position(&self) -> u64 {
        self.output
            .as_ref()
            .map_or(0, |o| o.shared.inner.lock().pos)
    }
    pub fn ended(&self) -> bool {
        self.output.as_ref().is_some_and(|o| {
            let q = o.shared.inner.lock();
            q.eof && q.pcm.is_empty() && !q.paused && !q.buffered
        })
    }
    pub fn error(&mut self) -> Option<String> {
        self.output
            .as_ref()
            .and_then(|o| o.shared.inner.lock().err.take())
    }
    pub fn select_device(&self, requested: &str) {
        if let Some(o) = &self.output {
            o.shared.inner.lock().requested = requested.to_owned();
            let _ = o.shared.route_changed.try_send(());
        }
    }
    pub fn device_notice(&self) -> Option<String> {
        self.output
            .as_ref()?
            .shared
            .inner
            .lock()
            .device_notice
            .take()
    }
    pub fn pause(&self, pause: bool) {
        if let Some(o) = &self.output {
            o.shared.inner.lock().paused = pause;
            #[cfg(target_os = "linux")]
            let _ = o.shared.route_changed.try_send(());
        }
    }
    pub fn seek(&self, pos: u64) {
        if let Some(o) = &self.output {
            o.shared.inner.lock().reset(pos);
            o.shared.wake.notify_one();
            #[cfg(target_os = "linux")]
            let _ = o.shared.route_changed.try_send(());
        }
    }
    pub fn update(&self, volume: f32, normalize: bool, tune: &Tune) {
        if let Some(o) = &self.output {
            let mut q = o.shared.inner.lock();
            q.volume = volume.clamp(0., 1.);
            q.normalize = normalize;
            if q.tune != *tune {
                q.tune = tune.clone();
            }
        }
    }
    pub fn spectrum(&mut self) -> [f32; BANDS] {
        let Some(o) = &self.output else {
            return [0.; BANDS];
        };
        let (data, index, paused, rate) = {
            let q = o.shared.inner.lock();
            (q.wave, q.index, q.paused || q.stream_id == 0, q.rate)
        };
        if paused {
            self.bands.iter_mut().for_each(|x| *x *= 0.86);
            return self.bands;
        }
        for (i, val) in self.bins.iter_mut().enumerate() {
            let hann = 0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / (FFT - 1) as f32).cos();
            *val = Complex32::new(data[(index + i) % FFT] * hann, 0.);
        }
        self.fft
            .process_with_scratch(&mut self.bins, &mut self.scratch);
        let scale = FFT as f32 / rate as f32;
        let mut lo = (45. * scale).floor().max(1.) as usize;
        for (i, v) in self.bands.iter_mut().enumerate() {
            let hi = (45. * (14000f32 / 45.).powf((i + 1) as f32 / BANDS as f32) * scale).round()
                as usize;
            let hi = hi.max(lo + 1).min(FFT / 2);
            let peak = if hi > lo {
                self.bins[lo..hi]
                    .iter()
                    .map(|t| t.norm_sqr())
                    .fold(0., f32::max)
                    .sqrt()
            } else {
                0.
            };
            let target =
                ((20. * (peak / (FFT as f32 * 0.25) + 0.00001).log10() + 75.) / 62.).clamp(0., 1.);
            *v += (target - *v) * if target > *v { 0.65 } else { 0.16 };
            lo = hi;
        }
        self.bands
    }
}

#[cfg(test)]
mod tests {
    mod routing;
    use super::*;
    use crate::model::{Song, Stream};
    use std::path::Path;

    fn tone(len: u32) -> Prepared {
        let mut bytes = b"RIFF".to_vec();
        let size = len * 44100 * 2;
        bytes.extend((size + 36).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend([16, 0, 0, 0, 1, 0, 1, 0]);
        bytes.extend(44100u32.to_le_bytes());
        bytes.extend(88200u32.to_le_bytes());
        bytes.extend([2, 0, 16, 0]);
        bytes.extend(b"data");
        bytes.extend(size.to_le_bytes());
        for n in 0..size / 2 {
            let x = (n as f64 * 440. * std::f64::consts::TAU / 44100.).sin();
            bytes.extend(((x * 8192.) as i16).to_le_bytes());
        }
        prepare(
            Song::default(),
            Some((Stream::default(), bytes)),
            Path::new("."),
            || true,
        )
        .unwrap()
    }
    #[test]
    fn music_rate_pitch_and_seek() {
        for (speed, pitch, linked, expected) in [
            (1., 0., false, 440.),
            (1.5, 0., false, 440.),
            (0.75, 0., true, 330.),
            (1., 12., false, 880.),
            (1., -12., false, 220.),
        ] {
            let mut data = tone(2).input;
            let mut dsp = Dsp::new(
                data.rate,
                48000,
                Tune {
                    speed,
                    pitch,
                    linked,
                    ..Default::default()
                },
                0.,
            );
            let mut out = vec![];
            let mut wave = vec![];
            loop {
                dsp.render(&mut data, &mut out).unwrap();
                if out.is_empty() {
                    break;
                }
                wave.extend_from_slice(&out)
            }
            let dur = wave.len() as f32 / 48000.;
            assert!((dur - 2. / speed).abs() < 0.002, "duration {dur}");
            let count = wave
                .windows(2)
                .filter(|x| x[0][0] <= 0. && x[1][0] > 0.)
                .count() as f32;
            let hz = count / dur;
            assert!(
                (hz - expected).abs() < 6.,
                "frequency {hz} expected {expected}"
            );
            data.seek(0).unwrap();
            data.fill(100).unwrap();
            assert_eq!(data.base, 0);
            assert!(data.samples[12][0] > 0.1);
        }
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "Needs an active Windows audio endpoint. Device gets silence."]
    fn windows_playback() {
        playback_test()
    }
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "Needs a Linux audio endpoint. Device gets silence."]
    fn linux_playback() {
        playback_test();

        // Seeking into the last 35 ms leaves less than one server prebuffer.
        // It must still start, drain and allow the next track to play.
        let mut p = Player::new();
        p.start(
            tone(1),
            &Settings {
                volume: 0.,
                ..Default::default()
            },
            &Tune::default(),
            965,
            false,
        )
        .unwrap();
        routing::until("short clip drained", || p.ended());
        assert!(p.error().is_none());
        assert!(p.position() >= 990);
    }
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "Needs a CoreAudio output device. Device gets silence."]
    fn macos_playback() {
        playback_test()
    }

    fn playback_test() {
        let mut p = Player::new();
        let prepared = tone(24);
        assert_eq!(prepared.song.ms, 24000);
        p.start(
            prepared,
            &Settings {
                volume: 0.,
                ..Default::default()
            },
            &Tune::default(),
            0,
            false,
        )
        .unwrap();
        // A cold PulseAudio null sink can report 2 s of device latency.
        // Require actual audio consumption, regardless of driver startup time.
        #[cfg(unix)]
        routing::until("first audio", || p.position() > 100);
        #[cfg(windows)]
        thread::sleep(Duration::from_millis(650));
        assert!(p.position() > 100);
        assert!(p.spectrum().iter().any(|v| *v > 0.2));
        p.pause(true);
        let ms = p.position();
        thread::sleep(Duration::from_millis(210));
        assert_eq!(p.position(), ms);
        p.seek(20400);
        thread::sleep(Duration::from_millis(130));
        assert_eq!(p.position(), 20400);
        p.pause(false);
        thread::sleep(Duration::from_millis(450));
        assert!((20500..21800).contains(&p.position()));
        p.seek(23800);
        thread::sleep(Duration::from_millis(650));
        assert!(p.error().is_none());
        assert!(p.ended());
        p.stop();
        assert!(!p.active())
    }
}
