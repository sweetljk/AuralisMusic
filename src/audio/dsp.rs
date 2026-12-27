//! Stereo music DSP. A 40 ms WSOLA window decouples tempo from pitch.
//! All expensive work (correlation search, EQ design, resampling and FFT)
//! happens outside the device callback.
use super::{decode::Input, Frame};
use crate::model::Tune;
use anyhow::Result;
use std::f64::consts::PI;

pub const FREQUENCIES: [f64; 10] = [
    32., 64., 125., 250., 500., 1000., 2000., 4000., 8000., 16000.,
];
pub const LABELS: [&str; 10] = [
    "32", "64", "125", "250", "500", "1K", "2K", "4K", "8K", "16K",
];
#[derive(Clone, Copy, Default)]
struct Filter {
    b: [f64; 3],
    a: [f64; 2],
    z: [[f64; 2]; 2],
}
impl Filter {
    fn new(freq: f64, db: f32, rate: f64) -> Option<Self> {
        if db.abs() < 0.01 || freq > rate * 0.45 {
            return None;
        }
        let a = 10f64.powf(db as f64 / 40.);
        let w = 2. * PI * freq / rate;
        let alpha = w.sin() / (2. * 1.41);
        let d = 1. + alpha / a;
        let c = -2. * w.cos() / d;
        Some(Self {
            b: [(1. + alpha * a) / d, c, (1. - alpha * a) / d],
            a: [c, (1. - alpha / a) / d],
            ..Default::default()
        })
    }
    fn magnitude2(&self, w: f64) -> f64 {
        let norm = |x: f64, y: f64, z: f64| {
            (x + y * w.cos() + z * (2. * w).cos()).powi(2)
                + (y * w.sin() + z * (2. * w).sin()).powi(2)
        };
        norm(self.b[0], self.b[1], self.b[2]) / norm(1., self.a[0], self.a[1])
    }
    fn process(&mut self, v: &mut Frame) {
        for (index, s) in v.iter_mut().enumerate() {
            let x = *s as f64;
            let z = &mut self.z[index];
            let y = self.b[0] * x + z[0];
            z[0] = self.b[1] * x - self.a[0] * y + z[1];
            z[1] = self.b[2] * x - self.a[1] * y;
            *s = y as f32;
        }
    }
}
struct Eq {
    bands: Vec<Filter>,
    preamp: f32,
}
impl Eq {
    fn new(gains: [f32; 10], rate: u32) -> Self {
        let bands: Vec<_> = FREQUENCIES
            .iter()
            .zip(gains)
            .filter_map(|(&f, db)| Filter::new(f, db, rate as f64))
            .collect();
        let max = (0..128)
            .map(|i| {
                let f = 20. * 1000f64.powf(i as f64 / 127.);
                let w = 2. * PI * f / (rate as f64);
                bands.iter().map(|b| b.magnitude2(w)).product::<f64>()
            })
            .fold(1., f64::max);
        Self {
            bands,
            preamp: max.sqrt().recip() as f32,
        }
    }
    fn process(&mut self, s: &mut Frame) {
        if self.bands.is_empty() {
            return;
        }
        for f in &mut self.bands {
            f.process(s)
        }
        for x in s {
            *x *= self.preamp;
            if x.abs() > 0.96 {
                *x = x.signum() * (0.96 + 0.04 * ((x.abs() - 0.96) / 0.04).tanh())
            }
        }
    }
}
pub fn preamp_db(gains: [f32; 10]) -> f32 {
    20. * Eq::new(gains, 48000).preamp.log10()
}

const TAPS: usize = 20;
const PHASES: usize = 256;
struct Resampler {
    step: f64,
    phase: f64,
    table: Vec<[f32; TAPS]>,
}
impl Resampler {
    fn new(step: f64) -> Self {
        let cutoff = (1. / step).min(1.);
        let table = (0..PHASES)
            .map(|i| {
                let mut taps = [0.; TAPS];
                for (k, v) in taps.iter_mut().enumerate() {
                    let x = k as f64 - (TAPS / 2 - 1) as f64 - (i as f64 / PHASES as f64);
                    let win = 0.5 + 0.5 * (PI * x / (TAPS / 2) as f64).cos();
                    let value = if x.abs() < 1e-10 {
                        cutoff
                    } else {
                        (PI * x * cutoff).sin() / (PI * x)
                    };
                    *v = (win * value) as f32;
                }
                let sum = taps.iter().sum::<f32>();
                for v in &mut taps {
                    *v /= sum
                }
                taps
            })
            .collect();
        Self {
            step,
            phase: 0.,
            table,
        }
    }
    fn read(&mut self, data: &[Frame]) -> Frame {
        let index = self.phase as usize;
        let frac = self.phase.fract();
        self.phase += self.step;
        if self.step == 1. && frac.abs() < 1e-9 {
            return data[index + TAPS / 2 - 1];
        }
        let coeff = &self.table[(frac * PHASES as f64) as usize];
        let mut sum = [0.; 2];
        for (s, c) in data[index..].iter().zip(coeff) {
            sum[0] += s[0] * c;
            sum[1] += s[1] * c
        }
        sum
    }
}
fn align(data: &[Frame], prev: &[Frame], target: usize, search: usize) -> usize {
    if prev.is_empty() || data.len() < prev.len() + 1 {
        return target;
    }
    let lo = target.saturating_sub(search);
    let hi = (target + search).min(data.len() - prev.len());
    if hi <= lo {
        return target;
    }
    let score = |pos: usize, stride: usize| {
        let mut dot = 0f64;
        let mut a = 1e-8f64;
        let mut b = 1e-8f64;
        for i in (0..prev.len()).step_by(stride) {
            let x = (prev[i][0] + prev[i][1]) as f64;
            let y = (data[pos + i][0] + data[pos + i][1]) as f64;
            dot += x * y;
            a += x * x;
            b += y * y;
        }
        dot / (a * b).sqrt() - 0.08 * ((pos as f64 - target as f64) / (search as f64)).powi(2)
    };
    let step = (prev.len() / 180).max(2);
    let mut best = target.min(hi);
    let mut peak = score(best, step);
    for i in (lo..=hi).step_by(step) {
        let v = score(i, step);
        if v > peak {
            best = i;
            peak = v
        }
    }
    peak = -2.;
    for i in best.saturating_sub(step).max(lo)..=(best + step).min(hi) {
        let v = score(i, 2);
        if v > peak {
            best = i;
            peak = v
        }
    }
    best
}
pub(super) struct Dsp {
    rate: u32,
    device: u32,
    hop: usize,
    search: usize,
    window: Vec<f32>,
    previous: Vec<Frame>,
    work: Vec<Frame>,
    resample: Resampler,
    eq: Eq,
    tune: Tune,
    pub cursor: f64,
}
impl Dsp {
    pub fn new(rate: u32, device: u32, tune: Tune, cursor: f64) -> Self {
        let hop = (rate / 50) as usize;
        let window = (0..hop)
            .map(|i| (0.5 - 0.5 * (PI * i as f64 / hop as f64).cos()) as f32)
            .collect();
        let pitch = if tune.linked {
            tune.speed
        } else {
            2f32.powf(tune.pitch / 12.)
        };
        let resample = Resampler::new(rate as f64 / device as f64 * pitch as f64);
        let eq = Eq::new(if tune.eq_on { tune.eq } else { [0.; 10] }, device);
        Self {
            rate,
            device,
            hop,
            search: (rate * 12 / 1000) as usize,
            window,
            previous: vec![],
            work: vec![[0.; 2]; hop + TAPS],
            resample,
            eq,
            tune,
            cursor,
        }
    }
    pub fn configure(&mut self, tune: Tune) {
        if self.tune == tune {
            return;
        }
        if self.tune.speed != tune.speed
            || self.tune.pitch != tune.pitch
            || self.tune.linked != tune.linked
        {
            *self = Self::new(self.rate, self.device, tune, self.cursor)
        } else {
            self.eq = Eq::new(if tune.eq_on { tune.eq } else { [0.; 10] }, self.device);
            self.tune = tune;
        }
    }
    pub fn step(&self) -> f64 {
        self.tune.speed as f64 * self.rate as f64 / self.device as f64
    }
    pub fn render(&mut self, input: &mut Input, out: &mut Vec<Frame>) -> Result<()> {
        out.clear();
        let frame = self.cursor.floor() as u64;
        // A rate change can rewind to the last consumed sample. Keep half a
        // second of source PCM behind the DSP (queue ≈ 143 ms, speed ≤ 2×)
        // so that this also works with containers that cannot seek backwards.
        input.discard(frame.saturating_sub(self.rate as u64 / 2 + (self.search + TAPS) as u64));
        input.fill(frame + (self.hop * 2 + self.search + TAPS) as u64)?;
        if input.end() <= frame {
            return Ok(());
        }
        let target = frame.saturating_sub(input.base) as usize;
        let tempo = self.step() / self.resample.step;
        let start = if (tempo - 1.).abs() > 0.0001 {
            align(&input.samples, &self.previous, target, self.search)
        } else {
            target
        };
        let source = &input.samples;
        let get = |i: usize| source.get(i).copied().unwrap_or([0.; 2]);
        let pad = TAPS / 2 - 1;
        for i in 0..self.hop + TAPS - pad {
            let mut frame = get(start + i);
            if let Some(prev) = self.previous.get(i) {
                let mix = self.window[i];
                for c in 0..2 {
                    frame[c] = prev[c] + (frame[c] - prev[c]) * mix
                }
            }
            self.work[pad + i] = frame;
        }
        self.previous.clear();
        self.previous
            .extend((0..self.hop).map(|i| get(start + self.hop + i)));
        let step = self.step();
        let mut pos = self.cursor;
        while self.resample.phase < self.hop as f64 && pos < input.end() as f64 {
            let mut s = self.resample.read(&self.work);
            self.eq.process(&mut s);
            out.push(s);
            pos += step;
        }
        self.work.copy_within(self.hop..self.hop + pad, 0);
        self.resample.phase = (self.resample.phase - self.hop as f64).max(0.);
        self.cursor += self.hop as f64 * tempo;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eq_headroom() {
        assert_eq!(preamp_db([0.; 10]), 0.);
        let mut gains = [0.; 10];
        gains[5] = 9.;
        assert!((preamp_db(gains) + 9.).abs() < 0.2);
        let mut eq = Eq::new([12.; 10], 44100);
        for i in 0..5000 {
            let mut f = [(i as f32 * 0.154).sin(); 2];
            eq.process(&mut f);
            assert!(f[0].abs() <= 1. && f[0] == f[1])
        }
    }
    #[test]
    fn resampling_preserves_dc() {
        for ratio in [0.5, 2., 1., 44100. / 48000.] {
            let mut r = Resampler::new(ratio);
            for _ in 0..300 {
                assert!((r.read(&[[0.2; 2]; 720])[0] - 0.2).abs() < 1e-4)
            }
        }
    }
}
