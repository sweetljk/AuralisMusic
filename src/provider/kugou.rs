//! Kugou's public catalogue and the two QR session types used by AuralisMusic.
//! The token from the standard app QR is single-use. It is exchanged before saving.
use super::*;
use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use rand::Rng;
use std::collections::HashSet;

const KG: Source = Source::Kugou;
const WEB: &str = "NVPh5oo715z5DIWAeQlhMDsWXXQV4hwt";
const SALT: &str = "OIlwieks28dk2k092lksi2UIkp";
const LITE: &str = "LnT6xpN3khm36zse0QzvmgTZ3waWdRSA";
const QR: &str = "https://h5.kugou.com/apps/loginQRCode/html/index.html";
const MOB: &str = "https://mobileservice.kugou.com/api/v3/";
type Params = BTreeMap<String, String>;
fn params(obj: V) -> Params {
    obj.as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| (k.to_owned(), text(v)))
        .collect()
}
fn sign(p: &mut Params, key: &str, body: &str, upper: bool) {
    let mut s = key.to_string();
    for (k, v) in p.iter() {
        s.push_str(k);
        s.push('=');
        s.push_str(v)
    }
    s.push_str(body);
    s.push_str(key);
    let sig = md5(&s);
    p.insert(
        "signature".into(),
        if upper { sig.to_ascii_uppercase() } else { sig },
    );
}
fn random(set: &[u8], n: usize) -> String {
    let mut rng = rand::thread_rng();
    (0..n)
        .map(|_| set[rng.gen_range(0..set.len())] as char)
        .collect()
}
fn fallback(value: String, alt: impl FnOnce() -> String) -> String {
    if value.is_empty() {
        alt()
    } else {
        value
    }
}
fn img(s: &str) -> String {
    https(&s.replace("{size}", "400"))
}
fn dfid(api: &Api) -> String {
    fallback(api.account.cookie("kg_dfid").into(), || "-".into())
}
fn web(api: &Api, url: &str, lite: bool, values: V, post: bool) -> Result<(V, Cookies)> {
    let device = api.dev.guid.to_ascii_lowercase();
    let mut p = if lite {
        params(
            json!({"dfid":"-","mid":api.dev.mid(),"uuid":"-","appid":"3116","clientver":"11440","clienttime":now()/1000}),
        )
    } else {
        params(
            json!({"appid":"1014","srcappid":"2919","clientver":"20000","clienttime":now(),"mid":device,"uuid":device,"dfid":"-"}),
        )
    };
    p.extend(params(values));
    sign(&mut p, WEB, "", !lite);
    let req = api.req(url, post, true)?.query(&p);
    reply(if post {
        req.header("Content-Type", "application/x-www-form-urlencoded")
            .body("")
    } else {
        req
    })
}
fn checked(root: V) -> Result<V> {
    let code = first(&root, &["error_code", "err_code", "errcode"]);
    if code == "30020" {
        bail!("酷狗需要额外验证，请先在手机客户端完成验证")
    }
    if code == "20017" {
        bail!("酷狗登录已过期，请重新登录")
    }
    ensure!(
        num(&root["status"]) == 1,
        "酷狗音乐服务暂不可用（{}）",
        if code.is_empty() {
            "无状态码"
        } else {
            &code
        }
    );
    Ok(root)
}
fn exchange(api: &mut Api, id: &str, token: &str) -> Result<V> {
    use num_bigint::BigUint;
    const N:&str="B1B1EC76A1BBDBF0D18E8CD9A87E53FA3881E2F004C67C9DDA2CA677DBEFA3D61DF8463FE12D84FF4B4699E02C9D41CAB917F5A8FB9E35580C4BDF97763A0420A476295D763EE10174E6F9EBF7DF8A77BA5B20CDA4EE705DEF5BBA3C88567B9656E52C9CD5CD95CA735FF2D25F762B133273EEEB7B4F3EA8B6DA29040F3B67CD";
    let time = now();
    let key = random(b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ", 16);
    let digest = md5(&key);
    let aes =
        cbc::Encryptor::<aes::Aes256>::new_from_slices(digest.as_bytes(), &digest.as_bytes()[16..])
            .unwrap();
    let payload = hex::encode(
        aes.encrypt_padded_vec_mut::<Pkcs7>(json!({"token":token}).to_string().as_bytes()),
    );
    // The web endpoint expects metadata at the start of a fixed-width block.
    let meta = serde_json::to_vec(&json!({"clienttime_ms":time,"key":key}))?;
    let mut block = [0u8; 128];
    block[..meta.len()].copy_from_slice(&meta);
    let pk = BigUint::from_bytes_be(&block)
        .modpow(
            &65537u32.into(),
            &BigUint::parse_bytes(N.as_bytes(), 16).unwrap(),
        )
        .to_str_radix(16);
    let (result, c) = web(
        api,
        "https://loginservice.kugou.com/v1/login_by_token_get",
        false,
        json!({"clientver":20000,"clienttime":time/1000,"dev":"web","userid":id,"plat":4,"clienttime_ms":time,
            "pk":format!("{:0>width$}",pk,width=pk.len().div_ceil(4)*4),"params":payload}),
        true,
    )?;
    api.account.cookies.extend(c);
    Ok(checked(result)?["data"].take())
}
fn part(a: &Account, name: &str) -> String {
    let s = a
        .cookie("KuGoo")
        .split('&')
        .filter_map(|e| e.split_once('='))
        .find_map(|(k, v)| (k == name).then_some(v))
        .unwrap_or("");
    url::form_urlencoded::parse(format!("value={}", s.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}
pub fn login(api: &mut Api, session: &Login, lite: bool) -> Result<Option<Account>> {
    let args = if lite {
        json!({"appid":1001,"type":1,"plat":4,"qrcode_txt":format!("{QR}?appid=3116&"),"srcappid":2919})
    } else {
        json!({"clientver":1000,"type":1,"plat":4,"qrcode_txt":format!("{QR}?appid=1014&")})
    };
    let (v, c) = web(
        api,
        "https://login-user.kugou.com/v2/qrcode",
        lite,
        args,
        false,
    )?;
    api.account.cookies.extend(c);
    let data = checked(v)?["data"].take();
    let key = text(&data["qrcode"]);
    ensure!(!key.is_empty(), "酷狗未返回二维码");
    let image = text(&data["qrcode_img"])
        .strip_prefix("data:image/png;base64,")
        .and_then(|s| B64.decode(s).ok())
        .filter(|b| b.len() <= 1024 * 1024 && b.starts_with(b"\x89PNG"));
    session.post(LoginEvent::Qr(match image {
        Some(v) => v,
        None => qr_code(&format!("{QR}?qrcode={}", enc(&key)))?,
    }));
    while session.wait() {
        let args = if lite {
            json!({"plat":4,"appid":3116,"srcappid":2919,"qrcode":key,"dev":api.dev.dev})
        } else {
            json!({"clientver":1000,"plat":4,"qrcode":key})
        };
        let (v, c) = web(
            api,
            "https://login-user.kugou.com/v2/get_userinfo_qrcode",
            lite,
            args,
            false,
        )?;
        api.account.cookies.extend(c);
        let state = checked(v)?["data"].take();
        match num(&state["status"]) {
            1 => continue,
            2 => session.post(LoginEvent::Scanned),
            4 if session.active() => {
                let info = state
                    .get("userinfo")
                    .or_else(|| state.get("user_info"))
                    .unwrap_or(&state);
                let read = |names: &[&str]| fallback(first(info, names), || first(&state, names));
                let mut id = read(&["userid"]);
                let mut token = read(&["token"]);
                ensure!(
                    !id.is_empty() && !token.is_empty(),
                    "扫码返回的用户信息不完整"
                );
                let data = if lite {
                    V::Null
                } else {
                    exchange(api, &id, &token)?
                };
                if !lite {
                    token = fallback(part(&api.account, "t"), || text(&data["token"]));
                    id = fallback(part(&api.account, "KugooID"), || id);
                }
                let name = fallback(text(&data["nickname"]), || read(&["nickname"]));
                let avatar = img(&fallback(text(&data["pic"]), || read(&["pic", "picurl"])));
                return Ok(Some(Account {
                    src: KG,
                    id,
                    name,
                    token,
                    avatar,
                    lite,
                    cookies: std::mem::take(&mut api.account.cookies),
                    ..Default::default()
                }));
            }
            _ => return Ok(None),
        }
    }
    Ok(None)
}
fn gateway(api: &Api, path: &str, values: V, body: V, router: &str) -> Result<V> {
    let a = &api.account;
    let lite = a.lite;
    let d = api.dev.guid.to_ascii_lowercase();
    let mid = if lite {
        api.dev.mid()
    } else {
        u128::from_str_radix(&md5(&d), 16).unwrap().to_string()
    };
    let private = path.starts_with("/cloudlist.service/");
    let route = if private {
        path.trim_start_matches("/cloudlist.service")
            .replace("/v8/get_all_list", "/v7/get_all_list")
    } else {
        path.into()
    };
    let mut p = params(
        json!({"appid":if lite{3116}else{1005},"clientver":if lite{11440}else{20489},"clienttime":now()/1000,
        "dfid":if lite{"-".into()}else{dfid(api)},"mid":mid,"uuid":if lite{"-"}else{&d},
        "userid":if a.id.is_empty(){"0"}else{&a.id},"token":a.token}),
    );
    let (salt, ua) = if lite {
        (LITE, "Android15-1070-11083-46-0-DiscoveryDRADProtocol-wifi")
    } else if private {
        let ms = now();
        p.extend(params(
            json!({"appid":1014,"clientver":20000,"srcappid":2919,"clienttime":ms,"uuid":ms,
                "mid":fallback(a.cookie("kg_mid").into(),||d.clone())}),
        ));
        (WEB, UA)
    } else {
        (SALT, "Android15-AndroidPhone-20489-46-0-wifi")
    };
    p.extend(params(values));
    let content = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    sign(&mut p, salt, &content, false);
    let mut req = api
        .req(
            &format!("https://gateway.kugou.com{route}"),
            !content.is_empty(),
            true,
        )?
        .query(&p)
        .header("User-Agent", ua)
        .header("mid", &p["mid"])
        .header("dfid", &p["dfid"])
        .header("clienttime", &p["clienttime"])
        .header("kg-rc", "1")
        .header("kg-rec", "1")
        .header("kg-thash", "5d816a0")
        .header("kg-rf", "B9EDA08A64250DEFFBCADDEE00F8F25F");
    if !content.is_empty() {
        req = req.header("Content-Type", "application/json").body(content)
    }
    let router = if private {
        "cloudlist.service.kugou.com"
    } else {
        router
    };
    if !router.is_empty() {
        req = req.header("x-router", router)
    }
    let mut v = checked(json_reply(req)?)?;
    if v["data"].is_object() {
        Ok(v["data"].take())
    } else {
        Ok(v)
    }
}
fn clean(s: String) -> String {
    s.replace("<em>", "")
        .replace("</em>", "")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .trim()
        .to_owned()
}
fn track(v: &V) -> Option<Song> {
    let audio = &v["audio_info"];
    let al = v.get("album_info").unwrap_or(&v["albumInfo"]);
    let id = [
        first(
            v,
            &[
                "hash",
                "Hash",
                "filehash",
                "FileHash",
                "fileHash",
                "audio_hash",
                "audioHash",
            ],
        ),
        text(&audio["hash_128"]),
        text(&audio["hash"]),
    ]
    .into_iter()
    .find(|h| h.len() == 32 && h.bytes().all(|c| c.is_ascii_hexdigit()))?
    .to_ascii_uppercase();
    let filename = first(v, &["filename", "FileName", "name", "fileName"]);
    let (by, name) = filename.split_once(" - ").unwrap_or(("", &filename));
    let title = clean(fallback(
        first(
            v,
            &[
                "songname",
                "SongName",
                "songName",
                "audio_name",
                "ori_audio_name",
            ],
        ),
        || name.into(),
    ));
    if title.is_empty() {
        return None;
    }
    let mut artists = vec![];
    let mut artist_ids = vec![];
    for k in ["singerinfo", "authors"] {
        for t in list(&v[k]) {
            let artist = clean(first(t, &["name", "author_name"]));
            if !artist.is_empty() {
                artists.push(artist);
                artist_ids.push(first(t, &["id", "author_id"]))
            }
        }
        if !artists.is_empty() {
            break;
        }
    }
    if artists.is_empty() {
        artists = fallback(first(v, &["singername", "SingerName", "Singer"]), || {
            by.into()
        })
        .split('、')
        .map(|s| clean(s.into()))
        .filter(|s| !s.is_empty())
        .collect()
    }
    let mut ms = first(v, &["timelen", "timeLen", "timelength"])
        .parse::<u64>()
        .unwrap_or(0);
    if ms == 0 {
        let len = first(v, &["time_length", "duration", "timeLength", "Duration"])
            .parse::<u64>()
            .unwrap_or(0);
        ms = if len < 10000 { len * 1000 } else { len }
    }
    let cover = img(&fallback(
        first(
            v,
            &[
                "imgurl",
                "album_sizable_cover",
                "sizable_cover",
                "Image",
                "image",
                "cover",
            ],
        ),
        || text(&v["trans_param"]["union_cover"]),
    ));
    let album_id = fallback(first(v, &["album_id", "albumId", "AlbumID"]), || {
        first(al, &["album_id", "albumId"])
    });
    let album = clean(fallback(
        first(v, &["album_name", "albumName", "AlbumName"]),
        || first(al, &["album_name", "albumName"]),
    ));
    let media = fallback(
        first(v, &["album_audio_id", "albumAudioId", "mixsongid"]),
        || text(&v["base"]["album_audio_id"]),
    );
    Some(Song {
        src: KG,
        id,
        title,
        artists,
        artist_ids,
        cover,
        ms,
        album,
        album_id,
        media,
        number: num(&v["fileid"]),
        ..Default::default()
    })
}
fn tracks(v: &V) -> Vec<Song> {
    let mut seen = HashSet::new();
    list(v)
        .iter()
        .filter_map(track)
        .filter(|s| seen.insert(s.id.clone()))
        .collect()
}
fn mobile(api: &Api, path: &str) -> Result<V> {
    let v = json_reply(
        api.req(&format!("{MOB}{path}"), false, false)?
            .header(REFERER, "https://m.kugou.com/"),
    )?;
    Ok(checked(v)?["data"].take())
}
fn cards(data: &V, kind: Kind) -> Vec<Card> {
    let mut seen = HashSet::new();
    list(&data["info"])
        .iter()
        .filter_map(|v| {
            let id = first(v, &["rankid", "specialid", "albumid"]);
            if id.is_empty() || id == "0" || !seen.insert(id.clone()) {
                return None;
            }
            let name = clean(first(v, &["rankname", "specialname", "albumname"]));
            Some(Card {
                src: KG,
                id,
                kind,
                name,
                count: first(v, &["count", "songcount"])
                    .parse()
                    .unwrap_or_default(),
                cover: img(&text(&v["imgurl"])),
                ..Default::default()
            })
        })
        .collect()
}
fn library(api: &Api, albums: bool) -> Result<Vec<Card>> {
    let a = &api.account;
    if !a.signed_in() {
        return Ok(vec![]);
    }
    let mut out = vec![];
    let mut seen = HashSet::new();
    for page in 1..=200 {
        let data = gateway(
            api,
            "/cloudlist.service/v8/get_all_list",
            json!({"plat":1}),
            json!({"userid":a.id.parse::<u64>()?,"token":a.token,"total_ver":0,"type":2,"page":page,"pagesize":50}),
            "",
        )?;
        let rows = list(&data["info"]);
        let last = seen.len();
        for row in rows {
            let id = text(&row["listid"]);
            if num(&row["is_del"]) == 1 || id.is_empty() || !seen.insert(id.clone()) {
                continue;
            }
            let owned = num(&row["type"]) == 0;
            let album = !owned && !list(&row["authors"]).is_empty();
            if albums != album {
                continue;
            }
            out.push(Card {
                src: KG,
                id,
                name: clean(text(&row["name"])),
                cover: img(&text(&row["pic"])),
                kind: if num(&row["is_def"]) == 2 {
                    Kind::Liked
                } else if album {
                    Kind::Album
                } else {
                    Kind::List
                },
                count: num(&row["count"]) as usize,
                owned,
                extra: a.id.clone(),
            });
        }
        let total = num(&data["list_count"]) + num(&data["collect_count"]);
        if rows.len() < 50 || last == seen.len() || total > 0 && seen.len() as u64 >= total {
            break;
        }
    }
    out.sort_by_key(|c| {
        if c.kind == Kind::Liked {
            0
        } else if c.owned {
            1
        } else {
            2
        }
    });
    if !albums {
        out.push(Card::special(KG, Kind::Cloud, "酷狗云盘"))
    }
    Ok(out)
}
fn new_releases(api: &Api) -> Result<Vec<Song>> {
    let (b, _) = send(api.req("https://www.kugou.com/", false, false)?)?;
    let document = String::from_utf8_lossy(&b);
    let section = document
        .split("新歌首发新")
        .nth(1)
        .and_then(|v| v.split("<!--").next())
        .unwrap_or_default();
    let mut out = vec![];
    let mut seen = HashSet::new();
    for m in regex::Regex::new(r#"dataobj=['"]([^'"]*)['"]"#)?.captures_iter(section) {
        let s = m[1]
            .replace("&#34;", "\"")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&apos;", "'")
            .replace("&amp;", "&");
        if let Ok(v) = serde_json::from_str::<V>(&s) {
            out.extend(tracks(&v).into_iter().filter(|s| seen.insert(s.id.clone())))
        }
    }
    Ok(out)
}

fn songs(api: &Api, c: &Card) -> Result<Vec<Song>> {
    let a = &api.account;
    if c.kind == Kind::Cloud {
        return cloud(api);
    }
    if c.kind == Kind::Daily {
        let d = gateway(
            api,
            "/everyday_song_recommend",
            V::Null,
            json!({"platform":"android","userid":a.id}),
            "everydayrec.service.kugou.com",
        )?;
        return Ok(tracks(&d["song_list"]));
    }
    if c.id == "new" {
        return new_releases(api);
    }
    let mut result = vec![];
    let mut seen = HashSet::new();
    let private = !c.extra.is_empty();
    if private {
        ensure!(
            a.signed_in() && c.extra == a.id,
            "请登录对应的酷狗账号后重新打开歌单"
        )
    }
    let id = c.id.parse::<u64>()?;
    let mut received = 0;
    for page in 1..=200 {
        let (data, size) = if private {
            (
                gateway(
                    api,
                    "/cloudlist.service/v4/get_list_all_file",
                    json!({"plat":1}),
                    json!({"userid":a.id.parse::<u64>()?,"token":a.token,"listid":id,"area_code":1,"show_relate_goods":0,
                "allplatform":1,"show_cover":1,"type":0,"page":page,"pagesize":50}),
                    "",
                )?,
                50,
            )
        } else if c.kind == Kind::Chart {
            (
                gateway(
                    api,
                    "/ocean/v6/rank/song",
                    json!({"rankid":id,"page":page,"pagesize":50}),
                    V::Null,
                    "",
                )?,
                50,
            )
        } else if c.kind == Kind::Album {
            (
                mobile(
                    api,
                    &format!("album/song?albumid={id}&page={page}&pagesize=100"),
                )?,
                100,
            )
        } else {
            (
                mobile(
                    api,
                    &format!(
                        "special/song?specialid={id}&page={page}&pagesize=300&plat=2&version=8000"
                    ),
                )?,
                300,
            )
        };
        let rows = list(&data["info"]);
        let last = result.len();
        received += rows.len();
        let total = first(&data, &["total", "count"])
            .parse::<usize>()
            .unwrap_or(0);
        for v in rows {
            let Some(mut s) = track(v) else { continue };
            if !seen.insert(s.id.clone()) {
                continue;
            }
            if s.cover.is_empty() && c.kind == Kind::Album {
                s.cover = c.cover.clone()
            }
            result.push((text(&v["sort"]).parse::<i64>().ok(), s))
        }
        if rows.is_empty()
            || last == result.len()
            || total > 0 && received >= total
            || total == 0 && rows.len() < size
        {
            break;
        }
    }
    if private {
        result.reverse();
        if result.iter().all(|r| r.0.is_some()) {
            result.sort_by_key(|r| r.0)
        }
    }
    Ok(result.into_iter().map(|v| v.1).collect())
}
fn artist(api: &Api, a: &ArtistRef) -> Result<Artist> {
    let mut id = a.id.parse::<u64>().unwrap_or(0);
    if id == 0 {
        let d=api.public(&format!("https://msearchretry.kugou.com/api/v3/search/singer?format=json&page=1&pagesize=10&keyword={}",enc(&a.name)))?;
        let rows = list(&d["data"]);
        id = rows
            .iter()
            .find(|t| text(&t["singername"]).eq_ignore_ascii_case(&a.name))
            .or_else(|| rows.first())
            .map(|t| num(&t["singerid"]))
            .unwrap_or_default()
    }
    ensure!(id != 0, "未找到歌手");
    let d = mobile(api, &format!("singer/info?singerid={id}"))?;
    let songs = tracks(
        &mobile(
            api,
            &format!("singer/song?singerid={id}&page=1&pagesize=50"),
        )?["info"],
    );
    let mut albums = Vec::new();
    for page in 1..=3 {
        let Ok(ds) = mobile(
            api,
            &format!("singer/album?singerid={id}&page={page}&pagesize=100"),
        ) else {
            break;
        };
        albums.extend(cards(&ds, Kind::Album));
        if albums.len() as u64 >= num(&ds["total"]) {
            break;
        }
    }
    Ok(Artist {
        info: ArtistRef {
            src: KG,
            id: id.to_string(),
            name: clean(text(&d["singername"])),
        },
        image: img(&text(&d["imgurl"])),
        intro: first(&d, &["intro", "profile"]),
        songs,
        albums,
    })
}
fn liked(api: &Api) -> Result<Card> {
    library(api, false)?
        .into_iter()
        .find(|c| c.kind == Kind::Liked)
        .context("未找到酷狗「我喜欢」歌单")
}
pub fn query(api: &Api, q: &Query) -> Result<PageData> {
    Ok(match q {
        Query::Search(_, s) => {
            let v=api.public(&format!("https://msearchretry.kugou.com/api/v3/search/song?format=json&page=1&pagesize=40&showtype=1&keyword={}",enc(s)))?;
            PageData::Songs(tracks(&checked(v)?["data"]["info"]))
        }
        Query::Discover(_) => {
            let mut rows = vec![];
            if api.account.signed_in() {
                rows.push(Card::special(KG, Kind::Daily, "每日推荐"))
            }
            if let Ok(new) = new_releases(api) {
                if let Some(s) = new.first() {
                    rows.push(Card {
                        src: KG,
                        id: "new".into(),
                        name: "酷狗新歌首发".into(),
                        cover: s.cover.clone(),
                        count: new.len(),
                        ..Default::default()
                    })
                }
            }
            match mobile(
                api,
                "category/special?plat=0&page=1&pagesize=30&sort=2&categoryid=0&withsong=1",
            ) {
                Ok(d) => rows.extend(cards(&d, Kind::List)),
                Err(e) if rows.is_empty() => return Err(e),
                _ => {}
            }
            PageData::Cards(rows)
        }
        Query::Charts(_) => {
            let d = gateway(
                api,
                "/ocean/v6/rank/list",
                json!({"plat":2,"withsong":1,"parentid":0}),
                V::Null,
                "",
            )
            .or_else(|_| mobile(api, "rank/list?plat=2&withsong=1&parentid=0"))?;
            PageData::Cards(cards(&d, Kind::Chart))
        }
        Query::Library(_) => PageData::Cards(library(api, false)?),
        Query::Albums(_) => PageData::Cards(library(api, true)?),
        Query::Songs(c) => PageData::Songs(songs(api, c)?),
        Query::Artist(a) => PageData::Artist(artist(api, a)?),
        Query::Likes(_) => PageData::Likes(
            songs(api, &liked(api)?)?
                .into_iter()
                .map(|s| s.id)
                .collect(),
        ),
    })
}
pub fn like(api: &Api, s: &Song, on: bool) -> Result<()> {
    let c = liked(api)?;
    if on {
        return add(api, s, &c);
    }
    let fid = songs(api, &c)?
        .iter()
        .find(|t| t.id == s.id)
        .map(|t| t.number)
        .unwrap_or_default();
    ensure!(fid > 0, "请刷新「我喜欢」后重试");
    let a = &api.account;
    gateway(
        api,
        "/cloudlist.service/v4/delete_songs",
        V::Null,
        json!({"listid":c.id.parse::<u64>()?,"userid":a.id.parse::<u64>()?,"data":[{"fileid":fid}],"type":0,"token":a.token,"list_ver":0}),
        "",
    )?;
    Ok(())
}
pub fn add(api: &Api, s: &Song, c: &Card) -> Result<()> {
    let a = &api.account;
    ensure!(
        a.id == c.extra && a.signed_in() && c.owned,
        "请重新打开自己的歌单"
    );
    let name = if s.artists.is_empty() {
        s.title.clone()
    } else {
        format!("{} - {}", s.artists.join("、"), s.title)
    };
    let row = json!({"number":1,"name":name,"hash":s.id,"size":0,"sort":0,"timelen":0,"bitrate":0,"album_id":s.album_id.parse::<u64>().unwrap_or(0),"mixsongid":s.media.parse::<u64>().unwrap_or(0)});
    gateway(
        api,
        "/cloudlist.service/v6/add_song",
        json!({"last_time":now()/1000,"last_area":"gztx"}),
        json!({"userid":a.id.parse::<u64>()?,"token":a.token,"listid":c.id.parse::<u64>()?,"list_ver":0,"type":0,"slow_upload":1,"scene":"false;null","data":[row]}),
        "",
    )?;
    Ok(())
}
fn candidate(data: &V, s: &Song, quality: &str) -> Option<Stream> {
    let fmt = first(data, &["extName", "extname"]).to_ascii_lowercase();
    if !matches!(
        fmt.as_str(),
        "" | "mp3" | "flac" | "ogg" | "vorbis" | "m4a" | "aac" | "wav"
    ) {
        return None;
    }
    let mut ms = num(&data["timelength"]);
    if ms == 0 {
        ms = num(&data["timeLength"]).saturating_mul(1000)
    }
    let gain_db = text(&data["volume"])
        .parse::<f32>()
        .ok()
        .filter(|f| f.is_finite());
    let peak = text(&data["volume_peak"])
        .parse::<f32>()
        .ok()
        .map(|p| 10f32.powf(p / 20.))
        .filter(|p| p.is_finite());
    for k in ["play_url", "url", "backup_url"] {
        let values = if data[k].is_array() {
            list(&data[k]).iter().map(text).collect()
        } else {
            vec![text(&data[k])]
        };
        for v in values {
            let url = v.split(",http").next().unwrap_or("").trim();
            if Url::parse(url).is_ok_and(|u| safe_media(&u)) {
                return Some(Stream {
                    url: url.into(),
                    preview: ms > 0 && ms.saturating_add(5000) < s.ms,
                    quality: if fmt == "flac" { "FLAC" } else { quality }.into(),
                    gain_db,
                    peak,
                });
            }
        }
    }
    None
}
fn app_url(api: &Api, s: &Song, quality: &str, meta: bool) -> Result<V> {
    let a = &api.account;
    let hash = s.id.to_ascii_lowercase();
    let (mid, salt, app) = if a.lite {
        (api.dev.mid(), "185672dd44712f60bb1736df5a377e82", "3116")
    } else {
        (
            u128::from_str_radix(&md5(&api.dev.guid.to_ascii_lowercase()), 16)?.to_string(),
            "57ae12eb6890223e355ccfcb74edf70d",
            "1005",
        )
    };
    let key = md5(&format!("{hash}{salt}{app}{mid}{}", a.id));
    let mut p = json!({"key":key,"hash":hash,"clientver":"11430","quality":quality,"area_code":1,"ssa_flag":"is_fromtrack","version":11430,
        "album_id":if !meta||s.album_id.is_empty(){"0"}else{&s.album_id},"album_audio_id":if a.lite||!meta||s.media.is_empty(){"0"}else{&s.media},
        "page_id":if a.lite{967177915}else{151369488},"ppage_id":if a.lite{"356753938,823673182,967485191"}else{"463467626,350369493,788954147"},
        "behavior":"play","pid":if a.lite{411}else{2},"cmd":26,"pidversion":3001,"IsFreePart":0,"cdnBackup":1,"module":""});
    if a.lite {
        p["dfid"] = json!(random(
            b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
            24
        ))
    }
    gateway(api, "/v5/url", p, V::Null, "trackercdn.kugou.com")
}
pub fn stream(api: &Api, s: &Song, quality: usize) -> Result<Stream> {
    ensure!(
        s.id.len() == 32 && s.id.bytes().all(|b| b.is_ascii_hexdigit()),
        "酷狗歌曲编号无效"
    );
    let a = &api.account;
    let hash = s.id.to_ascii_lowercase();
    if s.cloud {
        ensure!(a.signed_in(), "请登录酷狗账号以播放云盘歌曲");
        let key = md5(&format!(
            "musicclound{hash}20026ebd1ac3134c880bda6a2194537843caa0162e2e7"
        ));
        let data = gateway(
            api,
            "/bsstrackercdngz/v2/query_musicclound_url",
            json!({"hash":hash,"ssa_flag":"is_fromtrack","version":20102,"ssl":0,"album_audio_id":0,
            "pid":20026,"audio_id":0,"kv_id":2,"key":key,"bucket":"musicclound","name":"","with_res_tag":0}),
            V::Null,
            "",
        )?;
        return candidate(&data, s, "云盘").context("无法取得云盘文件");
    }
    let mut trial = None;
    if a.signed_in() {
        for quality in &["flac", "320", "128"][2 - quality.min(2)..] {
            let mut options = vec![true];
            if !a.lite && (!s.album_id.is_empty() || !s.media.is_empty()) {
                options.push(false)
            }
            for meta in options {
                let r = if *quality == "128" && !a.lite {
                    web(api,"https://wwwapi.kugou.com/play/songinfo",false,json!({"hash":s.id,"album_id":if meta{&s.album_id}else{""},"platid":4,"userid":a.id,"token":a.token,"dfid":dfid(api)}),false)
                        .and_then(|(v,_)|Ok(checked(v)?["data"].take()))
                } else {
                    app_url(api, s, quality, meta)
                };
                match r {
                    Ok(data) => {
                        if let Some(stream) = candidate(&data, s, &format!("{quality}K")) {
                            if !stream.preview {
                                return Ok(stream);
                            }
                            trial.get_or_insert(stream);
                        }
                    }
                    Err(e) if e.to_string().contains("额外验证") => return Err(e),
                    _ => {}
                }
            }
        }
    }
    trial.context("酷狗没有返回可播放的音频，请检查账号或选择其他歌曲")
}
pub fn lyrics(api: &Api, s: &Song) -> Result<Lyrics> {
    let r = api.public(&format!(
        "https://lyrics.kugou.com/search?ver=1&man=yes&client=pc&hash={}&duration={}",
        enc(&s.id),
        s.ms
    ))?;
    let Some(c) = list(&r["candidates"]).first() else {
        return Ok(vec![]);
    };
    for fmt in ["krc", "lrc"] {
        let Ok(r)=api.public(&format!("https://lyrics.kugou.com/download?ver=1&client=pc&fmt={fmt}&charset=utf8&id={}&accesskey={}",enc(&text(&c["id"])),enc(&text(&c["accesskey"]))))else{continue};
        let Ok(b) = B64.decode(text(&r["content"])) else {
            continue;
        };
        let l = if fmt == "krc" {
            lyrics::krc(&b)
        } else {
            lyrics::lrc(&String::from_utf8_lossy(&b))
        };
        if !l.is_empty() {
            return Ok(l);
        }
    }
    Ok(vec![])
}

fn cloud(api: &Api) -> Result<Vec<Song>> {
    use rsa::{pkcs8::DecodePublicKey, Pkcs1v15Encrypt, RsaPublicKey};
    let a = &api.account;
    ensure!(a.signed_in(), "请先登录酷狗");
    let (app, version, salt, spki) = if a.lite {
        ("3116","11440",LITE,"MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDECi0Np2UR87scwrvTr72L6oO01rBbbBPriSDFPxr3Z5syug0O24QyQO8bg27+0+4kBzTBTBOZ/WWU0WryL1JSXRTXLgFVxtzIY41Pe7lPOgsfTCn5kZcvKhYKJesKnnJDNr5/abvTGf+rHG3YRwsCHcQ08/q6ifSioBszvb3QiwIDAQAB")
    } else {
        ("1005","20489",SALT,"MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDIAG7QOELSYoIJvTFJhMpe1s/gbjDJX51HBNnEl5HXqTW6lQ7LC8jr9fWZTwusknp+sVGzwd40MwP6U5yDE27M/X1+UR4tvOGOqp94TJtQ1EPnWGWXngpeIW5GxoQGao1rmYWAu6oi1z9XkChrsUdC6DJE5E221wf/4WLFxwAtRQIDAQAB")
    };
    let public = RsaPublicKey::from_public_key_der(&B64.decode(spki)?)?;
    let mut out = vec![];
    let mut seen = HashSet::new();
    for page in 1..=200 {
        let key = random(b"abcdefghijklmnopqrstuvwxyz", 6);
        let time = now() / 1000;
        let mid = api.dev.mid();
        let payload =
            serde_json::to_vec(&json!({"aes":key,"uid":a.id.parse::<u64>()?,"token":a.token}))?;
        let seal = hex::encode_upper(
            public
                .encrypt(&mut rand::rngs::OsRng, Pkcs1v15Encrypt, &payload)
                .map_err(|_| anyhow!("云盘请求失败，请重新登录酷狗"))?,
        );
        let args = params(
            json!({"clienttime":time,"mid":mid,"key":md5(&format!("{app}{salt}{version}{time}")),"clientver":version,"appid":app,"p":seal}),
        );
        let digest = md5(&key);
        let (k, iv) = digest.as_bytes().split_at(16);
        let body = cbc::Encryptor::<aes::Aes128>::new_from_slices(k, iv)
            .unwrap()
            .encrypt_padded_vec_mut::<Pkcs7>(
                json!({"page":page,"pagesize":100,"getkmr":1})
                    .to_string()
                    .as_bytes(),
            );
        let (bytes, _) = send(
            api.req("https://mcloudservice.kugou.com/v1/get_list", true, true)?
                .query(&args)
                .header(
                    "User-Agent",
                    format!("Android15-AndroidPhone-{version}-46-0-wifi"),
                )
                .header("Content-Type", "application/octet-stream")
                .header("mid", mid)
                .header("clienttime", time)
                .header("dfid", "-")
                .body(body),
        )?;
        let raw = cbc::Decryptor::<aes::Aes128>::new_from_slices(k, iv)
            .unwrap()
            .decrypt_padded_vec_mut::<Pkcs7>(&bytes)
            .map_err(|_| anyhow!("云盘请求失败，请重新登录酷狗"))?;
        let v = parse_json(&raw)?;
        fn items(v: &V) -> Option<&[V]> {
            if v.is_array() {
                return Some(list(v));
            }
            if !v.is_object() {
                return None;
            }
            ["list", "lists", "info", "songs", "data"]
                .iter()
                .find_map(|k| items(&v[*k]))
        }
        let rows = items(&v).context("酷狗云盘暂不可用")?;
        let prev = out.len();
        for row in rows {
            if let Some(mut s) = track(row) {
                if seen.insert(s.id.clone()) {
                    s.cloud = true;
                    out.push(s)
                }
            }
        }
        if rows.len() < 100 || out.len() == prev {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aliases_and_invalid_hash() {
        let sample=track(&json!({"audio_info":{"hash_128":"0123456789abcdef0123456789abcdef"},"filename":"歌手 - 曲名","duration":125,"album_info":{"album_id":42}})).unwrap();
        assert_eq!(sample.title, "曲名");
        assert_eq!(sample.artist(), "歌手");
        assert_eq!(sample.ms, 125000);
        assert_eq!(sample.album_id, "42");
        assert!(track(&json!({"hash":"invalid"})).is_none());
    }
}
