//! Network adapters. The UI runs requests on workers and discards stale results.
//! Each operation gets one source's own session. Media requests never use that client.
mod kugou;
mod netease;
mod qq;
mod qq_login;
use crate::{
    lyrics::{self, Lyrics},
    model::*,
};
use anyhow::{anyhow, bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use crossbeam_channel::Sender;
use reqwest::{
    blocking::{Client, RequestBuilder},
    header::{COOKIE, REFERER, SET_COOKIE},
};
use serde_json::{json, Value as V};
use std::{
    collections::BTreeMap,
    io::Read,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use url::Url;

const UA:&str="Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const MB: usize = 1024 * 1024;

pub type Cookies = BTreeMap<String, String>;
pub fn text(v: &V) -> String {
    match v {
        V::String(s) => s.trim().to_owned(),
        V::Number(s) => s.to_string(),
        _ => String::new(),
    }
}
fn num(v: &V) -> u64 {
    v.as_u64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0)
}
fn code(v: &V) -> i64 {
    v.as_i64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0)
}
fn list(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn first(v: &V, keys: &[&str]) -> String {
    keys.iter()
        .map(|k| text(&v[*k]))
        .find(|x| !x.is_empty())
        .unwrap_or_default()
}
fn https(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("http://") {
        format!("https://{rest}")
    } else if url.starts_with("//") {
        format!("https:{url}")
    } else {
        url.into()
    }
}
fn enc(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}
fn md5(s: &str) -> String {
    use md5::{Digest, Md5};
    hex::encode(Md5::digest(s.as_bytes()))
}
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn err_net(e: reqwest::Error) -> anyhow::Error {
    if e.is_timeout() {
        anyhow!("请求超时，请稍后重试")
    } else if e.is_connect() {
        anyhow!("无法连接音乐服务，请检查网络")
    } else {
        anyhow!("网络请求失败，请重试")
    }
}
fn authorized(s: Source, u: &Url) -> bool {
    if u.scheme() != "https"
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return false;
    }
    let host = u.host_str().unwrap_or_default();
    match s {
        Source::Netease => matches!(host, "music.163.com" | "interface.music.163.com"),
        Source::Qq => matches!(
            host,
            "u.y.qq.com"
                | "c.y.qq.com"
                | "szu.y.qq.com"
                | "shu.y.qq.com"
                | "y.qq.com"
                | "c6.y.qq.com"
        ),
        Source::Kugou => matches!(
            host,
            "login-user.kugou.com"
                | "loginservice.kugou.com"
                | "wwwapi.kugou.com"
                | "wwwapiretry.kugou.com"
                | "www.kugou.com"
                | "gateway.kugou.com"
                | "kugouvip.kugou.com"
                | "mcloudservice.kugou.com"
                | "msearchretry.kugou.com"
                | "lyrics.kugou.com"
                | "m.kugou.com"
                | "mobilecdn.kugou.com"
                | "mobileservice.kugou.com"
                | "complexsearch.kugou.com"
                | "songsearch.kugou.com"
                | "msearch.kugou.com"
                | "kmr.kugou.com"
                | "vip1.kugou.com"
                | "www2.kugou.kugou.com"
        ),
        Source::Local => false,
    }
}
pub fn safe_media(u: &Url) -> bool {
    if !matches!(u.scheme(), "http" | "https")
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return false;
    }
    let h = u.host_str().unwrap_or_default();
    [
        "music.163.com",
        "music.126.net",
        "music.163.com.cn",
        "music.126.net.cn",
        "qq.com",
        "gtimg.cn",
        "gtimg.com",
        "qpic.cn",
        "kugou.com",
        "kugou.net",
        "kgimg.com",
        "kugoucdn.com",
        "kuwo.cn",
        "qlogo.cn",
        "tencentmusic.com",
        "y.qq.com",
        "kgimg.cn",
        "kugou.cn",
        "kugoudata.com",
    ]
    .iter()
    .any(|base| h == *base || h.strip_suffix(base).is_some_and(|s| s.ends_with('.')))
}
#[derive(Clone)]
pub struct Http {
    auth: Client,
    media: Client,
}
fn client() -> reqwest::blocking::ClientBuilder {
    Client::builder()
        .no_proxy()
        .user_agent(UA)
        .connect_timeout(Duration::from_secs(32))
        .timeout(Duration::from_secs(50))
        .pool_idle_timeout(Duration::from_secs(50))
}
impl Http {
    pub fn new() -> Result<Self> {
        let auth = client()
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .build()
            .map_err(err_net)?;
        let media = client()
            .redirect(reqwest::redirect::Policy::custom(|a| {
                if a.previous().len() >= 6 || !safe_media(a.url()) {
                    a.stop()
                } else {
                    a.follow()
                }
            }))
            .build()
            .map_err(err_net)?;
        Ok(Self { auth, media })
    }
    pub fn download(
        &self,
        url: &str,
        src: Source,
        art: bool,
        mut progress: impl FnMut(usize, usize) -> bool,
    ) -> Result<Vec<u8>> {
        let u = Url::parse(url).map_err(|_| anyhow!("音乐资源地址无效"))?;
        ensure!(safe_media(&u), "该资源不在音源的媒体域名内");
        let mut response = self
            .media
            .get(u)
            .header(REFERER, src.referer())
            .timeout(Duration::from_secs(if art { 45 } else { 120 }))
            .send()
            .map_err(err_net)?;
        ensure!(
            response.status().is_success(),
            "资源暂时不可用（HTTP {}）",
            response.status().as_u16()
        );
        let total = response.content_length().unwrap_or(0) as usize;
        let limit = if art { 12 * MB } else { 256 * MB };
        ensure!(total <= limit, "资源文件过大");
        let mut bytes = Vec::with_capacity(total.min(4 * MB));
        let mut buffer = [0; 32768];
        loop {
            if !progress(bytes.len(), total) {
                bail!("已取消")
            }
            let n = response
                .read(&mut buffer)
                .map_err(|_| anyhow!("读取资源失败"))?;
            if n == 0 {
                break;
            }
            ensure!(bytes.len() + n <= limit, "资源文件过大");
            bytes.extend_from_slice(&buffer[..n]);
        }
        ensure!(!bytes.is_empty(), "资源为空");
        Ok(bytes)
    }
}
#[derive(Clone)]
pub struct Api {
    pub http: Http,
    pub account: Account,
    pub dev: Device,
}
impl Api {
    pub fn source(&self) -> Source {
        self.account.src
    }
    fn req(&self, url: &str, post: bool, signed: bool) -> Result<RequestBuilder> {
        let u = Url::parse(url).map_err(|_| anyhow!("服务地址无效"))?;
        ensure!(authorized(self.source(), &u), "无效的音源服务域名");
        let mut b = if post {
            self.http.auth.post(u)
        } else {
            self.http.auth.get(u)
        };
        b = b.header(REFERER, self.source().referer());
        if signed {
            let mut c = self.account.header();
            if self.source() == Source::Netease {
                if !c.is_empty() {
                    c.push_str("; ")
                }
                c.push_str("os=pc; appver=2.10.13")
            }
            if !c.is_empty() {
                b = b.header(COOKIE, c)
            }
        }
        Ok(b)
    }
    fn get(&self, url: &str) -> Result<V> {
        json_reply(self.req(url, false, true)?)
    }
    fn public(&self, url: &str) -> Result<V> {
        json_reply(self.req(url, false, false)?)
    }
    pub fn query(&self, q: &Query) -> Result<PageData> {
        ensure!(q.src() == self.source(), "音源不匹配");
        match self.source() {
            Source::Netease => netease::query(self, q),
            Source::Qq => qq::query(self, q),
            Source::Kugou => kugou::query(self, q),
            Source::Local => bail!("请选择本地文件"),
        }
    }
    pub fn stream(&self, s: &Song, quality: usize) -> Result<Stream> {
        ensure!(s.src == self.source(), "音源不匹配");
        ensure!(self.account.signed_in(), "请先登录并授权该音源的音乐库");
        match self.source() {
            Source::Netease => netease::stream(self, s, quality),
            Source::Qq => qq::stream(self, s, quality),
            Source::Kugou => kugou::stream(self, s, quality),
            Source::Local => bail!("本地歌曲没有在线地址"),
        }
    }
    pub fn lyrics(&self, s: &Song) -> Result<Lyrics> {
        ensure!(s.src == self.source(), "音源不匹配");
        match s.src {
            Source::Netease => netease::lyrics(self, s),
            Source::Qq => qq::lyrics(self, s),
            Source::Kugou => kugou::lyrics(self, s),
            Source::Local => Ok(lyrics::sidecar(std::path::Path::new(&s.id))),
        }
    }
    pub fn like(&self, s: &Song, on: bool) -> Result<()> {
        ensure!(
            self.account.signed_in() && s.src == self.source(),
            "请登录歌曲对应的音源"
        );
        match s.src {
            Source::Netease => netease::like(self, s, on),
            Source::Qq => qq::like(self, s, on),
            Source::Kugou => kugou::like(self, s, on),
            Source::Local => bail!("请选择在线歌曲"),
        }
    }
    pub fn add(&self, s: &Song, c: &Card) -> Result<()> {
        ensure!(
            self.account.signed_in() && s.src == c.src && s.src == self.source() && c.owned,
            "只支持添加到同一音源的自建歌单"
        );
        match s.src {
            Source::Netease => netease::add(self, s, c),
            Source::Qq => qq::add(self, s, c),
            Source::Kugou => kugou::add(self, s, c),
            Source::Local => bail!("请选择在线歌曲"),
        }
    }
    pub fn profile(&self) -> Result<Account> {
        match self.source() {
            Source::Netease => netease::profile(self),
            Source::Qq => qq_login::profile(self),
            _ => Ok(self.account.clone()),
        }
    }
}
fn send(req: RequestBuilder) -> Result<(Vec<u8>, Cookies)> {
    let response = req.send().map_err(err_net)?;
    ensure!(
        response.status().is_success(),
        "音乐平台响应异常（HTTP {}）",
        response.status().as_u16()
    );
    let mut cookies = Cookies::new();
    for v in response
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
    {
        if let Some((k, v)) = v.split(';').next().unwrap_or("").split_once('=') {
            if k.len() < 128 && !v.is_empty() && v.len() < 16384 {
                cookies.insert(k.trim().into(), v.trim().into());
            }
        }
    }
    let mut data = vec![];
    response
        .take((16 * MB + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|_| anyhow!("音乐服务响应不完整"))?;
    ensure!(data.len() <= 16 * MB, "音乐服务响应过大");
    Ok((data, cookies))
}
fn parse_json(bytes: &[u8]) -> Result<V> {
    let raw = std::str::from_utf8(bytes)
        .map_err(|_| anyhow!("响应格式异常"))?
        .trim()
        .trim_start_matches('\u{feff}');
    let s = if !raw.starts_with(['{', '[']) {
        raw.split_once('(')
            .and_then(|(_, b)| b.rsplit_once(')'))
            .map(|(t, _)| t)
            .unwrap_or(raw)
    } else {
        raw
    };
    serde_json::from_str(s).map_err(|_| anyhow!("音乐服务没有返回有效数据"))
}
fn reply(req: RequestBuilder) -> Result<(V, Cookies)> {
    let (b, c) = send(req)?;
    Ok((parse_json(&b)?, c))
}
fn json_reply(req: RequestBuilder) -> Result<V> {
    Ok(reply(req)?.0)
}
pub enum LoginEvent {
    Qr(Vec<u8>),
    Scanned,
    Success(Box<Account>),
    Expired,
    Error(String),
}
pub struct Login {
    tx: Sender<LoginEvent>,
    pub cancel: Arc<AtomicBool>,
    deadline: Instant,
}
impl Login {
    pub fn new(tx: Sender<LoginEvent>, cancel: Arc<AtomicBool>) -> Self {
        Self {
            tx,
            cancel,
            deadline: Instant::now() + Duration::from_secs(195),
        }
    }
    pub fn active(&self) -> bool {
        !self.cancel.load(Ordering::Acquire) && Instant::now() < self.deadline
    }
    fn post(&self, e: LoginEvent) {
        if self.active() {
            let _ = self.tx.send(e);
        }
    }
    fn wait(&self) -> bool {
        for _ in 0..20 {
            if !self.active() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100))
        }
        self.active()
    }
    pub fn run(&self, mut api: Api, lite: bool) {
        let src = api.source();
        api.account = Account {
            src,
            ..Account::default()
        };
        let result = match src {
            Source::Netease => netease::login(&mut api, self),
            Source::Qq => qq_login::login(&mut api, self),
            Source::Kugou => kugou::login(&mut api, self, lite),
            Source::Local => return,
        };
        if self.cancel.load(Ordering::Acquire) {
            return;
        }
        let event = match result {
            Ok(Some(a)) if a.signed_in() && self.active() => LoginEvent::Success(Box::new(a)),
            Ok(Some(_)) => LoginEvent::Error("未获得完整的登录信息，请重新扫码".into()),
            Ok(None) => LoginEvent::Expired,
            Err(err) => LoginEvent::Error(err.to_string()),
        };
        let _ = self.tx.send(event);
    }
}
pub(crate) fn qr_code(content: &str) -> Result<Vec<u8>> {
    let code = qrcode::QrCode::new(content.as_bytes()).map_err(|_| anyhow!("二维码生成失败"))?;
    let width = code.width() as u32;
    let unit = (512 / (width + 8)).max(1);
    let size = (width + 8) * unit;
    let image = image::GrayImage::from_fn(size, size, |x, y| {
        let (i, j) = (x / unit, y / unit);
        image::Luma([
            if (4..width + 4).contains(&i)
                && (4..width + 4).contains(&j)
                && code[((i - 4) as usize, (j - 4) as usize)] == qrcode::Color::Dark
            {
                0
            } else {
                255
            },
        ])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_domains() {
        for url in [
            "http://music.163.com/api",
            "https://music.163.com.evil.test/",
            "https://qq.com/",
            "https://x@music.163.com/",
            "https://music.163.com:8443/",
        ] {
            assert!(!authorized(Source::Netease, &Url::parse(url).unwrap()));
        }
        assert!(!safe_media(&Url::parse("http://127.0.0.1/").unwrap()));
        assert!(safe_media(
            &Url::parse("https://p1.music.126.net/x.jpg").unwrap()
        ));
    }
    #[test]
    fn qr_renders() {
        assert!(image::load_from_memory(&qr_code("local://test").unwrap()).is_ok())
    }
}

#[cfg(test)]
mod live {
    use super::*;
    fn guest(src: Source) -> Api {
        Api {
            http: Http::new().unwrap(),
            dev: Device::default(),
            account: Account {
                src,
                ..Default::default()
            },
        }
    }
    #[test]
    #[ignore = "Requires network. Discards QR data and does not sign in."]
    fn qr() {
        std::thread::scope(|threads| {
            for (s, lite) in [
                (Source::Netease, false),
                (Source::Qq, false),
                (Source::Kugou, false),
                (Source::Kugou, true),
            ] {
                threads.spawn(move || {
                    let cancel = Arc::new(AtomicBool::new(false));
                    let (tx, rx) = crossbeam_channel::unbounded();
                    let login = Login::new(tx, cancel.clone());
                    let task = std::thread::spawn(move || login.run(guest(s), lite));
                    match rx.recv_timeout(Duration::from_secs(100)) {
                        Ok(LoginEvent::Qr(bytes)) => {
                            let qr = image::load_from_memory(&bytes).unwrap();
                            println!("{s:?} lite={lite} QR {}x{}", qr.width(), qr.height());
                            assert!(qr.width() > 32);
                        }
                        Ok(LoginEvent::Error(e)) => panic!("{s:?} QR {e}"),
                        _ => panic!("{s:?} QR timed out"),
                    }
                    cancel.store(true, Ordering::Release);
                    task.join().unwrap();
                });
            }
        });
    }
    #[test]
    #[ignore = "Live read-only guest catalogue and artwork check; no audio"]
    fn browse() {
        std::thread::scope(|threads| {
            for s in Source::ONLINE {
                threads.spawn(move || {
                    let api = guest(s);
                    for q in [
                        Query::Search(s, "晴天".into()),
                        Query::Discover(s),
                        Query::Charts(s),
                    ] {
                        let data = api.query(&q).unwrap_or_else(|e| panic!("{q:?} {e}"));
                        let limited = matches!(data, PageData::Suggestions(_));
                        match data {
                            PageData::Songs(songs) | PageData::Suggestions(songs) => {
                                println!("{q:?} -> {} tracks (suggestions={limited})", songs.len());
                                let song = songs.first().expect("empty search");
                                assert!(
                                    api.stream(song, 0).is_err(),
                                    "guest cannot access a connected library"
                                );
                                if let Some(a) = song.artist_ref(0) {
                                    let PageData::Artist(artist) =
                                        api.query(&Query::Artist(a)).expect("artist request")
                                    else {
                                        panic!("artist response")
                                    };
                                    println!(
                                        "{s:?} artist -> {} tracks, {} albums",
                                        artist.songs.len(),
                                        artist.albums.len()
                                    );
                                    assert!(!artist.songs.is_empty() || !artist.albums.is_empty());
                                }
                                if let Some(c) = song.album_card() {
                                    let PageData::Songs(rows) =
                                        api.query(&Query::Songs(c)).expect("album request")
                                    else {
                                        panic!("album response")
                                    };
                                    println!("{s:?} album -> {} tracks", rows.len());
                                    assert!(!rows.is_empty());
                                }
                            }
                            PageData::Cards(cards) => {
                                println!("{q:?} -> {} cards", cards.len());
                                let c = cards
                                    .iter()
                                    .find(|c| !c.cover.is_empty())
                                    .expect("missing cards or artwork");
                                let pic = api
                                    .http
                                    .download(&c.cover, s, true, |_, _| true)
                                    .expect("artwork");
                                let width = image::load_from_memory(&pic)
                                    .expect("artwork format")
                                    .width();
                                assert!(width > 10);
                                let PageData::Songs(rows) = api
                                    .query(&Query::Songs(c.clone()))
                                    .expect("playlist request")
                                else {
                                    panic!("playlist response")
                                };
                                println!(
                                    "{q:?} first list -> {} songs, art width {width}",
                                    rows.len()
                                );
                                assert!(!rows.is_empty(), "empty catalogue");
                            }
                            _ => panic!("wrong result type"),
                        }
                    }
                });
            }
        });
    }
}
