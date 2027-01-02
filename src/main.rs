#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod art;
mod audio;
mod client;
#[cfg(target_os = "linux")]
mod linux;
mod lyrics;
#[cfg(target_os = "macos")]
mod macos;
mod model;
mod party;
mod provider;
mod store;
mod system_media;
mod ui;

// 3D 歌词入口已停用。桌面歌词和播放器内的逐字歌词各自独立。
// world_lyrics::render();

use eframe::egui;
use std::path::PathBuf;

const APP_NAME: &str = env!("CARGO_PKG_NAME");
const APP_ICON: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/logo.png"));

fn main() -> std::process::ExitCode {
    if let Err(message) = launch() {
        #[cfg(target_os = "linux")]
        {
            eprintln!("{APP_NAME} — {message}");
            if !linux::has_display() {
                return std::process::ExitCode::FAILURE;
            }
        }
        let _ = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(APP_NAME)
            .set_description(message)
            .show();
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
fn launch() -> Result<(), String> {
    let mut files = vec![];
    let mut profile = None;
    let mut smoke = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(p) = args.next() {
        #[cfg(unix)]
        if p == "-V" || p == "--version" {
            println!(
                "{APP_NAME} {} ({} {})",
                env!("CARGO_PKG_VERSION"),
                if cfg!(target_os = "macos") {
                    "macOS"
                } else {
                    "Linux"
                },
                std::env::consts::ARCH
            );
            return Ok(());
        }
        #[cfg(unix)]
        if p == "-h" || p == "--help" {
            println!("{APP_NAME} {}\n  auralismusic [--profile DIR] [FILE|DIRECTORY ...]\n  auralismusic --version",env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        if p == "--profile" {
            profile = Some(
                args.next()
                    .map(PathBuf::from)
                    .ok_or("--profile 需要指定数据目录")?,
            );
            continue;
        }
        if cfg!(debug_assertions) && p == "--smoke" {
            smoke = args.next().map(PathBuf::from);
            continue;
        }
        let p = PathBuf::from(p);
        if p.is_file() || p.is_dir() {
            files.push(p)
        }
    }
    if let Some(dir) = &smoke {
        profile = Some(dir.join("profile"))
    }
    #[cfg(target_os = "linux")]
    if !linux::has_display() {
        return Err(
            "需要图形桌面，请在 X11 或 Wayland 会话中启动。A graphical desktop is required.".into(),
        );
    }
    let store = store::Store::open(profile).map_err(|e| format!("无法创建播放器数据目录\n{e}"))?;
    let http = provider::Http::new().map_err(|e| e.to_string())?;
    let icon = eframe::icon_data::from_png_bytes(APP_ICON).map_err(|e| e.to_string())?;
    let size = store
        .load::<Option<[f32; 2]>>("window.json")
        .filter(|[w, h]| w.is_finite() && h.is_finite() && *w >= 820. && *h >= 550.)
        .unwrap_or([1152., 765.]);
    let viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_app_id(if cfg!(unix) {
            "io.github.sweetljk.AuralisMusic"
        } else {
            concat!(env!("CARGO_PKG_NAME"), ".Desktop")
        })
        .with_icon(icon)
        .with_inner_size(if smoke.is_some() { [1280., 850.] } else { size })
        .with_min_inner_size([820., 550.])
        .with_resizable(true)
        .with_decorations(false)
        .with_transparent(true)
        .with_drag_and_drop(true)
        .with_clamp_size_to_monitor_size(true);
    let viewport = if smoke.is_some() {
        viewport
            .with_active(false)
            .with_taskbar(false)
            // AppKit may suspend redraws for a completely occluded window.
            .with_position(if cfg!(target_os = "macos") {
                [24., 58.]
            } else {
                [-3200., -2500.]
            })
    } else {
        viewport
    };
    let options = eframe::NativeOptions {
        viewport,
        centered: smoke.is_none(),
        #[cfg(target_os = "linux")]
        event_loop_builder: linux::backend(),
        vsync: true,
        multisampling: if cfg!(unix) { 0 } else { 4 },
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| Ok(Box::new(ui::Desktop::new(cc, store, http, files, smoke)))),
    )
    .map_err(|e| format!("播放器启动失败\n{e}"))
}
