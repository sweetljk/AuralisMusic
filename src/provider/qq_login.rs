//! QR sign-in uses the official app confirmation channel. All routing
//! references are relative to the same TLS-verified broker.
use super::*;
use std::net::{TcpStream, ToSocketAddrs};
use tungstenite::{client::IntoClientRequest, stream::MaybeTlsStream, Message, WebSocket};
type Socket = WebSocket<MaybeTlsStream<TcpStream>>;
const CONNECT_FAIL: &str = "QQ 音乐登录通道暂时不可用";
fn utf(v: &mut Vec<u8>, s: &str) {
    v.extend((s.len() as u16).to_be_bytes());
    v.extend(s.as_bytes())
}
fn variable(v: &mut Vec<u8>, mut n: usize) {
    loop {
        let mut b = (n & 127) as u8;
        n >>= 7;
        if n > 0 {
            b |= 128
        }
        v.push(b);
        if n == 0 {
            break;
        }
    }
}
fn property(v: &mut Vec<u8>, key: &str, value: &str) {
    v.push(0x26);
    utf(v, key);
    utf(v, value)
}
fn block(v: &mut Vec<u8>, bytes: &[u8]) {
    variable(v, bytes.len());
    v.extend(bytes)
}
struct Cursor<'a>(&'a [u8]);
impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(n <= self.0.len(), CONNECT_FAIL);
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn short(&mut self) -> Result<usize> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()) as usize)
    }
    fn var(&mut self) -> Result<usize> {
        let mut n = 0;
        for i in 0..4 {
            let b = self.byte()?;
            n |= ((b & 127) as usize) << (7 * i);
            if b < 128 {
                return Ok(n);
            }
        }
        bail!(CONNECT_FAIL)
    }
    fn string(&mut self) -> Result<String> {
        let n = self.short()?;
        Ok(std::str::from_utf8(self.take(n)?)
            .context(CONNECT_FAIL)?
            .to_owned())
    }
    fn props(&mut self) -> Result<Cookies> {
        let len = self.var()?;
        let mut c = Cursor(self.take(len)?);
        let mut props = Cookies::new();
        while !c.0.is_empty() {
            match c.byte()? {
                0x26 => {
                    props.insert(c.string()?, c.string()?);
                }
                0x1c => {
                    props.insert("server".into(), c.string()?);
                }
                0x13 => {
                    props.insert("keepalive".into(), c.short()?.to_string());
                }
                1 | 0x17 | 0x19 | 0x24 | 0x25 | 0x28..=0x2a => {
                    c.take(1)?;
                }
                0x21..=0x23 => {
                    c.take(2)?;
                }
                2 | 0x11 | 0x18 | 0x27 => {
                    c.take(4)?;
                }
                11 => {
                    c.var()?;
                }
                3 | 8 | 9 | 0x12 | 0x15 | 0x16 | 0x1a | 0x1f => {
                    let n = c.short()?;
                    c.take(n)?;
                }
                _ => bail!(CONNECT_FAIL),
            }
        }
        Ok(props)
    }
}
struct Broker {
    socket: Socket,
    pending: Vec<u8>,
    ping: Instant,
    keep: Duration,
}
impl Broker {
    fn open(path: &str) -> Result<Self> {
        let mut request = format!("wss://mu.y.qq.com{path}")
            .into_client_request()
            .map_err(|_| anyhow!(CONNECT_FAIL))?;
        for (k, v) in [
            ("sec-websocket-protocol", "mqtt"),
            ("origin", "https://y.qq.com"),
            ("referer", "https://y.qq.com/"),
            ("user-agent", "Mozilla/5.0"),
        ] {
            request.headers_mut().insert(k, v.parse().unwrap());
        }
        let tcp = ("mu.y.qq.com", 443)
            .to_socket_addrs()
            .context(CONNECT_FAIL)?
            .find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(6)).ok())
            .context(CONNECT_FAIL)?;
        tcp.set_read_timeout(Some(Duration::from_secs(10)))?;
        tcp.set_write_timeout(Some(Duration::from_secs(10)))?;
        let cfg = tungstenite::protocol::WebSocketConfig::default()
            .max_message_size(Some(2 * MB))
            .max_frame_size(Some(2 * MB));
        let (mut socket, r) = tungstenite::client_tls_with_config(request, tcp, Some(cfg), None)
            .map_err(|_| anyhow!(CONNECT_FAIL))?;
        ensure!(
            r.headers()
                .get("sec-websocket-protocol")
                .is_some_and(|v| v == "mqtt"),
            CONNECT_FAIL
        );
        if let MaybeTlsStream::Rustls(tls) = socket.get_mut() {
            tls.get_mut()
                .set_read_timeout(Some(Duration::from_millis(800)))?
        }
        Ok(Self {
            socket,
            pending: Vec::new(),
            ping: Instant::now(),
            keep: Duration::from_secs(20),
        })
    }
    fn send(&mut self, kind: u8, data: &[u8]) -> Result<()> {
        let mut packet = vec![kind];
        block(&mut packet, data);
        self.socket
            .send(Message::Binary(packet.into()))
            .map_err(|_| anyhow!(CONNECT_FAIL))
    }
    fn next(&mut self, flow: &Login, until: Instant) -> Result<(u8, Vec<u8>)> {
        while flow.active() && Instant::now() < until {
            if self.ping.elapsed() >= self.keep {
                self.send(0xc0, &[])?;
                self.ping = Instant::now();
            }
            if self.pending.len() > 1 {
                let mut cur = Cursor(&self.pending[1..]);
                if let Ok(size) = cur.var() {
                    ensure!(size < 2 * MB, CONNECT_FAIL);
                    if cur.0.len() >= size {
                        let p = (self.pending[0], cur.take(size)?.to_vec());
                        self.pending = cur.0.to_vec();
                        return Ok(p);
                    }
                } else {
                    ensure!(self.pending.len() < 5, CONNECT_FAIL)
                }
            }
            match self.socket.read() {
                Ok(Message::Binary(b)) => {
                    ensure!(self.pending.len() + b.len() <= 2 * MB, CONNECT_FAIL);
                    self.pending.extend_from_slice(&b)
                }
                Ok(Message::Ping(_) | Message::Pong(_)) => {
                    let _ = self.socket.flush();
                }
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    continue
                }
                _ => bail!(CONNECT_FAIL),
            }
        }
        bail!("二维码已过期，请刷新")
    }
    fn subscribe(flow: &Login, id: &str, topic: &str) -> Result<Self> {
        let until = Instant::now() + Duration::from_secs(32);
        let mut path = "/ws/handshake".to_string();
        for _ in 0..4 {
            ensure!(flow.active(), CONNECT_FAIL);
            let mut broker = Self::open(&path)?;
            let mut props = vec![0x15];
            utf(&mut props, "pass");
            for (k, v) in [
                ("tmeAppID", "qqmusic"),
                ("business", "management"),
                ("hashTag", id),
                ("clientTag", "management.user"),
                ("userID", id),
            ] {
                property(&mut props, k, v)
            }
            let mut body = vec![];
            utf(&mut body, "MQTT");
            body.extend([5, 2, 0, 45]);
            block(&mut body, &props);
            utf(
                &mut body,
                &format!("{}{}", now(), 1000 + rand::random::<u32>() % 9000),
            );
            broker.send(0x10, &body)?;
            let (head, data) = broker.next(flow, until)?;
            ensure!(head >> 4 == 2, CONNECT_FAIL);
            let mut c = Cursor(&data);
            c.byte()?;
            let reason = c.byte()?;
            let p = c.props()?;
            if matches!(reason, 0x9c | 0x9d) {
                let route = p.get("server").context(CONNECT_FAIL)?;
                ensure!(
                    (1..=128).contains(&route.len())
                        && route
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b)),
                    CONNECT_FAIL
                );
                path = format!("/ws/handshake/{route}");
                continue;
            }
            ensure!(reason == 0, CONNECT_FAIL);
            if let Some(sec) = p.get("keepalive").and_then(|s| s.parse::<u16>().ok()) {
                broker.keep = Duration::from_millis((sec as u64 * 500).clamp(1000, 20000))
            }
            let mut props = vec![];
            property(&mut props, "authorization", "tmelogin");
            property(&mut props, "pubsub", "unicast");
            let mut sub = vec![0, 1];
            block(&mut sub, &props);
            utf(&mut sub, topic);
            sub.push(0);
            broker.send(0x82, &sub)?;
            let (head, data) = broker.next(flow, until)?;
            let mut c = Cursor(&data);
            ensure!(head >> 4 == 9 && c.short()? == 1, CONNECT_FAIL);
            c.props()?;
            ensure!(c.byte()? < 128, CONNECT_FAIL);
            return Ok(broker);
        }
        bail!(CONNECT_FAIL)
    }
}
pub fn login(api: &mut Api, flow: &Login) -> Result<Option<Account>> {
    let data = qq::request(
        api,
        "music.login.LoginServer",
        "CreateQRCode",
        json!({"tmeAppID":"qqmusic","ct":19,"cv":2201}),
        json!({"ct":23,"cv":0}),
    )?;
    let id = text(&data["qrcodeID"]);
    let code = text(&data["qrcode"]);
    ensure!(
        (1..=256).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)),
        "QQ 音乐未返回二维码"
    );
    let img = B64
        .decode(code.split(',').next_back().unwrap_or(""))
        .context("二维码格式错误")?;
    ensure!(!img.is_empty() && img.len() < MB, "二维码异常");
    let topic = format!("management.qrcode_login/{id}");
    let mut broker = Broker::subscribe(flow, &id, &topic)?;
    flow.post(LoginEvent::Qr(img));
    while flow.active() {
        let (head, b) = broker.next(flow, flow.deadline)?;
        match head >> 4 {
            13 => continue,
            3 => {
                let mut c = Cursor(&b);
                let incoming = c.string()?;
                let qos = (head >> 1) & 3;
                ensure!(qos <= 1, CONNECT_FAIL);
                if qos == 1 {
                    broker.send(0x40, c.take(2)?)?
                }
                let props = c.props()?;
                if topic != incoming {
                    continue;
                }
                match props.get("type").map(String::as_str) {
                    Some("scanned") => flow.post(LoginEvent::Scanned),
                    Some("timeout") => break,
                    Some("canceled") => bail!("已在手机上取消登录"),
                    Some("loginFailed") => bail!("QQ 音乐未通过登录验证"),
                    Some("cookies") => {
                        flow.post(LoginEvent::Scanned);
                        let payload = parse_json(c.0)?;
                        let user = text(&payload["cookies"]["qqmusic_uin"]["value"]);
                        let ticket = text(&payload["cookies"]["qqmusic_key"]["value"]);
                        let original = candidate(&user, &ticket, &V::Null, None)?;
                        ensure!(flow.active(), "登录已取消");
                        let params = json!({"musicid":user.parse::<u64>()?,"qrCodeID":id,"token":ticket,"loginType":6,"needCookie":1});
                        if let Ok(v) = qq::request(
                            api,
                            "music.login.LoginServer",
                            "Login",
                            params,
                            json!({"ct":19,"cv":2201,"tmeLoginType":6}),
                        ) {
                            if let Ok(a) = candidate(
                                &first(&v, &["musicid", "str_musicid"]),
                                &text(&v["musickey"]),
                                &v,
                                None,
                            ) {
                                api.account = a;
                                if flow.active() {
                                    if let Ok(valid) = verify(api) {
                                        return Ok(Some(valid));
                                    }
                                }
                            }
                        }
                        ensure!(flow.active(), "登录已取消");
                        api.account = original;
                        if let Ok(a) = verify(api) {
                            return Ok(Some(a));
                        }
                        std::thread::sleep(Duration::from_millis(750));
                        ensure!(flow.active(), "登录已取消");
                        return Ok(Some(verify(api)?));
                    }
                    _ => (),
                }
            }
            _ => bail!(CONNECT_FAIL),
        }
    }
    Ok(None)
}
fn candidate(user: &str, key: &str, data: &V, old: Option<&Account>) -> Result<Account> {
    ensure!(
        user.parse::<u64>().is_ok_and(|u| u > 0)
            && !key.is_empty()
            && key.len() < 8192
            && !key.contains(['\r', '\n', ';']),
        "QQ 音乐返回的登录信息不完整"
    );
    let ty = data["loginType"]
        .as_i64()
        .map(|x| x as i32)
        .or_else(|| old.map(|a| a.login_type))
        .unwrap_or(if key.starts_with("W_X") { 1 } else { 2 });
    let mut renewal = json!({"issued":now(),"lifetime":num(&data["keyExpiresIn"])});
    for k in [
        "refresh_key",
        "refresh_token",
        "openid",
        "unionid",
        "str_musicid",
    ] {
        if !text(&data[k]).is_empty() {
            renewal[k] = data[k].clone()
        } else if let Some(a) = old {
            renewal[k] = a.renewal[k].clone()
        }
    }
    let cookies = Cookies::from([
        ("qqmusic_key".into(), key.into()),
        ("qqmusic_uin".into(), user.into()),
        (
            "login_type".into(),
            if ty == 1 { "2".into() } else { "1".into() },
        ),
    ]);
    Ok(Account {
        src: Source::Qq,
        id: user.into(),
        token: key.into(),
        cookies,
        login_type: ty,
        renewal,
        ..Default::default()
    })
}
fn verify(api: &Api) -> Result<Account> {
    let r = qq::cgi(
        api,
        "music.UserInfo.userInfoServer",
        "GetLoginUserInfo",
        json!({}),
    )?;
    let id = first(&r, &["musicid", "str_musicid"]);
    ensure!(
        r.as_object().is_some_and(|v| !v.is_empty()) && (id.is_empty() || id == api.account.id),
        "QQ 音乐登录验证失败"
    );
    let mut a = api.account.clone();
    for v in [
        &r,
        &r["info"],
        &r["info"]["base"],
        &r["base"],
        &r["userInfo"],
    ] {
        let n = first(v, &["nick", "nickname", "nickName"]);
        let h = first(v, &["headurl", "headUrl", "logo", "avatarUrl", "avatar"]);
        if !n.is_empty() {
            a.name = n
        }
        if !h.is_empty() {
            a.avatar = https(&h)
        }
    }
    Ok(a)
}
pub fn profile(api: &Api) -> Result<Account> {
    let a = &api.account;
    let r = &a.renewal;
    let age = now().saturating_sub(num(&r["issued"]));
    let lifetime = num(&r["lifetime"]).saturating_mul(1000);
    let due = if lifetime > 0 {
        lifetime.saturating_sub(36 * 3_600_000)
    } else {
        24 * 3_600_000
    };
    if age >= due && !text(&r["refresh_key"]).is_empty() {
        let args = json!({"openid":text(&r["openid"]),"refresh_token":text(&r["refresh_token"]),"str_musicid":a.id,"musickey":a.token,"unionid":text(&r["unionid"]),"refresh_key":r["refresh_key"],"loginMode":2});
        if let Ok(reply) = qq::cgi(api, "music.login.LoginServer", "Login", args) {
            let id = first(&reply, &["musicid", "str_musicid"]);
            if id.is_empty() || id == a.id {
                if let Ok(account) = candidate(&a.id, &text(&reply["musickey"]), &reply, Some(a)) {
                    let mut refreshed = api.clone();
                    refreshed.account = account;
                    if let Ok(verified) = verify(&refreshed) {
                        return Ok(verified);
                    }
                }
            }
        }
    }
    verify(api)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framing() {
        let mut p = vec![];
        property(&mut p, "type", "scanned");
        let mut buf = vec![];
        block(&mut buf, &p);
        assert_eq!(Cursor(&buf).props().unwrap()["type"], "scanned");
        assert!(Cursor(&buf[..5]).props().is_err())
    }
}
