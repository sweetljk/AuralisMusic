//! Symphonia packet reader. Audio is decoded on demand, including during long
//! local recordings, so PCM memory is bounded independently of track length.
use super::Frame;
use crate::{
    lyrics,
    model::{Song, Source, Stream},
    store,
};
use anyhow::{anyhow, bail, ensure, Context, Result};
use std::{fs::File, io::Cursor, path::Path};
use symphonia::core::{
    audio::SampleBuffer,
    codecs::{Decoder, DecoderOptions},
    errors::Error,
    formats::{FormatOptions, FormatReader, SeekMode, SeekTo},
    io::{MediaSource, MediaSourceStream},
    meta::{Limit, MetadataOptions, MetadataRevision, StandardTagKey as Tag, StandardVisualKey},
    probe::Hint,
    units::Time,
};

pub const EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "wave", "ogg", "oga", "m4a", "aac", "aif", "aiff", "alac", "mka", "mp4",
    "caf",
];
pub fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|v| e.eq_ignore_ascii_case(v)))
}

pub struct Prepared {
    pub song: Song,
    pub preview: bool,
    pub quality: String,
    pub gain: f32,
    pub embedded: lyrics::Lyrics,
    pub(super) input: Input,
}
struct Tags {
    title: String,
    album: String,
    artist: Vec<String>,
    lyrics: String,
    pic: Vec<u8>,
}
impl Tags {
    fn take(&mut self, r: &MetadataRevision) {
        let mut alternate = String::new();
        for t in r.tags() {
            let value = t.value.to_string().trim().to_owned();
            if value.is_empty() || value.len() > 1_000_000 {
                continue;
            }
            match t.std_key {
                Some(Tag::TrackTitle) => self.title = value,
                Some(Tag::Artist) => {
                    if !self.artist.contains(&value) {
                        self.artist.push(value)
                    }
                }
                Some(Tag::Album) => self.album = value,
                Some(Tag::AlbumArtist) => alternate = value,
                Some(Tag::Lyrics) => self.lyrics = value,
                _ => {}
            }
        }
        if self.artist.is_empty() && !alternate.is_empty() {
            self.artist.push(alternate)
        }
        if let Some(v) = r
            .visuals()
            .iter()
            .filter(|v| v.data.len() <= 12 * 1024 * 1024)
            .max_by_key(|v| v.usage == Some(StandardVisualKey::FrontCover))
        {
            self.pic = v.data.to_vec()
        }
    }
    fn apply(self, s: &mut Song, covers: &Path) -> lyrics::Lyrics {
        if s.src == Source::Local {
            if !self.title.is_empty() {
                s.title = self.title
            }
            if !self.album.is_empty() {
                s.album = self.album
            }
            if !self.artist.is_empty() {
                s.artists = self.artist
            }
        }
        if s.cover.is_empty() || s.src == Source::Local {
            let mut pic = self.pic;
            if pic.is_empty() && s.src == Source::Local {
                if let Some(p) = Path::new(&s.id).parent() {
                    for name in [
                        "cover.jpg",
                        "folder.jpg",
                        "cover.png",
                        "front.jpg",
                        "folder.png",
                    ] {
                        let f = p.join(name);
                        if f.metadata().is_ok_and(|v| v.len() < 12 * 1024 * 1024) {
                            if let Ok(bytes) = std::fs::read(f) {
                                pic = bytes;
                                break;
                            }
                        }
                    }
                }
            }
            if !pic.is_empty() {
                use sha2::{Digest, Sha256};
                let hash = hex::encode(Sha256::digest(&pic));
                let path = covers.join(format!("{hash}.art"));
                if path.is_file() || store::replace(&path, &pic).is_ok() {
                    s.cover = format!("art:{hash}")
                }
            }
        }
        lyrics::lrc(&self.lyrics)
    }
}

pub(super) struct Input {
    format: Box<dyn FormatReader>,
    codec: Box<dyn Decoder>,
    id: u32,
    buffer: Option<SampleBuffer<f32>>,
    pub rate: u32,
    pub samples: Vec<Frame>,
    pub base: u64,
    pub eof: bool,
}
impl Input {
    fn open(
        source: Box<dyn MediaSource>,
        hint: &Hint,
        song: &mut Song,
        covers: &Path,
    ) -> Result<(Self, lyrics::Lyrics, String)> {
        let mss = MediaSourceStream::new(source, Default::default());
        let format_opts = FormatOptions {
            enable_gapless: true,
            ..Default::default()
        };
        let meta = MetadataOptions {
            limit_metadata_bytes: Limit::Maximum(16 * 1024 * 1024),
            limit_visual_bytes: Limit::Maximum(12 * 1024 * 1024),
        };
        let mut probed = symphonia::default::get_probe()
            .format(hint, mss, &format_opts, &meta)
            .map_err(|_| anyhow!("没有找到可解码的音频，请确认文件或音源的播放权限"))?;
        let mut tags = Tags {
            title: String::new(),
            album: String::new(),
            lyrics: String::new(),
            artist: vec![],
            pic: vec![],
        };
        if let Some(m) = probed
            .metadata
            .get()
            .and_then(|mut m| m.skip_to_latest().cloned())
        {
            tags.take(&m)
        }
        let mut format = probed.format;
        if let Some(r) = format.metadata().skip_to_latest() {
            tags.take(r)
        }
        let tr = format
            .tracks()
            .iter()
            .find(|t| {
                symphonia::default::get_codecs()
                    .get_codec(t.codec_params.codec)
                    .is_some()
            })
            .context("文件不包含受支持的音频轨道")?;
        let p = &tr.codec_params;
        let codec = symphonia::default::get_codecs()
            .make(p, &DecoderOptions::default())
            .context("无法识别音频编码")?;
        let name = symphonia::default::get_codecs()
            .get_codec(p.codec)
            .map(|e| e.short_name.to_ascii_uppercase())
            .unwrap_or_default();
        if let Some(frames) = p.n_frames {
            let ms = if let Some(tb) = p.time_base {
                let t = tb.calc_time(frames);
                t.seconds
                    .saturating_mul(1000)
                    .saturating_add((t.frac * 1000.) as u64)
            } else {
                frames.saturating_mul(1000) / p.sample_rate.unwrap_or(44100).max(1) as u64
            };
            if ms > 0 {
                song.ms = ms
            }
        }
        let id = tr.id;
        let rate = p.sample_rate.unwrap_or(0);
        let embedded = tags.apply(song, covers);
        Ok((
            Self {
                format,
                codec,
                id,
                buffer: None,
                rate,
                samples: Vec::new(),
                base: 0,
                eof: false,
            },
            embedded,
            name,
        ))
    }
    fn more(&mut self) -> Result<()> {
        let mut skipped = 0;
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    self.eof = true;
                    return Ok(());
                }
                Err(_) => bail!("无法继续读取音频数据"),
            };
            if packet.track_id() != self.id {
                continue;
            }
            let audio = match self.codec.decode(&packet) {
                Ok(a) => a,
                Err(Error::DecodeError(_)) if skipped < 32 => {
                    skipped += 1;
                    continue;
                }
                Err(_) => bail!("音频帧解码失败"),
            };
            let spec = *audio.spec();
            let ch = spec.channels.count();
            ensure!(
                (8000..=384000).contains(&spec.rate)
                    && (1..=32).contains(&ch)
                    && audio.capacity() < 8 * 1024 * 1024,
                "音频参数不受支持"
            );
            if self.rate > 0 {
                ensure!(self.rate == spec.rate, "歌曲中途改变了采样率")
            }
            self.rate = spec.rate;
            if self
                .buffer
                .as_ref()
                .is_none_or(|b| b.capacity() < audio.capacity() * ch)
            {
                self.buffer = Some(SampleBuffer::<f32>::new(audio.capacity() as u64, spec));
            }
            let b = self.buffer.as_mut().unwrap();
            b.copy_interleaved_ref(audio);
            for row in b.samples().chunks_exact(ch) {
                let clean = |v: f32| if v.is_finite() { v.clamp(-2., 2.) } else { 0. };
                self.samples.push([clean(row[0]), clean(row[1 % ch])]);
            }
            return Ok(());
        }
    }
    pub(super) fn fill(&mut self, until: u64) -> Result<()> {
        while self.end() < until && !self.eof {
            self.more()?
        }
        Ok(())
    }
    pub(super) fn end(&self) -> u64 {
        self.base + self.samples.len() as u64
    }
    pub(super) fn discard(&mut self, until: u64) {
        let n = until
            .saturating_sub(self.base)
            .min(self.samples.len() as u64) as usize;
        if n >= (self.rate as usize / 2).max(1) {
            self.samples.drain(..n);
            self.base += n as u64;
            if self.samples.capacity() > self.rate as usize * 6
                && self.samples.len() < self.rate as usize
            {
                self.samples.shrink_to(self.rate as usize)
            }
        }
    }
    pub(super) fn seek(&mut self, frame: u64) -> Result<()> {
        if frame >= self.base && frame < self.end() {
            return Ok(());
        }
        let requested = frame.saturating_sub(self.rate as u64 / 10);
        let seek = self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: Time::from(requested as f64 / self.rate as f64),
                    track_id: Some(self.id),
                },
            )
            .context("该文件暂不支持此进度位置")?;
        self.codec.reset();
        self.samples.clear();
        self.eof = false;
        let t = self
            .format
            .tracks()
            .iter()
            .find(|tr| tr.id == self.id)
            .and_then(|t| t.codec_params.time_base);
        self.base = t
            .map(|tb| {
                let time = tb.calc_time(seek.actual_ts);
                ((time.seconds as f64 + time.frac) * self.rate as f64).round() as u64
            })
            .unwrap_or(seek.actual_ts);
        // Some readers seek to an earlier index point. Bound the discarded buffer.
        while self.end() < frame && !self.eof {
            self.more()?;
            self.discard(frame.saturating_sub(32));
        }
        Ok(())
    }
}
fn open_file(song: &mut Song, covers: &Path) -> Result<(Input, lyrics::Lyrics, String)> {
    let path = Path::new(&song.id);
    let mut hint = Hint::new();
    if let Some(e) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let file = File::open(path).context("找不到本地音乐文件，可能已经移动")?;
    ensure!(file.metadata()?.is_file(), "请选择音频文件");
    Input::open(Box::new(file), &hint, song, covers)
}
pub fn inspect(path: &Path, covers: &Path) -> Result<Song> {
    let mut song = Song::local(path);
    open_file(&mut song, covers)?;
    Ok(song)
}
fn gain(input: &[Frame], rate: u32) -> Option<f32> {
    let mut peak = 0.0f32;
    let mut loudness = vec![];
    for frames in input.chunks((rate as usize / 5).max(1)) {
        let mut energy = 0f64;
        for sample in frames.iter().flatten() {
            energy += (*sample as f64).powi(2);
            peak = peak.max(sample.abs())
        }
        let rms = (energy / (frames.len() * 2) as f64) as f32;
        if rms > 0.00001 {
            loudness.push(rms)
        }
    }
    if loudness.is_empty() {
        return None;
    }
    let gate = loudness.iter().sum::<f32>() / loudness.len() as f32 * 0.1;
    loudness.retain(|v| *v >= gate);
    let rms = (loudness.iter().sum::<f32>() / loudness.len() as f32).sqrt();
    Some((0.125 / rms).min(0.98 / peak).clamp(0.05, 2.))
}
pub fn prepare(
    mut song: Song,
    media: Option<(Stream, Vec<u8>)>,
    covers: &Path,
    active: impl Fn() -> bool,
) -> Result<Prepared> {
    let mut stream = Stream::default();
    let (mut input, embedded, encoding) = if let Some((info, b)) = media {
        stream = info;
        let mut hint = Hint::new();
        if let Some(file) = stream.url.split('?').next() {
            if let Some((_, ext)) = file.rsplit_once('.') {
                if ext.len() <= 5 {
                    hint.with_extension(ext);
                }
            }
        }
        Input::open(Box::new(Cursor::new(b)), &hint, &mut song, covers)?
    } else {
        ensure!(song.src == Source::Local, "未获取到音频资源");
        open_file(&mut song, covers)?
    };
    let mut limit = 1;
    while !input.eof && input.samples.len() < limit {
        ensure!(active(), "已取消");
        input.more()?;
        limit = (input.rate as usize * 15).min(1_500_000);
    }
    ensure!(!input.samples.is_empty(), "音频没有可播放的内容");
    if input.eof {
        song.ms = input.end() * 1000 / input.rate as u64
    }
    let measured = gain(&input.samples, input.rate).unwrap_or_else(|| {
        let gain = 10f32.powf(stream.gain_db.unwrap_or_default() / 20.);
        gain.min(stream.peak.filter(|p| *p > 0.).map_or(2., |p| 0.98 / p))
            .clamp(0.25, 2.)
    });
    let quality = if !stream.quality.is_empty() {
        stream.quality
    } else if encoding.starts_with("PCM") {
        "PCM".to_owned()
    } else {
        encoding
    };
    Ok(Prepared {
        song,
        preview: stream.preview,
        quality,
        gain: measured,
        input,
        embedded,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Set AURALISMUSIC_TEST_MEDIA to a directory with silent 21.6 second fixtures. Does not open a sound device."]
    fn format_matrix() {
        let root = std::path::PathBuf::from(
            std::env::var_os("AURALISMUSIC_TEST_MEDIA").expect("AURALISMUSIC_TEST_MEDIA"),
        );
        let mut failed = vec![];
        for name in [
            "aiff.aiff",
            "apple.m4a",
            "lossless.flac",
            "mono.wav",
            "mpeg.mp3",
            "mpeg4.m4a",
            "raw.aac",
            "stereo.wav",
            "vorbis.ogg",
        ] {
            let check = || -> Result<()> {
                let path = root.join(name);
                let song = inspect(&path, &root)?;
                let mut p = prepare(song, None, &root, || true)?;
                let rate = p.input.rate as u64;
                p.input.seek(rate * 18)?;
                p.input.fill(rate * 19)?;
                ensure!(p.input.end() >= rate * 19, "forward seek");
                p.input.seek(rate * 2)?;
                p.input.fill(rate * 3)?;
                ensure!(
                    p.input.base <= rate * 2 && p.input.end() >= rate * 3,
                    "backward seek"
                );
                println!(
                    "{name} {} {}Hz {}ms tags={}",
                    p.quality,
                    rate,
                    p.song.ms,
                    p.song.title == "音频格式测试"
                );
                ensure!(p.song.ms.abs_diff(21600) < 200, "duration: {}", p.song.ms);
                Ok(())
            };
            if let Err(e) = check() {
                failed.push(format!("{name} {e:?}"))
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }
    #[test]
    fn normalization_ignores_silence() {
        let mut f = vec![[0.; 2]; 4000];
        assert!(gain(&f, 1000).is_none());
        f.extend(vec![[0.25; 2]; 1000]);
        assert!((gain(&f, 1000).unwrap() - 0.5).abs() < 0.001)
    }
}
