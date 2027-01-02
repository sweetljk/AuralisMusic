//! Portable data shared by the player, provider adapters and the desktop UI.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

#[derive(
    Default, Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord,
)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    Netease,
    Qq,
    Kugou,
    Local,
}
impl Source {
    pub const ONLINE: [Self; 3] = [Self::Netease, Self::Qq, Self::Kugou];
    pub fn label(self) -> &'static str {
        match self {
            Self::Netease => "网易云",
            Self::Qq => "QQ 音乐",
            Self::Kugou => "酷狗",
            Self::Local => "本地",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::Netease => "netease",
            Self::Qq => "qq",
            Self::Kugou => "kugou",
            Self::Local => "local",
        }
    }
    pub fn referer(self) -> &'static str {
        match self {
            Self::Netease => "https://music.163.com/",
            Self::Qq => "https://y.qq.com/",
            Self::Kugou => "https://www.kugou.com/",
            Self::Local => "",
        }
    }
}

#[derive(Default, Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Song {
    pub src: Source,
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub artist_ids: Vec<String>,
    pub album: String,
    pub album_id: String,
    pub cover: String,
    pub ms: u64,
    pub media: String,
    pub number: u64,
    pub cloud: bool,
    pub extra: String,
}
impl Song {
    pub fn key(&self) -> String {
        format!("{}:{}", self.src.key(), self.id)
    }
    pub fn artist(&self) -> String {
        if self.artists.is_empty() {
            return "未知歌手".to_string();
        }
        self.artists.join(", ")
    }
    pub fn local(path: &Path) -> Self {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let (artist, name) = stem.split_once(" - ").unwrap_or(("", &stem));
        Self {
            src: Source::Local,
            id: path.to_string_lossy().into_owned(),
            title: name.trim().to_string(),
            artists: if artist.is_empty() {
                vec![]
            } else {
                vec![artist.trim().to_string()]
            },
            ..Self::default()
        }
    }
    pub fn album_card(&self) -> Option<Card> {
        if self.album_id.is_empty() || self.album_id == "0" {
            return None;
        }
        Some(Card {
            src: self.src,
            id: self.album_id.clone(),
            name: self.album.clone(),
            cover: self.cover.clone(),
            kind: Kind::Album,
            ..Card::default()
        })
    }
    pub fn artist_ref(&self, index: usize) -> Option<ArtistRef> {
        Some(ArtistRef {
            src: self.src,
            name: self.artists.get(index)?.clone(),
            id: self.artist_ids.get(index).cloned().unwrap_or_default(),
        })
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    List,
    Chart,
    Album,
    Cloud,
    Daily,
    Fm,
    Liked,
    Local,
    History,
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub src: Source,
    pub id: String,
    pub name: String,
    pub cover: String,
    pub kind: Kind,
    pub count: usize,
    pub owned: bool,
    pub extra: String,
}
impl Card {
    pub fn special(src: Source, kind: Kind, name: &str) -> Self {
        Self {
            src,
            kind,
            id: format!("{kind:?}"),
            name: name.into(),
            ..Self::default()
        }
    }
    pub fn key(&self) -> String {
        format!("{}:{:?}:{}", self.src.key(), self.kind, self.id)
    }
}
#[derive(Default, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ArtistRef {
    pub src: Source,
    pub id: String,
    pub name: String,
}
#[derive(Default, Debug, Clone)]
pub struct Artist {
    pub info: ArtistRef,
    pub image: String,
    pub intro: String,
    pub songs: Vec<Song>,
    pub albums: Vec<Card>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Query {
    Discover(Source),
    Charts(Source),
    Library(Source),
    Albums(Source),
    Search(Source, String),
    Songs(Card),
    Artist(ArtistRef),
    Likes(Source),
}
impl Query {
    pub fn src(&self) -> Source {
        match self {
            Self::Discover(s)
            | Self::Charts(s)
            | Self::Library(s)
            | Self::Albums(s)
            | Self::Search(s, _)
            | Self::Likes(s) => *s,
            Self::Songs(c) => c.src,
            Self::Artist(a) => a.src,
        }
    }
}
#[derive(Debug, Clone)]
pub enum PageData {
    Cards(Vec<Card>),
    Songs(Vec<Song>),
    Suggestions(Vec<Song>),
    Artist(Artist),
    Likes(Vec<String>),
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub src: Source,
    pub id: String,
    pub name: String,
    pub avatar: String,
    pub cookies: BTreeMap<String, String>,
    pub token: String,
    pub login_type: i32,
    pub lite: bool,
    pub renewal: serde_json::Value,
}
impl Account {
    pub fn cookie(&self, name: &str) -> &str {
        self.cookies.get(name).map(String::as_str).unwrap_or("")
    }
    pub fn header(&self) -> String {
        self.cookies
            .iter()
            .filter(|(k, v)| {
                !k.is_empty()
                    && !v.is_empty()
                    && !v.contains([';', '\r', '\n'])
                    && k.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            })
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ")
    }
    pub fn signed_in(&self) -> bool {
        match self.src {
            Source::Netease => !self.cookie("MUSIC_U").is_empty(),
            Source::Local => false,
            _ => !self.id.is_empty() && !self.token.is_empty(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Device {
    pub guid: String,
    pub dev: String,
    pub mac: String,
}
impl Default for Device {
    fn default() -> Self {
        let mac = rand::random::<[u8; 6]>()
            .iter()
            .map(|v| format!("{v:02X}"))
            .collect::<Vec<_>>()
            .join(":");
        Self {
            guid: hex::encode_upper(rand::random::<[u8; 16]>()),
            dev: hex::encode_upper(rand::random::<[u8; 5]>()),
            mac,
        }
    }
}
impl Device {
    pub fn mid(&self) -> String {
        use md5::{Digest, Md5};
        u128::from_be_bytes(Md5::digest(self.guid.as_bytes()).into()).to_string()
    }
}
#[derive(Clone, Default)]
pub struct Stream {
    pub url: String,
    pub preview: bool,
    pub quality: String,
    pub gain_db: Option<f32>,
    pub peak: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Order {
    #[default]
    Loop,
    Shuffle,
    Single,
}
impl Order {
    pub fn next(self) -> Self {
        match self {
            Self::Loop => Self::Shuffle,
            Self::Shuffle => Self::Single,
            Self::Single => Self::Loop,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Loop => "列表循环",
            Self::Shuffle => "随机播放",
            Self::Single => "单曲循环",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Tune {
    pub speed: f32,
    pub pitch: f32,
    pub linked: bool,
    pub eq_on: bool,
    pub eq: [f32; 10],
}
impl Default for Tune {
    fn default() -> Self {
        Self {
            speed: 1.,
            pitch: 0.,
            linked: false,
            eq_on: false,
            eq: [0.; 10],
        }
    }
}
impl Tune {
    pub fn validate(&mut self) {
        self.speed = self.speed.clamp(0.5, 2.0);
        self.pitch = self.pitch.clamp(-12., 12.);
        self.eq.iter_mut().for_each(|v| *v = v.clamp(-12., 12.));
    }
}

pub const OVERLAY_COUNT: usize = 3;
type OverlayPositions = [Option<[f32; 2]>; OVERLAY_COUNT];

// The cockpit is anchored to the screen edge. It never consumes one of the
// draggable overlay slots, including the retired fourth slot in old profiles.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CockpitSettings {
    pub enabled: bool,
    pub side: usize,
    pub colors: usize,
    pub color: [u8; 3],
    pub tint: f32,
    pub glass: bool,
    pub inertia: bool,
    pub translation: bool,
}

impl Default for CockpitSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            side: 1,
            colors: 0,
            color: [0x8e, 0xc5, 0xff],
            tint: 0.2,
            glass: false,
            inertia: false,
            translation: false,
        }
    }
}

// Older desktop builds stored a fourth position for a retired widget.
// Reading an array of the wrong length would discard the entire settings file.
fn overlay_positions<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> Result<OverlayPositions, D::Error> {
    let mut entries = Vec::<Option<[f32; 2]>>::deserialize(de)?.into_iter();
    Ok(std::array::from_fn(|_| entries.next().flatten()))
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppTheme {
    LiquidGlass,
    #[default]
    #[serde(other)]
    Classic,
}

#[cfg(any(test, target_os = "macos"))]
pub const GLASS_RANGE: (f32, f32) = (0.25, 0.80);

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub src: Source,
    pub volume: f32,
    pub quality: usize,
    pub normalize: bool,
    pub order: Order,
    pub coverflow: bool,
    pub language: String,
    pub theme: AppTheme,
    #[cfg(any(test, target_os = "macos"))]
    pub player_transparency: f32,
    #[cfg(any(test, target_os = "macos"))]
    pub system_blur: bool,
    pub device_name: String,
    pub words: bool,
    pub translation: bool,
    pub lyric_offset: i64,
    pub font_size: f32,
    pub floating_lyrics: bool,
    pub cockpit: CockpitSettings,
    pub lyric_color: usize,
    pub island: bool,
    pub song_card: bool,
    pub overlay_locked: bool,
    pub overlay_scale: f32,
    pub card_paused: bool,
    pub island_scale: f32,
    pub island_transparency: f32,
    pub card_transparency: f32,
    pub island_expand: bool,
    pub island_time: f32,
    #[serde(deserialize_with = "overlay_positions")]
    pub overlay_pos: OverlayPositions,
    pub lyric_rgb: [u8; 3],
    pub lyric_tint: f32,
    pub lyric_side: usize,
    pub lyric_size: f32,
    pub desktop_keys: bool,
    pub always_on_top: bool,
    pub visualizer: bool,
    pub accent_from_cover: bool,
    pub hotkeys: Vec<String>,
    pub tune: Tune,
    pub saved_tunes: BTreeMap<String, Tune>,
    pub party_name: String,
    pub system_media: bool,
    pub media_offset: i64,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            src: Source::Netease,
            volume: 0.2,
            quality: 1,
            normalize: true,
            order: Order::Loop,
            coverflow: false,
            language: "zh".into(),
            theme: AppTheme::default(),
            #[cfg(any(test, target_os = "macos"))]
            player_transparency: 0.58,
            #[cfg(any(test, target_os = "macos"))]
            system_blur: false,
            device_name: String::new(),
            words: true,
            translation: true,
            lyric_offset: 0,
            font_size: 28.,
            floating_lyrics: false,
            cockpit: CockpitSettings::default(),
            lyric_color: 0,
            island: false,
            song_card: false,
            overlay_locked: false,
            overlay_scale: 1.,
            card_paused: false,
            island_scale: 1.,
            island_transparency: 0.68,
            card_transparency: 0.68,
            island_expand: true,
            island_time: 3.5,
            overlay_pos: [None; OVERLAY_COUNT],
            lyric_rgb: [142, 197, 255],
            lyric_tint: 0.28,
            lyric_side: 1,
            lyric_size: 1.,
            desktop_keys: false,
            always_on_top: false,
            visualizer: true,
            accent_from_cover: true,
            hotkeys: if cfg!(target_os = "macos") {
                [
                    "Space",
                    "Cmd+Alt+Left",
                    "Cmd+Alt+Right",
                    "Cmd+Alt+Up",
                    "Cmd+Alt+Down",
                    "Cmd+Alt+L",
                    "Cmd+F",
                    "Cmd+Alt+M",
                ]
            } else {
                [
                    "Space",
                    "Ctrl+Left",
                    "Ctrl+Right",
                    "Ctrl+Up",
                    "Ctrl+Down",
                    "Ctrl+L",
                    "Ctrl+F",
                    "Ctrl+Alt+M",
                ]
            }
            .into_iter()
            .map(str::to_owned)
            .collect(),
            tune: Tune::default(),
            saved_tunes: BTreeMap::new(),
            party_name: String::new(),
            system_media: false,
            media_offset: 0,
        }
    }
}
impl Settings {
    pub fn validate(&mut self) {
        if self.src == Source::Local {
            self.src = Source::Netease
        }
        self.quality = self.quality.min(2);
        self.volume = self.volume.clamp(0., 1.);
        #[cfg(any(test, target_os = "macos"))]
        {
            self.player_transparency = self.player_transparency.clamp(GLASS_RANGE.0, GLASS_RANGE.1);
        }
        self.font_size = self.font_size.clamp(13., 60.);
        self.overlay_scale = self.overlay_scale.clamp(0.6, 2.);
        self.lyric_color = self.lyric_color.min(5);
        self.lyric_offset = self.lyric_offset.clamp(-10000, 10000);
        self.media_offset = self.media_offset.clamp(-3000, 3000);
        self.tune.validate();
        for t in self.saved_tunes.values_mut() {
            t.validate()
        }
        self.island_scale = self.island_scale.clamp(0.6, 1.6);
        self.island_transparency = self.island_transparency.clamp(0.2, 0.9);
        self.card_transparency = self.card_transparency.clamp(0.2, 0.9);
        self.island_time = self.island_time.clamp(1., 8.);
        self.lyric_tint = self.lyric_tint.clamp(0., 1.);
        self.lyric_size = self.lyric_size.clamp(0.6, 1.8);
        self.lyric_side = self.lyric_side.min(2);
        self.cockpit.side = self.cockpit.side.min(1);
        self.cockpit.colors = self.cockpit.colors.min(4);
        self.cockpit.tint = self.cockpit.tint.clamp(0., 1.);
        if self.hotkeys.len() == 7 {
            self.hotkeys.push(Self::default().hotkeys[7].clone())
        }
        if self.hotkeys.len() != 8 {
            self.hotkeys = Self::default().hotkeys
        }
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub local: Vec<Song>,
    pub liked: Vec<Song>,
    pub history: Vec<Song>,
    pub queue: Vec<Song>,
    pub index: usize,
    pub playlists: BTreeMap<String, Vec<Song>>,
    pub recent_searches: Vec<String>,
}
pub fn fmt_ms(ms: u64) -> String {
    let s = ms / 1000;
    if s < 3600 {
        format!("{}:{:02}", s / 60, s % 60)
    } else {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    }
}

#[cfg(test)]
mod overlay_tests {
    use super::*;
    #[test]
    fn macos_glass_migrates_old_profiles_and_keeps_widget_settings() {
        let mut prefs: Settings = serde_json::from_str(
            r#"{"theme":"liquid_glass","card_transparency":0.44,"island_transparency":0.77}"#,
        )
        .unwrap();
        assert_eq!(prefs.player_transparency, 0.58);
        assert!(!prefs.system_blur);
        prefs.player_transparency = 0.75;
        prefs.system_blur = true;
        let mut prefs: Settings =
            serde_json::from_value(serde_json::to_value(&prefs).unwrap()).unwrap();
        assert_eq!(prefs.player_transparency, 0.75);
        assert!(prefs.system_blur);
        for (input, expected) in [(-1., 0.25), (1.1, 0.80)] {
            prefs.player_transparency = input;
            prefs.validate();
            assert_eq!(prefs.player_transparency, expected);
            assert_eq!(
                (prefs.card_transparency, prefs.island_transparency),
                (0.44, 0.77)
            );
        }
    }

    #[test]
    fn theme_is_backward_compatible_and_independent_of_player_options() {
        for value in [
            r#"{"volume":0.42}"#,
            r#"{"volume":0.42,"theme":"future_theme"}"#,
        ] {
            let mut prefs: Settings = serde_json::from_str(value).unwrap();
            assert_eq!(prefs.theme, AppTheme::Classic);
            assert_eq!(prefs.volume, 0.42);
            let original = prefs.clone();
            prefs.theme = AppTheme::LiquidGlass;
            let json = serde_json::to_value(&prefs).unwrap();
            assert_eq!(json["theme"], "liquid_glass");
            let mut loaded: Settings = serde_json::from_value(json).unwrap();
            assert_eq!(loaded.theme, AppTheme::LiquidGlass);
            loaded.theme = AppTheme::Classic;
            assert!(loaded == original);
        }
    }

    #[test]
    fn glass_settings_round_trip_independently_and_stay_within_slider_limits() {
        let mut prefs = Settings {
            island_transparency: 0.24,
            card_transparency: 0.82,
            ..Settings::default()
        };
        prefs.validate();
        let saved = serde_json::to_value(&prefs).unwrap();
        let mut loaded: Settings = serde_json::from_value(saved).unwrap();
        assert_eq!(
            (loaded.island_transparency, loaded.card_transparency),
            (0.24, 0.82)
        );
        loaded.island_transparency = -1.;
        loaded.card_transparency = 1.2;
        loaded.validate();
        assert_eq!(
            (loaded.island_transparency, loaded.card_transparency),
            (0.2, 0.9)
        );
    }

    #[test]
    fn cockpit_defaults_and_saved_preferences_are_independent() {
        let mut prefs: Settings =
            serde_json::from_str(r#"{"floating_lyrics":true,"translation":true,"volume":0.42}"#)
                .unwrap();
        assert_eq!(prefs.cockpit, CockpitSettings::default());
        assert_eq!(prefs.cockpit.color, [142, 197, 255]);
        assert_eq!(prefs.cockpit.tint, 0.2);
        prefs.cockpit = CockpitSettings {
            enabled: true,
            side: 0,
            colors: 4,
            color: [0x12, 0x34, 0xab],
            tint: 0.52,
            glass: true,
            inertia: true,
            translation: false,
        };
        let mut copy: Settings =
            serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
        copy.validate();
        assert_eq!(copy.cockpit, prefs.cockpit);
        assert!(copy.floating_lyrics && copy.translation && !copy.cockpit.translation);
        assert_eq!(copy.volume, 0.42);
        copy.cockpit.side = 999;
        copy.cockpit.colors = 99;
        copy.cockpit.tint = -1.;
        copy.validate();
        assert_eq!(
            (copy.cockpit.side, copy.cockpit.colors, copy.cockpit.tint),
            (1, 4, 0.)
        );
    }

    #[test]
    fn preserve_legacy_positions_and_other_settings() {
        let config = serde_json::json!({
            "overlay_pos": [[17.0,28.0], [-115.0,210.0], [157.5,8.0], [500.0,400.0]],
            "song_info":true, "info_cover":true, "lyric_glass":true, "island_glass":false,
            "floating_lyrics":true, "overlay_locked":true, "volume":0.37, "lyric_side":2
        });
        let old: Settings = serde_json::from_value(config).unwrap();
        assert_eq!(
            old.overlay_pos,
            [Some([17., 28.]), Some([-115., 210.]), Some([157.5, 8.])]
        );
        assert!(old.overlay_locked && old.floating_lyrics);
        assert_eq!(old.volume, 0.37);
        assert_eq!(old.lyric_side, 2);
        assert_eq!(
            (old.island_transparency, old.card_transparency),
            (0.68, 0.68)
        );
        let new = serde_json::to_value(&old).unwrap();
        assert_eq!(new["overlay_pos"].as_array().unwrap().len(), OVERLAY_COUNT);
        for field in ["lyric_glass", "song_info", "info_cover", "island_glass"] {
            assert!(new.get(field).is_none());
        }
        assert!(serde_json::from_value::<Settings>(new).unwrap() == old);
    }
}
