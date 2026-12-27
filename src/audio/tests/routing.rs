//! Windows tests control only the injected WASAPI lookup. Linux tests use
//! a private server with two null sinks. The devices receive silence.
use super::*;
use std::time::Instant;
#[cfg(windows)]
use windows::{
    core::Interface,
    Win32::{
        Media::Audio::{
            eConsole, eRender, AudioSessionStateActive, IAudioSessionControl2,
            IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
            DEVICE_STATE_ACTIVE,
        },
        System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL},
    },
};

#[test]
fn same_rate_keeps_audio_and_does_not_restart_an_ended_track() {
    let mut q = Queue::new(&Settings::default(), &Tune::default(), 1., 0, false);
    q.activate(1, 48000);
    q.pos = 500;
    q.pcm.push_back(Sample {
        v: [0.25, -0.25],
        ms: 501,
    });
    q.eof = true;
    q.activate(2, 48000);
    assert_eq!(q.pcm.front().unwrap().v, [0.25, -0.25]);
    assert_eq!(q.pos, 500);
    assert_eq!(q.seek, None);
    q.pcm.clear();
    q.activate(3, 44100);
    assert!(q.eof && q.pcm.is_empty() && q.seek.is_none());
}

#[test]
fn output_rate_change_rebuilds_from_playback_cursor_at_double_speed() {
    let tune = Tune {
        speed: 2.,
        ..Default::default()
    };
    let mut q = Queue::new(&Settings::default(), &tune, 0.8, 1120, true);
    q.activate(1, 44100);
    let shared = Arc::new(Shared {
        inner: Mutex::new(q),
        wake: Condvar::new(),
        route_changed: crossbeam_channel::bounded(1).0,
    });
    let output = Output {
        shared: shared.clone(),
    };
    let worker = shared.clone();
    let track = tone(6);
    let producer = thread::spawn(move || produce(track.input, &worker));
    for (id, rate) in [(2, 48000), (3, 96000), (4, 44100)] {
        until("buffered", || {
            let q = shared.inner.lock();
            q.pcm.len() >= q.rate as usize / 7
        });
        let mut q = shared.inner.lock();
        let ms = q.pos;
        assert!(q.pcm[0].ms.abs_diff(ms) <= 1);
        // 100 ms of device frames must advance source time by 200 ms.
        assert!(q.pcm[q.rate as usize / 10].ms.abs_diff(ms + 200) <= 1);
        assert!(q.paused && q.tune == tune && q.gain == 0.8);
        q.activate(id, rate);
        assert!(q.pcm.is_empty());
        assert_eq!(q.seek, Some(ms));
        shared.wake.notify_one();
    }
    {
        let mut q = shared.inner.lock();
        q.reset(3900);
        q.activate(5, 48000);
        shared.wake.notify_one();
    }
    until("last seek retained", || {
        let q = shared.inner.lock();
        q.pos == 3900
            && q.pcm
                .front()
                .is_some_and(|sample| sample.ms.abs_diff(3900) <= 1)
    });
    drop(output);
    producer.join().unwrap().unwrap();
}

#[cfg(windows)]
fn endpoint_id(endpoint: &IMMDevice) -> String {
    // SAFETY: GetId returns a null-terminated string owned by the caller.
    unsafe {
        let ptr = endpoint.GetId().unwrap();
        let value = ptr.to_string();
        CoTaskMemFree(Some(ptr.0.cast()));
        value.unwrap()
    }
}

#[cfg(windows)]
fn active_outputs(devices: &IMMDeviceEnumerator) -> Vec<String> {
    let mut ids = vec![];
    // SAFETY: Only render sessions on this COM-initialized test thread are
    // inspected. A session can be gone by the time we query its state.
    unsafe {
        let endpoints = devices
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
            .unwrap();
        for i in 0..endpoints.GetCount().unwrap() {
            let endpoint = endpoints.Item(i).unwrap();
            let sessions = endpoint
                .Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
                .unwrap()
                .GetSessionEnumerator()
                .unwrap();
            for j in 0..sessions.GetCount().unwrap() {
                let Ok(control) = sessions
                    .GetSession(j)
                    .and_then(|s| s.cast::<IAudioSessionControl2>())
                else {
                    continue;
                };
                if control.GetProcessId().ok() == Some(std::process::id())
                    && control.GetState().ok() == Some(AudioSessionStateActive)
                {
                    ids.push(endpoint_id(&endpoint));
                    break;
                }
            }
        }
    }
    ids
}

pub(super) fn until(description: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "timeout waiting for {description}"
        );
        thread::sleep(Duration::from_millis(20));
    }
    println!("{description}: {} ms", start.elapsed().as_millis());
}

#[cfg(windows)]
#[test]
#[ignore = "Requires two Windows render endpoints. Run alone. Writes only silence."]
fn windows_output_routing() {
    let host = WasapiHost::new().unwrap();
    let first = host.default_output_device().unwrap();
    let others: Vec<_> = host
        .output_devices()
        .unwrap()
        .filter(|d| *d != first)
        .collect();
    assert!(!others.is_empty(), "requires another active output");
    for dev in std::iter::once(&first).chain(&others) {
        println!(
            "{} {} Hz",
            dev.name().unwrap(),
            dev.default_output_config().unwrap().sample_rate().0
        );
    }
    // SAFETY: CPAL initialized COM during device enumeration.
    let devices: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap() };
    let original_id =
        endpoint_id(&unsafe { devices.GetDefaultAudioEndpoint(eRender, eConsole).unwrap() });
    let system = Arc::new(Mutex::new(Some(first.clone())));
    let selection = system.clone();
    // Force one stale lookup so the A → B → A race is deterministic.
    let (block, pending) = crossbeam_channel::bounded(1);
    let (looked_up, seen_lookup) = crossbeam_channel::bounded(1);
    let (release, resume) = crossbeam_channel::bounded(1);
    let mut p = Player::new();
    let settings = Settings {
        volume: 0.,
        normalize: true,
        ..Default::default()
    };
    p.start_on(
        tone(40),
        &settings,
        &Tune::default(),
        3500,
        false,
        move |_| {
            let chosen = selection.lock().clone();
            if pending.try_recv().is_ok() {
                let _ = looked_up.try_send(());
                let _ = resume.recv_timeout(Duration::from_secs(2));
            }
            chosen
        },
    )
    .unwrap();
    let shared = p.output.as_ref().unwrap().shared.clone();
    let signal = || {
        let _ = shared.route_changed.try_send(());
    };
    let change = |dev: Option<&WasapiDevice>| {
        *system.lock() = dev.cloned();
        signal();
    };
    let generation = || shared.inner.lock().stream_id;
    let original = || active_outputs(&devices) == [original_id.as_str()];
    until("playing on Windows default", || {
        p.position() > 3700 && original()
    });
    let initial = generation();
    for _ in 0..10 {
        signal()
    }
    thread::sleep(Duration::from_millis(150));
    assert_eq!(generation(), initial, "unchanged output reopened");
    block.send(()).unwrap();
    change(Some(&others[0]));
    seen_lookup.recv_timeout(Duration::from_secs(2)).unwrap();
    change(Some(&first));
    release.send(()).unwrap();
    thread::sleep(Duration::from_millis(750));
    assert!(original());
    assert_eq!(generation(), initial, "committed an obsolete default");
    let mut seen = vec![original_id.clone()];
    for dev in &others {
        let before = p.position();
        let prev = generation();
        change(Some(dev));
        until("new endpoint active and old endpoint silent", || {
            let ids = active_outputs(&devices);
            generation() > prev
                && ids.len() == 1
                && !seen.contains(&ids[0])
                && p.position() > before
        });
        seen.push(active_outputs(&devices).pop().unwrap());
        assert_eq!(
            shared.inner.lock().rate,
            dev.default_output_config().unwrap().sample_rate().0
        );
        assert!(p.position() < before + 3000);
    }
    p.pause(true);
    let paused = p.position();
    change(Some(&first));
    until("paused handoff", original);
    assert_eq!(p.position(), paused);
    p.seek(9150);
    change(Some(&others[0]));
    until("seek while paused", || {
        active_outputs(&devices) == [seen[1].as_str()]
    });
    assert_eq!(p.position(), 9150);
    p.pause(false);
    until("resumed without restarting", || p.position() > 9300);
    p.select_device(&first.name().unwrap());
    until("fixed device active", original);
    let fixed = generation();
    change(Some(&others[0]));
    thread::sleep(Duration::from_millis(260));
    assert!(original());
    assert_eq!(generation(), fixed);
    p.select_device("");
    until("following default again", || {
        active_outputs(&devices) == [seen[1].as_str()]
    });
    change(None);
    until("no output", || {
        generation() == 0 && active_outputs(&devices).is_empty()
    });
    let held = p.position();
    until("waiting for output with a single notice", || {
        p.device_notice().is_some()
    });
    thread::sleep(Duration::from_millis(350));
    assert!(p.device_notice().is_none());
    assert_eq!(p.position(), held);
    assert!(p.error().is_none() && !p.ended());
    change(Some(&first));
    until("reconnected without skipping", || {
        original() && p.position() > held
    });
    // Simulate a missed Windows notification. No UI ticks run in this test.
    *system.lock() = Some(others[0].clone());
    until("fallback check while minimized", || {
        active_outputs(&devices) == [seen[1].as_str()]
    });
    assert!(p.error().is_none());
    p.stop();
    until("all audio streams released", || {
        active_outputs(&devices).is_empty()
    });
    assert_eq!(
        original_id,
        endpoint_id(&unsafe { devices.GetDefaultAudioEndpoint(eRender, eConsole).unwrap() })
    );
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "Requires the private two-sink server started by scripts/check-linux.sh"]
fn linux_output_routing() {
    use std::{env, process::Command};
    let root = env::var("XDG_RUNTIME_DIR").unwrap();
    assert_eq!(
        env::var("AURALISMUSIC_TEST_PULSE").as_deref(),
        Ok("isolated")
    );
    assert_eq!(
        env::var("PULSE_SERVER").unwrap(),
        format!("unix:{root}/auralis-native")
    );
    let ctl = |args: &[&str]| {
        let out = Command::new("pactl").args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    let sink_index = |name: &str| {
        let list = ctl(&["list", "short", "sinks"]);
        list.lines()
            .find(|s| s.split_whitespace().nth(1) == Some(name))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .to_owned()
    };
    let first = sink_index("alpha");
    let second = sink_index("beta");
    let output = |sink: &str| {
        let inputs = ctl(&["list", "short", "sink-inputs"]);
        inputs.lines().count() == 1 && inputs.split_whitespace().nth(1) == Some(sink)
    };
    let outputs = devices();
    assert!(
        outputs.contains(&"Alpha".to_string()) && outputs.contains(&"Beta".to_string()),
        "{outputs:?}"
    );
    assert!(ctl(&["list", "short", "sink-inputs"]).is_empty());
    ctl(&["set-default-sink", "alpha"]);
    let mut p = Player::new();
    p.start(
        tone(32),
        &Settings {
            volume: 0.,
            ..Default::default()
        },
        &Tune::default(),
        1300,
        false,
    )
    .unwrap();
    until("initial output", || p.position() > 1450 && output(&first));
    let before = p.position();
    ctl(&["set-default-sink", "beta"]);
    until("default changed during playback", || {
        output(&second) && p.position() > before
    });
    p.pause(true);
    let paused = p.position();
    ctl(&["set-default-sink", "alpha"]);
    until("default changed during pause", || output(&first));
    assert_eq!(p.position(), paused);
    p.seek(9150);
    p.select_device("Beta");
    until("explicit sink", || output(&second));
    assert_eq!(p.position(), 9150);
    p.pause(false);
    until("resumed at seek", || p.position() > 9330);
    ctl(&["set-default-sink", "beta"]);
    ctl(&["set-default-sink", "alpha"]);
    thread::sleep(Duration::from_millis(420));
    assert!(output(&second));
    p.select_device("");
    until("following the default again", || output(&first));
    if env::var_os("AURALISMUSIC_TEST_UNPLUG").is_some() {
        let modules = ctl(&["list", "short", "modules"]);
        let module = modules
            .lines()
            .find(|line| line.contains("module-null-sink") && line.contains("sink_name=beta"))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap();
        p.select_device("Beta");
        until("fixed device before unplug", || output(&second));
        ctl(&["unload-module", module]);
        until("fixed device unavailable", || p.device_notice().is_some());
        let held = p.position();
        thread::sleep(Duration::from_millis(420));
        assert_eq!(p.position(), held);
        assert!(p.device_notice().is_none() && !p.ended() && p.error().is_none());
        assert!(ctl(&["list", "short", "sink-inputs"]).is_empty());
        ctl(&[
            "load-module",
            "module-null-sink",
            "sink_name=beta",
            "sink_properties=device.description=Beta",
        ]);
        let reconnected = sink_index("beta");
        until("reconnected without skipping", || {
            output(&reconnected) && p.position() > held
        });
    }
    p.stop();
    until("streams released", || {
        ctl(&["list", "short", "sink-inputs"]).is_empty()
    });
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "Requires the null ALSA configuration in scripts/check-linux.sh"]
fn alsa_fallback() {
    use std::env;
    let root = env::var("XDG_RUNTIME_DIR").unwrap();
    assert_eq!(
        env::var("ALSA_CONFIG_PATH").unwrap(),
        format!("{root}/null.conf")
    );
    assert_eq!(
        env::var("PULSE_SERVER").unwrap(),
        format!("unix:{root}/unavailable")
    );
    let mut p = Player::new();
    p.start(
        tone(2),
        &Settings {
            volume: 0.,
            ..Default::default()
        },
        &Tune::default(),
        0,
        true,
    )
    .unwrap();
    p.seek(800);
    thread::sleep(Duration::from_millis(80));
    assert_eq!(p.position(), 800);
    p.pause(false);
    // ALSA's null plugin is unpaced, so check its final cursor, not wall time.
    until("ALSA null output", || p.ended());
    assert!(p.position() >= 1990 && p.error().is_none());
    p.stop();
}
