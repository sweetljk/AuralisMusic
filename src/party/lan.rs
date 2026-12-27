//! Direct LAN rooms. Noise provides mutual proof of the per-room key and
//! authenticated transport. No discovery beacons or background listener.
use super::*;
use anyhow::{ensure, Context};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use parking_lot::Mutex;
use snow::{Builder, TransportState};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
};
const PREFIX: &str = concat!(env!("CARGO_PKG_NAME"), "1-");
const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
const INVALID: &str = "邀请码无效，请复制完整的局域网邀请码";
const LIMIT: usize = 24576;

pub(super) fn ips() -> Vec<Ipv4Addr> {
    let mut data: Vec<_> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|it| {
            if let std::net::IpAddr::V4(addr) = it.ip() {
                if addr.is_private() {
                    return Some((it.name.to_lowercase().contains("virtual"), addr));
                }
            }
            None
        })
        .collect();
    data.sort();
    data.dedup();
    if data.is_empty() {
        return vec![Ipv4Addr::LOCALHOST];
    }
    data.into_iter().map(|(_, a)| a).collect()
}
fn invite(ip: Ipv4Addr, port: u16, key: &[u8; 32]) -> String {
    let mut buf = ip.octets().to_vec();
    buf.extend(port.to_be_bytes());
    buf.extend(key);
    format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(buf))
}
fn parse(code: &str) -> Result<(SocketAddr, [u8; 32])> {
    ensure!(code.len() <= 75, INVALID);
    let data = URL_SAFE_NO_PAD
        .decode(code.strip_prefix(PREFIX).context(INVALID)?)
        .context(INVALID)?;
    ensure!(data.len() == 38, INVALID);
    let ip = Ipv4Addr::new(data[0], data[1], data[2], data[3]);
    let port = u16::from_be_bytes([data[4], data[5]]);
    ensure!(
        (ip.is_private() || ip == Ipv4Addr::LOCALHOST) && port >= 1024,
        INVALID
    );
    Ok(((ip, port).into(), data[6..].try_into()?))
}
fn write(s: &mut TcpStream, msg: &[u8]) -> Result<()> {
    ensure!(msg.len() <= LIMIT, "房间数据过长");
    s.write_all(&(msg.len() as u16).to_be_bytes())?;
    s.write_all(msg)?;
    Ok(())
}
fn read<'a>(s: &mut TcpStream, msg: &'a mut [u8]) -> Result<&'a [u8]> {
    let mut n = [0; 2];
    s.read_exact(&mut n)?;
    let len = u16::from_be_bytes(n) as usize;
    ensure!(len > 0 && len <= msg.len() && len <= LIMIT, "房间数据错误");
    s.read_exact(&mut msg[..len])?;
    Ok(&msg[..len])
}
struct Link {
    socket: TcpStream,
    noise: TransportState,
    buf: Vec<u8>,
    plain: Vec<u8>,
}
impl Link {
    fn new(mut socket: TcpStream, key: &[u8; 32], client: bool) -> Result<Self> {
        socket.set_nodelay(true)?;
        socket.set_nonblocking(false)?;
        socket.set_read_timeout(Some(Duration::from_secs(5)))?;
        socket.set_write_timeout(Some(Duration::from_secs(5)))?;
        let b = Builder::new(PATTERN.parse()?)
            .psk(0, key)
            .prologue(concat!(env!("CARGO_PKG_NAME"), " LAN 1").as_bytes());
        let mut hs = if client {
            b.build_initiator()?
        } else {
            b.build_responder()?
        };
        let mut buf = vec![0u8; LIMIT];
        let mut plain = vec![0u8; LIMIT];
        for sending in [client, !client] {
            if sending {
                let n = hs.write_message(&[], &mut buf)?;
                write(&mut socket, &buf[..n])?
            } else {
                hs.read_message(read(&mut socket, &mut buf)?, &mut plain)?;
            }
        }
        Ok(Self {
            socket,
            noise: hs.into_transport_mode()?,
            buf,
            plain,
        })
    }
    fn send<T: Serialize>(&mut self, v: &T) -> Result<()> {
        let n = self
            .noise
            .write_message(&serde_json::to_vec(v)?, &mut self.buf)?;
        write(&mut self.socket, &self.buf[..n])
    }
    fn recv<T: serde::de::DeserializeOwned>(&mut self) -> Result<T> {
        let n = self
            .noise
            .read_message(read(&mut self.socket, &mut self.buf)?, &mut self.plain)?;
        Ok(serde_json::from_slice(&self.plain[..n])?)
    }
}
#[derive(Serialize, Deserialize)]
struct Client {
    member: Member,
    control: Option<Control>,
}
enum Peer {
    Data(u64, Client),
    Left(u64),
}
fn peer(
    mut link: Link,
    id: u64,
    tx: &Sender<Peer>,
    stop: &AtomicBool,
    view: &Mutex<(View, Instant)>,
) -> Result<()> {
    while !stop.load(Ordering::Acquire) {
        let c: Client = link.recv()?;
        if tx.send(Peer::Data(id, c)).is_err() {
            break;
        }
        let (mut v, at) = view.lock().clone();
        v.state.pos = v.state.position(at);
        link.send(&v)?;
        thread::sleep(Duration::from_millis(90));
    }
    Ok(())
}
pub(super) fn host(
    ip: Ipv4Addr,
    name: String,
    rx: Receiver<Command>,
    tx: Sender<Notice>,
) -> Result<()> {
    ensure!(ip.is_private() || ip.is_loopback(), "请使用本机局域网地址");
    let listener = TcpListener::bind((ip, 0)).context("无法创建本地房间，请检查网络连接")?;
    listener.set_nonblocking(true)?;
    let key = rand::random::<[u8; 32]>();
    let code = invite(ip, listener.local_addr()?.port(), &key);
    let (send, receive) = crossbeam_channel::bounded(64);
    let mut workers = vec![];
    let mut count = 0;
    let me = Member {
        name,
        failed: false,
        host: true,
    };
    let mut roster = BTreeMap::from([(0u64, me)]);
    let mut view = View {
        members: roster.values().cloned().collect(),
        allow: true,
        ..Default::default()
    };
    let mut at = Instant::now();
    let shared = Arc::new(Mutex::new((view.clone(), at)));
    let stop = Arc::new(AtomicBool::new(false));
    let _ = tx.send(Notice::Ready(Role::Host, code));
    let _ = tx.send(Notice::View(Box::new(view.clone())));
    loop {
        let mut refresh = false;
        let mut sync = false;
        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(Command::Quit) | Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            Ok(Command::Permission(allow)) => {
                view.allow = allow;
                refresh = true
            }
            Ok(Command::Publish(mut state)) => {
                state.clean();
                view.state = *state;
                at = Instant::now();
                sync = true
            }
            Ok(Command::Report(failed)) => {
                roster.get_mut(&0).unwrap().failed = failed;
                refresh = true
            }
            _ => {}
        }
        workers.retain(|t: &thread::JoinHandle<()>| !t.is_finished());
        if let Ok((s, addr)) = listener.accept() {
            if workers.len() < 12
                && matches!(addr.ip(),std::net::IpAddr::V4(a)if a.is_private()||a.is_loopback())
            {
                count += 1;
                let id = count;
                let tx = send.clone();
                let stop = stop.clone();
                let shared = shared.clone();
                let job = thread::spawn(move || {
                    if let Ok(link) = Link::new(s, &key, false) {
                        let _ = peer(link, id, &tx, &stop, &shared);
                        let _ = tx.send(Peer::Left(id));
                    }
                });
                workers.push(job);
            }
        }
        for msg in receive.try_iter().take(64) {
            match msg {
                Peer::Data(id, c) => {
                    let member = Member {
                        name: clean_name(&c.member.name),
                        failed: c.member.failed,
                        host: false,
                    };
                    if roster
                        .get(&id)
                        .is_none_or(|v| v.name != member.name || v.failed != member.failed)
                    {
                        roster.insert(id, member);
                        refresh = true
                    }
                    if view.allow {
                        if let Some(control) = c.control.and_then(clean_control) {
                            let _ = tx.send(Notice::Request(control));
                        }
                    }
                }
                Peer::Left(id) => {
                    roster.remove(&id);
                    refresh = true
                }
            }
        }
        if refresh {
            view.members = roster.values().cloned().collect();
            if tx.send(Notice::View(Box::new(view.clone()))).is_err() {
                break;
            }
        }
        if refresh || sync {
            *shared.lock() = (view.clone(), at)
        }
    }
    stop.store(true, Ordering::Release);
    Ok(())
}
pub(super) fn join(
    code: String,
    name: String,
    rx: Receiver<Command>,
    tx: Sender<Notice>,
) -> Result<()> {
    let (addr, key) = parse(&code)?;
    let socket = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .context("无法连接房主，请确认处于同一局域网且房间仍开放")?;
    let mut link = Link::new(socket, &key, true).context("无法验证房间，请向房主获取新的邀请")?;
    let mut msg = Client {
        member: Member {
            name,
            failed: false,
            host: false,
        },
        control: None,
    };
    let _ = tx.send(Notice::Ready(Role::Member, code));
    loop {
        let start = Instant::now();
        link.send(&msg).context("连接已断开")?;
        let mut view: View = link.recv().context("房间已关闭或连接中断")?;
        view.members.truncate(13);
        if view.state.playing {
            view.state.pos = view
                .state
                .pos
                .saturating_add((start.elapsed().as_millis() / 2) as u64)
        }
        if tx.send(Notice::View(Box::new(view))).is_err() {
            return Ok(());
        }
        msg.control = None;
        match rx.recv_timeout(Duration::from_millis(420)) {
            Ok(Command::Quit) | Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                return Ok(())
            }
            Ok(Command::Request(c)) => msg.control = Some(c),
            Ok(Command::Report(failed)) => msg.member.failed = failed,
            _ => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loopback_room() {
        fn wait(p: &mut Party, check: impl Fn(&Party, &[Control]) -> bool) {
            let start = Instant::now();
            loop {
                let controls = p.poll();
                if check(p, &controls) {
                    return;
                }
                assert!(start.elapsed().as_secs() < 5, "room timeout {}", p.error);
                thread::sleep(Duration::from_millis(20))
            }
        }
        let mut h = Party::default();
        h.create(Ipv4Addr::LOCALHOST, "主听众");
        wait(&mut h, |p, _| p.role == Role::Host);
        let mut guest = Party::default();
        guest.join(&h.code, "听众");
        let song = Song {
            src: Source::Netease,
            id: "12345".into(),
            title: "Room test".into(),
            ms: 8000,
            ..Default::default()
        };
        h.sync(Some(&song), 900, true);
        wait(&mut guest, |p, _| {
            p.allow
                && p.remote.as_ref().is_some_and(|(s, _)| {
                    s.playing && s.pos >= 900 && s.song.as_ref() == Some(&song)
                })
        });
        guest.request(Control::Pause).unwrap();
        wait(&mut h, |p, c| {
            p.members.len() == 2 && c.contains(&Control::Pause)
        });
        h.allow_control(false);
        wait(&mut guest, |p, _| !p.allow);
        assert!(guest.request(Control::Next).is_err());
        h.leave();
        wait(&mut guest, |p, _| p.role == Role::Offline)
    }
    #[test]
    fn rejects_public_address() {
        assert!(parse(&invite(Ipv4Addr::new(1, 1, 1, 1), 8443, &[0; 32])).is_err());
        assert!(parse("not a code").is_err())
    }
}
