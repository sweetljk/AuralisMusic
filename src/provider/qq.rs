use super::*;
const QQ: Source = Source::Qq;
const ENDPOINT: &str = "https://u.y.qq.com/cgi-bin/musicu.fcg";
#[derive(Debug)]
struct ServiceStatus(i64);
impl std::fmt::Display for ServiceStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "QQ 音乐暂时无法完成请求（{}）", self.0)
    }
}
impl std::error::Error for ServiceStatus {}

fn suggestions_available(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<ServiceStatus>(),
        Some(ServiceStatus(2001))
    )
}

fn hash33(key: &str) -> u32 {
    key.encode_utf16()
        .fold(5381u32, |h, c| h.wrapping_mul(33).wrapping_add(c as u32))
        & 0x7fffffff
}
pub(super) fn request(api: &Api, module: &str, method: &str, param: V, mut comm: V) -> Result<V> {
    let a = &api.account;
    if a.signed_in() {
        comm["uin"] = json!(a.id);
        comm["authst"] = json!(a.token);
        comm["g_tk"] = json!(hash33(&a.token));
        comm["tmeLoginType"] = json!(a.login_type);
    }
    let payload = json!({"comm":comm,"req_0":{"module":module,"method":method,"param":param}});
    let mut root = json_reply(
        api.req(ENDPOINT, true, true)?
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(payload.to_string()),
    )?;
    let b = &root["req_0"];
    let status = if code(&root["code"]) != 0 {
        code(&root["code"])
    } else {
        code(&b["code"])
    };
    match status {
        0 => ensure!(
            b["data"].is_object() && !b["code"].is_null(),
            "QQ 音乐响应不完整"
        ),
        20279 => bail!("QQ 音乐已达设备上限，请在手机上移除闲置设备"),
        104604 => bail!("请求过于频繁，请稍后再试"),
        1000 | 104400 | 104401 => bail!("请重新登录 QQ 音乐"),
        n => bail!(ServiceStatus(n)),
    }
    Ok(root["req_0"]["data"].take())
}
pub(super) fn cgi(api: &Api, module: &str, method: &str, param: V) -> Result<V> {
    request(api, module, method, param, json!({"ct":19,"cv":2201}))
}
fn clean(s: String) -> String {
    s.replace("&amp;", "&")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("<em>", "")
        .replace("</em>", "")
}
fn cover(mid: &str) -> String {
    if mid.is_empty() {
        return String::new();
    }
    format!(
        "https://y.gtimg.cn/music/photo_new/T002R500x500M000{}.jpg",
        enc(mid)
    )
}
fn valid(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())
}
fn track(r: &V) -> Option<Song> {
    let t = if r["songInfo"].is_object() {
        &r["songInfo"]
    } else {
        r
    };
    let id = first(t, &["songmid", "mid"]);
    if !valid(&id) {
        return None;
    }
    let mut album_id = text(&t["albummid"]);
    if album_id.is_empty() {
        album_id = text(&t["album"]["mid"])
    }
    let album = if t["album"].is_object() {
        first(&t["album"], &["name", "title"])
    } else {
        text(&t["albumname"])
    };
    let mut media = first(t, &["strMediaMid", "media_mid"]);
    if media.is_empty() {
        media = text(&t["file"]["media_mid"])
    }
    if !valid(&media) {
        media = id.clone()
    }
    let (artists, artist_ids) = list(&t["singer"])
        .iter()
        .map(|x| (clean(text(&x["name"])), text(&x["mid"])))
        .unzip();
    let number = num(&t["id"]).max(num(&t["songid"]));
    Some(Song {
        src: QQ,
        id,
        title: clean(first(t, &["songname", "title", "name"])),
        artists,
        artist_ids,
        cover: cover(&album_id),
        media,
        album_id,
        number,
        ms: num(&t["interval"]) * 1000,
        album: clean(album),
        ..Default::default()
    })
}
fn playlist(p: &V, owned: bool) -> Option<Card> {
    let dir = num(&p["dirId"]).max(num(&p["dirid"]));
    let id = if num(&p["tid"]) > 0 {
        num(&p["tid"])
    } else {
        num(&p["id"])
    };
    let liked = owned && dir == 201;
    if id == 0 && !liked {
        return None;
    }
    let mut cover = first(p, &["picurl", "picUrl", "logo", "bigpicUrl"]);
    if cover.is_empty() {
        cover = first(&p["cover"], &["default_url", "medium_url"])
    }
    let name = clean(first(p, &["title", "dirName", "name"]));
    Some(Card {
        src: QQ,
        id: id.to_string(),
        kind: if liked { Kind::Liked } else { Kind::List },
        owned,
        extra: dir.to_string(),
        name: if name.is_empty() && liked {
            "我喜欢".into()
        } else {
            name
        },
        count: first(p, &["song_cnt", "songNum", "songnum"])
            .parse()
            .unwrap_or(0),
        cover: https(&cover),
    })
}
fn album(p: &V) -> Option<Card> {
    let id = first(p, &["albumMid", "mid", "albummid", "pmid"]);
    if !valid(&id) {
        return None;
    }
    Some(Card {
        src: QQ,
        kind: Kind::Album,
        name: clean(first(p, &["albumName", "name", "albumname", "title"])),
        count: first(p, &["songNum", "songnum"]).parse().unwrap_or(0),
        cover: cover(&id),
        id,
        ..Default::default()
    })
}
fn profile_id(api: &Api) -> Result<String> {
    if let Ok(r) = cgi(
        api,
        "music.UserInfo.userInfoServer",
        "GetLoginUserInfo",
        json!({}),
    ) {
        for p in [&r["info"], &r["info"]["base"], &r] {
            let id = first(p, &["encrypt_uin", "encryptUin", "encryptedUin"]);
            if !id.is_empty() {
                return Ok(id);
            }
        }
    }
    let r=api.public(&format!("https://c6.y.qq.com/rsc/fcgi-bin/fcg_get_profile_homepage.fcg?format=json&cid=205360838&ct=20&cv=4747474&userid={}",enc(&api.account.id)))?;
    let id = text(&r["data"]["creator"]["encrypt_uin"]);
    ensure!(!id.is_empty(), "暂时无法读取 QQ 音乐资料");
    Ok(id)
}
fn daily(api: &Api) -> Option<Card> {
    for comm in [
        json!({"ct":19,"cv":2201}),
        json!({"ct":24,"cv":4747474}),
        json!({"ct":20,"cv":2241,"platform":"wk_v17"}),
    ] {
        let Ok(r) = request(
            api,
            "music.recommend.RecommendFeed",
            "get_recommend_feed",
            json!({"direction":0,"page":1,"s_num":0,"v_cache":[],"v_uniq":[]}),
            comm,
        ) else {
            continue;
        };
        for p in list(&r["v_shelf"])
            .iter()
            .flat_map(|x| list(&x["v_niche"]))
            .flat_map(|x| list(&x["v_card"]))
        {
            if num(&p["subtype"]) == 510 || text(&p["title"]).contains("每日30首") {
                let id = if num(&p["id"]) > 0 {
                    num(&p["id"])
                } else {
                    num(&p["miscellany"]["dirid"])
                };
                if id > 0 {
                    return Some(Card {
                        src: QQ,
                        id: id.to_string(),
                        kind: Kind::Daily,
                        count: 30,
                        cover: https(&text(&p["cover"])),
                        name: "每日推荐".into(),
                        ..Default::default()
                    });
                }
            }
        }
    }
    None
}
fn favorites(api: &Api, albums: bool) -> Result<Vec<Card>> {
    let who = profile_id(api)?;
    let mut out = vec![];
    let mut offset = 0;
    for _ in 0..100 {
        let r = if albums {
            cgi(
                api,
                "music.musicasset.AlbumFavRead",
                "CgiGetAlbumFavInfo",
                json!({"euin":who,"offset":offset,"size":100}),
            )?
        } else {
            cgi(
                api,
                "music.musicasset.PlaylistFavRead",
                "CgiGetPlaylistFavInfo",
                json!({"uin":who,"offset":offset,"size":100}),
            )?
        };
        let chunk = list(&r["v_list"]);
        out.extend(
            chunk
                .iter()
                .filter_map(|v| if albums { album(v) } else { playlist(v, false) }),
        );
        offset += chunk.len();
        if chunk.is_empty() || num(&r["hasmore"]) == 0 {
            break;
        }
    }
    Ok(out)
}
fn library(api: &Api) -> Result<Vec<Card>> {
    if !api.account.signed_in() {
        return Ok(vec![]);
    }
    let r = cgi(
        api,
        "music.musicasset.PlaylistBaseRead",
        "GetPlaylistByUin",
        json!({"uin":api.account.id}),
    )?;
    let mut rows: Vec<_> = list(&r["v_playlist"])
        .iter()
        .filter_map(|v| playlist(v, true))
        .collect();
    if !rows.iter().any(|c| c.kind == Kind::Liked) {
        rows.insert(
            0,
            Card {
                src: QQ,
                id: "0".into(),
                kind: Kind::Liked,
                name: "我喜欢".into(),
                owned: true,
                ..Default::default()
            },
        )
    }
    rows.sort_by_key(|c| c.kind != Kind::Liked);
    rows.push(Card::special(QQ, Kind::Cloud, "微云"));
    rows.extend(favorites(api, false).unwrap_or_default());
    Ok(rows)
}
fn tracks(api: &Api, c: &Card) -> Result<Vec<Song>> {
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    let mut offset = 0;
    let native = c.id.parse::<u64>().unwrap_or(0);
    let owner = if c.kind == Kind::Liked && native == 0 {
        Some(profile_id(api)?)
    } else {
        None
    };
    for n in 0..200 {
        let (v, key, total, count) = match c.kind {
            Kind::Chart => (
                cgi(
                    api,
                    "music.musicToplist.Toplist",
                    "GetDetail",
                    json!({"topId":native,"offset":offset,"num":100}),
                )?,
                "songInfoList",
                "totalNum",
                100,
            ),
            Kind::Album => (
                cgi(
                    api,
                    "music.musichallAlbum.AlbumSongList",
                    "GetAlbumSongList",
                    json!({"albumMid":c.id,"albumID":0,"begin":offset,"num":100,"order":2}),
                )?,
                "songList",
                "totalNum",
                100,
            ),
            Kind::Cloud => (
                cgi(
                    api,
                    "music.WeiyunMusic.WeiyunMusicRead",
                    "GetMatchAudio",
                    json!({"uin":api.account.id,"file_id":"","page_no":n+1,"page_size":2000}),
                )?,
                "info_list",
                "total",
                2000,
            ),
            _ => {
                let mut param = json!({"disstid":native,"dirid":0,"song_begin":offset,"song_num":100,"userinfo":true,"tag":true,"orderlist":true});
                if let Some(o) = &owner {
                    param["dirid"] = json!(201);
                    param["enc_host_uin"] = json!(o)
                }
                (
                    cgi(api, "music.srfDissInfo.DissInfo", "CgiGetDiss", param)?,
                    "songlist",
                    "total_song_num",
                    100,
                )
            }
        };
        let rows = list(&v[key]);
        let before = out.len();
        for row in rows {
            let t = if c.kind == Kind::Cloud {
                if num(&row["matched"]) == 2 {
                    continue;
                }
                &row["song_info"]
            } else {
                row
            };
            if let Some(mut item) = track(t) {
                if seen.insert(item.id.clone()) {
                    item.cloud = c.kind == Kind::Cloud;
                    out.push(item)
                }
            }
        }
        let size = num(&v[total]).max(num(&v["data"][total])) as usize;
        offset += rows.len();
        if out.len() == before
            || (size > 0 && offset >= size)
            || rows.len() < count
            || v["hasmore"] == 0
        {
            break;
        }
    }
    Ok(out)
}
fn artist(api: &Api, ar: &ArtistRef) -> Result<Artist> {
    let mut info = ar.clone();
    if !valid(&info.id) {
        let r = api.public(&format!(
            "https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg?format=json&key={}",
            enc(&ar.name)
        ))?;
        let rows = list(&r["data"]["singer"]["itemlist"]);
        info.id = text(
            &rows
                .iter()
                .find(|v| v["name"] == ar.name)
                .or_else(|| rows.first())
                .context("歌手信息不可用")?["mid"],
        );
    }
    let mid = &info.id;
    let detail = cgi(
        api,
        "music.musichallSinger.SingerInfoInter",
        "GetSingerDetail",
        json!({"singer_mids":[mid],"pic":1,"group_singer":0,"wiki_singer":0,"ex_singer":1}),
    )
    .unwrap_or_default();
    let singer = &detail["singer_list"][0];
    let image = format!(
        "https://y.gtimg.cn/music/photo_new/T001R500x500M000{}.jpg",
        enc(mid)
    );
    let intro = first(&singer["ex_info"], &["desc", "intro", "description"]);
    let r = cgi(
        api,
        "musichall.song_list_server",
        "GetSingerSongList",
        json!({"singerMid":mid,"begin":0,"num":50,"order":1}),
    )?;
    let songs = list(&r["songList"]).iter().filter_map(track).collect();
    let mut albums = vec![];
    for i in 0..40 {
        let Ok(page) = cgi(
            api,
            "music.musichallAlbum.AlbumListServer",
            "GetAlbumList",
            json!({"singerMid":mid,"order":0,"begin":80*i,"num":80,"songNumTag":0,"singerID":0}),
        ) else {
            break;
        };
        let rows = list(&page["albumList"]);
        albums.extend(rows.iter().filter_map(album));
        if rows.len() < 80 || albums.len() >= num(&page["total"]) as usize {
            break;
        }
    }
    Ok(Artist {
        info,
        image,
        intro,
        songs,
        albums,
    })
}
// QQ's catalogue search can be unavailable even when its public suggestions
// still work. Keep suggestions labelled separately and request only metadata.
fn suggestions(api: &Api, term: &str) -> Result<Vec<Song>> {
    let root = api.public(&format!(
        "https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg?format=json&key={}",
        enc(term)
    ))?;
    ensure!(code(&root["code"]) == 0, "QQ 音乐搜索建议暂不可用");
    let rows = list(&root["data"]["song"]["itemlist"])
        .iter()
        .filter_map(|item| {
            let mut s = track(item)?;
            if let Some(name) = item["singer"].as_str().filter(|s| !s.trim().is_empty()) {
                s.artists = vec![clean(name.to_owned())];
            }
            Some(s)
        })
        .take(6)
        .collect::<Vec<_>>();
    if rows.is_empty() {
        return Ok(rows);
    }
    let mut batch = json!({"comm":{"ct":24,"cv":0}});
    for (i, t) in rows.iter().enumerate() {
        batch[format!("req_{i}")] = json!({"module":"music.pf_song_detail_svr","method":"get_song_detail_yqq",
            "param":{"song_type":0,"song_mid":t.id}});
    }
    let reply = json_reply(
        api.req(ENDPOINT, true, false)?
            .timeout(Duration::from_secs(9))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(batch.to_string()),
    )
    .unwrap_or_default();
    Ok(rows
        .into_iter()
        .enumerate()
        .map(|(i, s)| {
            track(&reply[format!("req_{i}")]["data"]["track_info"])
                .filter(|v| v.id == s.id && !v.title.is_empty())
                .unwrap_or(s)
        })
        .collect())
}
fn search(api: &Api, term: &str) -> Result<PageData> {
    let url = format!(
        "https://c.y.qq.com/soso/fcgi-bin/client_search_cp?format=json&p=1&n=40&w={}",
        enc(term)
    );
    if let Ok(v) = json_reply(api.req(&url, false, true)?.timeout(Duration::from_secs(9))) {
        if code(&v["code"]) == 0 && v["data"]["song"]["list"].is_array() {
            return Ok(PageData::Songs(
                list(&v["data"]["song"]["list"])
                    .iter()
                    .filter_map(track)
                    .collect(),
            ));
        }
    }
    let other = cgi(
        api,
        "music.search.SearchCgiService",
        "DoSearchForQQMusicDesktop",
        json!({"search_type":0,"query":term,"page_num":1,"num_per_page":40,"highlight":0}),
    );
    match other {
        Ok(v) if v["body"]["song"]["list"].is_array() => {
            return Ok(PageData::Songs(
                list(&v["body"]["song"]["list"])
                    .iter()
                    .filter_map(track)
                    .collect(),
            ))
        }
        Err(e) if !suggestions_available(&e) => return Err(e),
        _ => {}
    }
    let hits = suggestions(api, term)?;
    ensure!(!hits.is_empty(), "QQ 音乐完整搜索暂不可用，请稍后再试");
    Ok(PageData::Suggestions(hits))
}
pub fn query(api: &Api, q: &Query) -> Result<PageData> {
    Ok(match q {
        Query::Search(_, s) => search(api, s)?,
        Query::Charts(_) => {
            let r = cgi(api, "music.musicToplist.Toplist", "GetAll", json!({}))?;
            PageData::Cards(
                list(&r["group"])
                    .iter()
                    .flat_map(|v| list(&v["toplist"]))
                    .filter(|p| num(&p["topId"]) > 0)
                    .map(|p| Card {
                        src: QQ,
                        id: text(&p["topId"]),
                        kind: Kind::Chart,
                        name: clean(text(&p["title"])),
                        count: num(&p["totalNum"]) as usize,
                        cover: https(&first(p, &["frontPicUrl", "headPicUrl"])),
                        ..Default::default()
                    })
                    .collect(),
            )
        }
        Query::Discover(_) => {
            let r = cgi(
                api,
                "music.playlist.PlaylistSquare",
                "GetRecommendFeed",
                json!({"From":0,"Size":30}),
            )?;
            let mut out: Vec<Card> = list(&r["List"])
                .iter()
                .filter_map(|v| playlist(&v["Playlist"]["basic"], false))
                .collect();
            if api.account.signed_in() {
                if let Some(d) = daily(api) {
                    out.insert(0, d)
                }
            }
            PageData::Cards(out)
        }
        Query::Library(_) => PageData::Cards(library(api)?),
        Query::Albums(_) => PageData::Cards(favorites(api, true)?),
        Query::Songs(c) => PageData::Songs(tracks(api, c)?),
        Query::Artist(a) => PageData::Artist(artist(api, a)?),
        Query::Likes(_) => PageData::Likes(Vec::new()),
    })
}
pub fn add(api: &Api, s: &Song, c: &Card) -> Result<()> {
    let dir = c.extra.parse::<u64>().unwrap_or(0);
    ensure!((1..200).contains(&dir), "请选择 QQ 音乐的自建歌单");
    let id = if s.number != 0 {
        s.number
    } else {
        num(&cgi(
            api,
            "music.pf_song_detail_svr",
            "get_song_detail_yqq",
            json!({"song_type":0,"song_mid":s.id}),
        )?["track_info"]["id"])
    };
    ensure!(id > 0, "QQ 音乐未找到这首歌");
    let data = cgi(
        api,
        "music.musicasset.PlaylistDetailWrite",
        "AddSonglist",
        json!({"dirId":dir,"v_songInfo":[{"songId":id,"songType":0}]}),
    )?;
    ensure!(
        num(&data["result"]["dirId"]).max(num(&data["dirId"])) == dir,
        "歌曲已存在或歌单写入未确认"
    );
    Ok(())
}
pub fn like(_api: &Api, _: &Song, _: bool) -> Result<()> {
    bail!("请在 QQ 音乐中管理红心歌曲")
}

pub fn stream(api: &Api, s: &Song, quality: usize) -> Result<Stream> {
    ensure!(valid(&s.id), "歌曲编号无效");
    let mut media = s.media.clone();
    if media == s.id || !valid(&media) {
        if let Ok(data) = request(
            api,
            "music.pf_song_detail_svr",
            "get_song_detail_yqq",
            json!({"song_mid":s.id}),
            json!({"ct":24,"cv":0}),
        ) {
            let k = text(&data["track_info"]["file"]["media_mid"]);
            if valid(&k) {
                media = k
            }
        }
    }
    if !valid(&media) {
        media = s.id.clone()
    }
    let formats = &[
        ("F000", "flac", "FLAC"),
        ("M800", "mp3", "320K"),
        ("M500", "mp3", "128K"),
    ][2 - quality.min(2)..];
    let files: Vec<_> = formats
        .iter()
        .map(|(pre, ext, _)| format!("{pre}{media}.{ext}"))
        .collect();
    for desktop in [true, false] {
        let user = if api.account.signed_in() {
            &api.account.id
        } else {
            "0"
        };
        let mut p = json!({"guid":&api.dev.mid()[..10.min(api.dev.mid().len())],"uin":user,"ctx":0,"filename":files,"songmid":vec![&s.id;files.len()],"songtype":vec![0;files.len()]});
        let reply = if desktop {
            cgi(api, "music.vkey.GetVkey", "UrlGetVkey", p)
        } else {
            p["loginflag"] = json!(1);
            p["platform"] = json!("20");
            request(
                api,
                "vkey.GetVkeyServer",
                "CgiGetVkey",
                p,
                json!({"ct":24,"cv":0}),
            )
        };
        let Ok(data) = reply else { continue };
        let mut hosts = list(&data["sip"]).iter().map(text).collect::<Vec<_>>();
        hosts.sort_by_key(|h| !h.starts_with("https://"));
        hosts.push("https://isure.stream.qqmusic.qq.com/".into());
        for (i, item) in list(&data["midurlinfo"]).iter().enumerate() {
            let p = text(&item["purl"]);
            if p.is_empty() || code(&item["result"]) != 0 {
                continue;
            }
            for host in &hosts {
                if let Ok(url) = Url::parse(host).and_then(|v| v.join(&p)) {
                    let path = url.path().to_ascii_lowercase();
                    if safe_media(&url) && (path.ends_with(".mp3") || path.ends_with(".flac")) {
                        return Ok(Stream {
                            url: url.to_string(),
                            quality: formats.get(i).map(|v| v.2.to_string()).unwrap_or_default(),
                            ..Default::default()
                        });
                    }
                }
            }
        }
    }
    if api.account.signed_in() {
        bail!("QQ 音乐没有返回可播放的音频，请确认登录状态和播放权限")
    }
    bail!("请先登录 QQ 音乐，或尝试其他歌曲")
}
fn lyric_text(value: &V) -> String {
    let s = text(value);
    let plain = if s.starts_with('[') || s.starts_with('<') {
        s
    } else {
        let data = B64.decode(&s).unwrap_or_default();
        lyrics::inflate(&data)
            .or_else(|| String::from_utf8(data).ok())
            .unwrap_or_default()
    };
    let content = plain
        .split_once("LyricContent=\"")
        .and_then(|(_, s)| s.split_once('"'))
        .map(|(s, _)| s)
        .unwrap_or(&plain);
    content
        .replace("&#10;", "\n")
        .replace("&#13;", "\r")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}
pub fn lyrics(api: &Api, s: &Song) -> Result<Lyrics> {
    let params = json!({"songMid":s.id,"type":1,"lrc_t":0,"qrc_t":0,"roma":0,"roma_t":0,"trans_t":0,"trans":1,"crypt":0,"qrc":1});
    if let Ok(data) = cgi(
        api,
        "music.musichallSong.PlayLyricInfo",
        "GetPlayLyricInfo",
        params,
    ) {
        let doc = lyric_text(&data["lyric"]);
        let timed = lyrics::timed(&doc, lyrics::Timing::Qrc);
        let lines = if timed.is_empty() {
            lyrics::lrc(&doc)
        } else {
            timed
        };
        if !lines.is_empty() {
            return Ok(lyrics::translated(
                lines,
                lyrics::lrc(&lyric_text(&data["trans"])),
            ));
        }
    }
    let r=api.get(&format!("https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?format=json&nobase64=1&songmid={}",enc(&s.id)))?;
    Ok(lyrics::translated(
        lyrics::lrc(&text(&r["lyric"])),
        lyrics::lrc(&text(&r["trans"])),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_fallback_requires_the_specific_availability_code() {
        assert!(suggestions_available(&anyhow!(ServiceStatus(2001))));
        assert!(!suggestions_available(&anyhow!(ServiceStatus(12001))));
        assert!(!suggestions_available(&anyhow!(
            "error text containing 2001"
        )));
        assert!(!suggestions_available(&anyhow!(ServiceStatus(104604))));
    }

    #[test]
    fn different_metadata() {
        let s=track(&json!({"mid":"abc","title":"Music","singer":[{"mid":"A","name":"Singer"}],"album":{"mid":"B","name":"Album"},"file":{"media_mid":"def"},"interval":181})).unwrap();
        assert_eq!(s.artist(), "Singer");
        assert_eq!(s.album_id, "B");
        assert_eq!(s.ms, 181000);
        assert_eq!(s.media, "def");
        assert!(track(&json!({"mid":"../x"})).is_none())
    }
}
