//! NetEase web QR, catalogue and desktop playback. The request envelopes
//! are compatible with the original client. Audio permissions remain server-side.
use super::*;
use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyInit, KeyIvInit};
use num_bigint::BigUint;
use rand::{distributions::Alphanumeric, Rng};
use std::collections::HashMap;
const NET: Source = Source::Netease;
const BASE: &str = "https://music.163.com";
const PUBLIC_MODULUS:&str=concat!(
    "00e0b509f6259df8642dbc35662901477df22677ec152b5ff68ace615bb7b725152b3ab17a876aea8a5aa76d2e41762",
    "9ec4ee341f56135fccf695280104e0312ecbda92557c93870114af6c9d05c4f7f0c3685b7a46bee255932575cce10b42",
    "4d813cfe4875d3e82047b97ddef52741d546b8e289dc6935b3ece0462db0a22b8e7"
);
fn web(api: &Api, path: &str, payload: &V) -> Result<(V, Cookies)> {
    let key = rand::thread_rng()
        .sample_iter(Alphanumeric)
        .take(16)
        .collect::<Vec<_>>();
    let envelope = |data: &[u8], k: &[u8]| -> String {
        let ct = cbc::Encryptor::<aes::Aes128>::new_from_slices(k, b"0102030405060708")
            .unwrap()
            .encrypt_padded_vec_mut::<Pkcs7>(data);
        B64.encode(ct)
    };
    let params = envelope(
        envelope(payload.to_string().as_bytes(), b"0CoJUm6Qyw8W8jud").as_bytes(),
        &key,
    );
    let n = BigUint::parse_bytes(PUBLIC_MODULUS.as_bytes(), 16).unwrap();
    let enc_key = BigUint::from_bytes_le(&key).modpow(&BigUint::from(65537u32), &n);
    reply(
        api.req(&format!("{BASE}/weapi/{path}"), true, true)?
            .form(&[
                ("params", params),
                ("encSecKey", format!("{enc_key:0256x}")),
            ]),
    )
}
fn desktop(api: &Api, path: &str, mut payload: V) -> Result<V> {
    let mut header = json!({"os":"pc","appver":"2.10.13","requestId":format!("{}_{}",now(),rand::random::<u32>()%1000)});
    for key in ["MUSIC_U", "MUSIC_A", "__csrf"] {
        if let Some(c) = api.account.cookies.get(key) {
            header[key] = json!(c)
        }
    }
    payload["header"] = header;
    let digest = md5(&format!("nobody{path}use{payload}md5forencrypt"));
    let body = format!("{path}-36cd479b6b5-{payload}-36cd479b6b5-{digest}");
    let cipher = ecb::Encryptor::<aes::Aes128>::new(b"e82ckenh8dichen8".into());
    let params = hex::encode_upper(cipher.encrypt_padded_vec_mut::<Pkcs7>(body.as_bytes()));
    let url = format!(
        "https://interface.music.163.com/eapi{}",
        path.trim_start_matches("/api")
    );
    json_reply(api.req(&url, true, true)?.form(&[("params", params)]))
}
fn ok(v: V) -> Result<V> {
    match code(&v["code"]) {
        0 | 200 => Ok(v),
        301 | 302 => bail!("网易云登录已过期，请重新登录"),
        502 => bail!("这首歌已在歌单中"),
        405 | 429 | -462 => bail!("网易云暂时限制了请求，请稍后重试"),
        n => bail!("网易云请求未成功（{n}）"),
    }
}
fn get(api: &Api, path: &str) -> Result<V> {
    ok(api.get(&format!("{BASE}/api/{path}"))?)
}
fn account(api: &Api, path: &str, mut data: V) -> Result<V> {
    ensure!(api.account.signed_in(), "请先登录网易云音乐");
    data["csrf_token"] = json!(api.account.cookie("__csrf"));
    ok(web(api, path, &data)?.0)
}
pub fn profile(api: &Api) -> Result<Account> {
    let root = get(api, "nuser/account/get")?;
    let mut a = api.account.clone();
    let p = &root["profile"];
    a.id = text(&p["userId"]);
    if a.id.is_empty() {
        a.id = text(&root["account"]["id"])
    }
    ensure!(
        num(&root["account"]["id"]) > 0 || num(&p["userId"]) > 0,
        "网易云登录已失效，请重新扫码"
    );
    a.name = text(&p["nickname"]);
    a.avatar = https(&text(&p["avatarUrl"]));
    Ok(a)
}
pub fn login(api: &mut Api, flow: &Login) -> Result<Option<Account>> {
    let (r, _) = web(api, "login/qrcode/unikey", &json!({"type":1}))?;
    let key = text(&r["unikey"]);
    ensure!(!key.is_empty(), "未取得网易云二维码，请重试");
    let png = qr_code(&format!("{BASE}/login?codekey={}", enc(&key)))?;
    flow.post(LoginEvent::Qr(png));
    let mut scanned = false;
    while flow.wait() {
        let (r, c) = web(
            api,
            "login/qrcode/client/login",
            &json!({"type":1,"key":key}),
        )?;
        match code(&r["code"]) {
            800 => break,
            801 => (),
            802 => {
                if !scanned {
                    flow.post(LoginEvent::Scanned);
                    scanned = true
                }
            }
            803 => {
                api.account.cookies = c
                    .into_iter()
                    .filter(|(k, _)| {
                        matches!(
                            k.as_str(),
                            "MUSIC_U" | "__csrf" | "MUSIC_A_T" | "MUSIC_R_T" | "NMTID"
                        )
                    })
                    .collect();
                ensure!(
                    api.account.signed_in(),
                    "网易云未返回有效的登录状态，请重试"
                );
                return Ok(Some(profile(api)?));
            }
            _ => bail!("网易云未确认登录，请重新扫码"),
        }
    }
    Ok(None)
}
fn parse_song(r: &V) -> Option<Song> {
    let s = if r["simpleSong"].is_object() {
        &r["simpleSong"]
    } else {
        r
    };
    let id = [&s["id"], &r["songId"], &r["id"]]
        .into_iter()
        .map(num)
        .find(|v| *v > 0)?;
    let ar = if s["ar"].is_array() {
        &s["ar"]
    } else {
        &s["artists"]
    };
    let (mut artists, artist_ids): (Vec<_>, Vec<_>) = list(ar)
        .iter()
        .filter(|v| !text(&v["name"]).is_empty())
        .map(|v| (text(&v["name"]), text(&v["id"])))
        .unzip();
    if artists.is_empty() && !text(&r["artist"]).is_empty() {
        artists.push(text(&r["artist"]))
    }
    let al = if s["al"].is_object() {
        &s["al"]
    } else {
        &s["album"]
    };
    let title = text(&s["name"]);
    let cover = first(al, &["picUrl", "cover"]);
    let cloud =
        r["simpleSong"].is_object() || r["sourceType"] == "cloud" || matches!(num(&s["t"]), 1 | 2);
    Some(Song {
        src: NET,
        id: id.to_string(),
        artists,
        artist_ids,
        album: text(&al["name"]),
        album_id: text(&al["id"]),
        title: if title.is_empty() {
            first(r, &["songName", "fileName"])
        } else {
            title
        },
        ms: num(&s["dt"])
            .max(num(&s["duration"]))
            .max(num(&r["songLength"])),
        cover: https(&if cover.is_empty() {
            text(&r["cover"])
        } else {
            cover
        }),
        cloud,
        number: if cloud { num(&r["songId"]) } else { 0 },
        ..Default::default()
    })
}
fn songs(rows: &V) -> Vec<Song> {
    list(rows).iter().filter_map(parse_song).collect()
}
fn cards(rows: &V, kind: Kind, owner: &str) -> Vec<Card> {
    list(rows)
        .iter()
        .filter(|p| num(&p["id"]) != 0)
        .map(|p| Card {
            src: NET,
            kind,
            id: text(&p["id"]),
            name: text(&p["name"]),
            cover: https(&first(p, &["coverImgUrl", "picUrl", "blurPicUrl"])),
            count: num(&p["trackCount"]).max(num(&p["size"])) as usize,
            owned: !owner.is_empty() && text(&p["userId"]) == owner,
            extra: String::new(),
        })
        .collect()
}
fn search(api: &Api, q: &str) -> Result<Vec<Song>> {
    let params = format!("s={}&type=1&offset=0&limit=50", enc(q));
    if let Ok(v) = get(api, &format!("cloudsearch/pc?{params}")) {
        let t = songs(&v["result"]["songs"]);
        if !t.is_empty() {
            return Ok(t);
        }
    }
    if let Ok((v, _)) = web(
        api,
        "cloudsearch/get/web",
        &json!({"s":q,"type":"1","limit":"50","offset":"0","total":"true","csrf_token":api.account.cookie("__csrf")}),
    ) {
        let t = songs(&v["result"]["songs"]);
        if !t.is_empty() {
            return Ok(t);
        }
    }
    let result = get(api, &format!("search/get/web?{params}"))?;
    let found = songs(&result["result"]["songs"]);
    let ids = found.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    Ok(if ids.is_empty() {
        found
    } else {
        details(api, &ids)
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or(found)
    })
}
fn details(api: &Api, ids: &[String]) -> Result<Vec<Song>> {
    let r = get(
        api,
        &format!("song/detail?ids={}", enc(&format!("[{}]", ids.join(",")))),
    )?;
    Ok(songs(&r["songs"]))
}
fn tracks(api: &Api, c: &Card) -> Result<Vec<Song>> {
    match c.kind {
        Kind::Daily => Ok(songs(
            &account(api, "v3/discovery/recommend/songs", json!({}))?["data"]["dailySongs"],
        )),
        Kind::Fm => Ok(songs(&account(api, "v1/radio/get", json!({}))?["data"])),
        Kind::Album => Ok(songs(
            &get(api, &format!("v1/album/{}", enc(&c.id)))?["songs"],
        )),
        Kind::Cloud => {
            let mut out = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for i in 0..400 {
                let r = account(api, "v1/cloud/get", json!({"limit":200,"offset":i*200}))?;
                let old = out.len();
                out.extend(
                    songs(&r["data"])
                        .into_iter()
                        .filter(|s| seen.insert(s.id.clone()))
                        .map(|mut s| {
                            s.cloud = true;
                            s
                        }),
                );
                if out.len() == old || r["hasMore"] == false || list(&r["data"]).len() < 200 {
                    break;
                }
            }
            Ok(out)
        }
        _ => {
            let root = get(
                api,
                &format!("v6/playlist/detail?id={}&n=200&s=0", enc(&c.id)),
            )?;
            let p = &root["playlist"];
            let mut map: HashMap<_, _> = songs(&p["tracks"])
                .into_iter()
                .map(|s| (s.id.clone(), s))
                .collect();
            let ids = list(&p["trackIds"])
                .iter()
                .map(|s| text(&s["id"]))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>();
            if ids.is_empty() {
                return Ok(songs(&p["tracks"]));
            }
            let missing = ids
                .iter()
                .filter(|id| !map.contains_key(*id))
                .cloned()
                .collect::<Vec<_>>();
            for batch in missing.chunks(100) {
                match details(api, batch) {
                    Ok(rows) => map.extend(rows.into_iter().map(|s| (s.id.clone(), s))),
                    Err(e) if map.is_empty() => return Err(e),
                    Err(_) => break,
                }
            }
            Ok(ids.iter().filter_map(|id| map.remove(id)).collect())
        }
    }
}
pub fn query(api: &Api, q: &Query) -> Result<PageData> {
    let a = &api.account;
    Ok(match q {
        Query::Discover(_) => {
            let mut rows = cards(
                &get(api, "personalized/playlist?limit=30")?["result"],
                Kind::List,
                "",
            );
            if a.signed_in() {
                let mut daily = Card::special(NET, Kind::Daily, "每日推荐");
                let mut fm = Card::special(NET, Kind::Fm, "私人 FM");
                if let Ok(t) = tracks(api, &daily) {
                    daily.count = t.len();
                    daily.cover = t.first().map(|s| s.cover.clone()).unwrap_or_default();
                    fm.cover = t.get(1).map(|s| s.cover.clone()).unwrap_or_default();
                }
                rows.splice(0..0, [daily, fm]);
            }
            PageData::Cards(rows)
        }
        Query::Charts(_) => PageData::Cards(cards(&get(api, "toplist")?["list"], Kind::Chart, "")),
        Query::Search(_, q) => PageData::Songs(search(api, q)?),
        Query::Songs(c) => PageData::Songs(tracks(api, c)?),
        Query::Library(_) => {
            let mut rows = vec![];
            if a.signed_in() {
                rows = cards(
                    &get(
                        api,
                        &format!("user/playlist/?uid={}&limit=1000&offset=0", enc(&a.id)),
                    )?["playlist"],
                    Kind::List,
                    &a.id,
                );
                if let Some(c) = rows.iter_mut().find(|c| c.owned) {
                    c.kind = Kind::Liked
                }
                rows.push(Card::special(NET, Kind::Cloud, "云盘"));
            }
            PageData::Cards(rows)
        }
        Query::Albums(_) => {
            let mut out = vec![];
            for i in 0..80 {
                let r = account(
                    api,
                    "album/sublist",
                    json!({"limit":100,"offset":100*i,"total":true}),
                )?;
                out.extend(cards(&r["data"], Kind::Album, ""));
                if r["hasMore"] != true || list(&r["data"]).len() < 100 {
                    break;
                }
            }
            PageData::Cards(out)
        }
        Query::Likes(_) => PageData::Likes(
            list(&account(api, "song/like/get", json!({"uid":a.id}))?["ids"])
                .iter()
                .map(text)
                .collect(),
        ),
        Query::Artist(ar) => {
            let mut info = ar.clone();
            if info.id.is_empty() || info.id == "0" {
                let root = get(
                    api,
                    &format!(
                        "cloudsearch/pc?s={}&type=100&offset=0&limit=10",
                        enc(&ar.name)
                    ),
                )?;
                let rows = list(&root["result"]["artists"]);
                info.id = text(
                    &rows
                        .iter()
                        .find(|x| x["name"] == ar.name)
                        .or_else(|| rows.first())
                        .context("未找到歌手")?["id"],
                );
            }
            let id = enc(&info.id);
            let root = get(api, &format!("v1/artist/{id}"))?;
            let mut albums = vec![];
            for i in 0..30 {
                let Ok(r) = get(
                    api,
                    &format!("artist/albums/{id}?limit=100&offset={}", 100 * i),
                ) else {
                    break;
                };
                albums.extend(cards(&r["hotAlbums"], Kind::Album, ""));
                if r["more"] != true || list(&r["hotAlbums"]).is_empty() {
                    break;
                }
            }
            PageData::Artist(Artist {
                info,
                image: https(&first(&root["artist"], &["picUrl", "img1v1Url"])),
                intro: text(&root["artist"]["briefDesc"]),
                songs: songs(&root["hotSongs"]),
                albums,
            })
        }
    })
}
pub fn like(api: &Api, s: &Song, on: bool) -> Result<()> {
    account(
        api,
        &format!("radio/like?alg=itembased&trackId={}&time=3", enc(&s.id)),
        json!({"trackId":s.id,"like":on}),
    )?;
    Ok(())
}
pub fn add(api: &Api, s: &Song, c: &Card) -> Result<()> {
    account(
        api,
        "playlist/manipulate/tracks",
        json!({"op":"add","pid":c.id,"trackIds":format!("[{}]",s.id),"imme":"true"}),
    )?;
    Ok(())
}

pub fn stream(api: &Api, s: &Song, quality: usize) -> Result<Stream> {
    let mut ids = vec![s.id.clone()];
    if s.cloud && s.number > 0 && s.number.to_string() != s.id {
        ids.insert(0, s.number.to_string())
    }
    let mut trial = None;
    for id in &ids {
        for level in &["lossless", "exhigh", "standard", "legacy"][2 - quality.min(2)..] {
            let r = if *level == "legacy" {
                get(
                    api,
                    &format!(
                        "song/enhance/player/url?ids={}&br=192000",
                        enc(&format!("[{id}]"))
                    ),
                )
            } else {
                desktop(
                    api,
                    "/api/song/enhance/player/url/v1",
                    json!({"ids":format!("[{id}]"),"level":level,"encodeType":if *level=="lossless"{"flac"}else{"mp3"}}),
                )
            };
            let Ok(root) = r else { continue };
            if matches!(code(&root["code"]), 301 | 405 | -462 | 429) {
                ok(root)?;
                continue;
            }
            let Some(row) = list(&root["data"])
                .iter()
                .find(|item| ids.contains(&text(&item["id"])))
            else {
                continue;
            };
            let url = text(&row["url"]);
            if url.is_empty() {
                continue;
            }
            if !matches!(
                text(&row["type"]).to_ascii_lowercase().as_str(),
                "" | "mp3" | "flac" | "ogg" | "vorbis" | "m4a" | "aac" | "wav"
            ) {
                continue;
            }
            let stream = Stream {
                url,
                preview: row["freeTrialInfo"].is_object(),
                quality: if row["type"] == "flac" {
                    "FLAC".into()
                } else {
                    format!("{}K", num(&row["br"]) / 1000)
                },
                gain_db: row["gain"].as_f64().map(|n| n as f32),
                peak: row["peak"].as_f64().map(|n| n as f32),
            };
            if !stream.preview {
                return Ok(stream);
            }
            if trial.is_none() {
                trial = Some(stream)
            }
        }
    }
    if let Some(p) = trial {
        return Ok(p);
    }
    ensure!(!s.cloud, "网易云暂时无法播放这首云盘歌曲");
    bail!("网易云未授予这首歌曲的播放权限，请检查账号或选择其他歌曲")
}
pub fn lyrics(api: &Api, s: &Song) -> Result<Lyrics> {
    if s.cloud && api.account.signed_in() {
        let id = if s.number > 0 {
            s.number.to_string()
        } else {
            s.id.clone()
        };
        if let Ok(r) = desktop(
            api,
            "/api/cloud/lyric/get",
            json!({"userId":api.account.id,"songId":id,"lv":-1,"kv":-1}),
        ) {
            let l = lyrics::netease(&r["data"]);
            if !l.is_empty() {
                return Ok(l);
            }
        }
    }
    let id = enc(&s.id);
    for path in [
        format!("song/lyric/v1?id={id}&cp=false&lv=0&kv=0&tv=0&rv=0&yv=0&ytv=0&yrv=0"),
        format!("song/lyric?id={id}&lv=-1&kv=-1&tv=-1&yv=-1"),
    ] {
        if let Ok(root) = get(api, &path) {
            let lines = lyrics::netease(&root);
            if !lines.is_empty() {
                return Ok(lines);
            }
        }
    }
    Ok(Vec::new())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_cloud() {
        let s=parse_song(&json!({"songId":234,"simpleSong":{"id":123,"name":"One","ar":[{"name":"A","id":201}],"al":{"name":"Album","id":12,"picUrl":"http://p1.music.126.net/x.png"},"dt":3010}})).unwrap();
        assert!(s.cloud);
        assert_eq!(s.id, "123");
        assert_eq!(s.number, 234);
        assert_eq!(s.ms, 3010);
        assert!(s.cover.starts_with("https://"));
    }
}
