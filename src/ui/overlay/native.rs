//! WGL's TRANSPARENT_ARB flag describes color-key transparency. glutin may
//! clear winit's transparent flag when creating an extra viewport, even though
//! the framebuffer contains premultiplied alpha. Enable DWM composition on
//! the exact window bound for painting, independently of the main window.
mod compat;
use super::*;
use crate::ui::liquid::Background;
use windows_sys::Win32::Graphics::{
    Dwm::{DwmEnableBlurBehindWindow, DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND},
    Gdi::{CreateRectRgn, DeleteObject, WindowFromDC},
    OpenGL::wglGetCurrentDC,
};
use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::ClientToScreen};

use parking_lot::Mutex;
use std::sync::Arc;
use windows::{
    core::{Interface, Result as WinResult},
    Foundation::Numerics::Vector2,
    System::{DispatcherQueue, DispatcherQueueController},
    Win32::{
        Foundation::HWND,
        System::WinRT::{
            Composition::ICompositorDesktopInterop, CreateDispatcherQueueController,
            DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
        },
    },
    UI::Composition::{
        CompositionRoundedRectangleGeometry, Compositor, Desktop::DesktopWindowTarget, SpriteVisual,
    },
};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};

use windows_sys::Win32::{
    Foundation::{HWND as RawWindow, RECT},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

// A composition target on the GL window would sit above the text. Give the
// backdrop its own input-transparent surface directly beneath that window.
struct Host {
    front: isize,
    back: isize,
}
impl Host {
    fn new(front: isize, topmost: bool) -> WinResult<Self> {
        use std::ptr::null_mut;
        use windows_sys::core::w;
        // SAFETY: Both windows belong to the UI thread. STATIC is a system
        // class. There is no redirected client bitmap or interactive content.
        unsafe {
            let style = WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW
                | WS_EX_TRANSPARENT
                | WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_LAYERED
                | if topmost { WS_EX_TOPMOST } else { 0 };
            let back = CreateWindowExW(
                style,
                w!("STATIC"),
                std::ptr::null(),
                WS_POPUP | WS_DISABLED,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            );
            if back.is_null() {
                return Err(windows::core::Error::from_win32());
            }
            let host = Self {
                front,
                back: back as isize,
            };
            if SetLayeredWindowAttributes(back, 0, 255, LWA_ALPHA) == 0 {
                return Err(windows::core::Error::from_win32());
            }
            if SetWindowSubclass(front as _, Some(follow_front), back as usize, 0) == 0 {
                return Err(windows::core::Error::from_win32());
            }
            Ok(host)
        }
    }
    fn enable_modern(&self) -> WinResult<()> {
        let enabled = 1i32;
        // SAFETY: The host owns the HWND and the BOOL is valid for this call.
        // Only Windows 11+ supports this attribute. Never require it for a
        // compatibility surface.
        let result = unsafe {
            DwmSetWindowAttribute(
                self.back as _,
                DWMWA_USE_HOSTBACKDROPBRUSH as u32,
                std::ptr::from_ref(&enabled).cast(),
                std::mem::size_of_val(&enabled) as u32,
            )
        };
        windows::core::HRESULT(result).ok()
    }
    fn position(&self) {
        // SAFETY: The owning Pane holds the window until its target is closed.
        unsafe {
            place(self.front as _, self.back as _);
        }
    }
}
unsafe fn place(front: RawWindow, back: RawWindow) {
    let mut b = std::mem::zeroed::<RECT>();
    let mut origin = POINT { x: 0, y: 0 };
    if IsWindowVisible(front) == 0
        || IsIconic(front) != 0
        || GetClientRect(front, &mut b) == 0
        || ClientToScreen(front, &mut origin) == 0
        || b.right < 2
        || b.bottom < 2
    {
        ShowWindow(back, SW_HIDE);
        return;
    }
    // Follow the player's z-order band when Always on top changes. The
    // transparent host must never stay above a normal or minimized player.
    let topmost = |w| GetWindowLongPtrW(w, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
    if topmost(front) != topmost(back) {
        let after = if topmost(front) {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        SetWindowPos(
            back,
            after,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
        );
    }
    SetWindowPos(
        back,
        front,
        origin.x,
        origin.y,
        b.right - b.left,
        b.bottom - b.top,
        SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
    );
}
// No pointers to Rust objects cross the message loop. The subclass ID is
// the HWND of the associated, non-interactive, background surface.
unsafe extern "system" fn follow_front(
    front: RawWindow,
    message: u32,
    w: usize,
    l: isize,
    id: usize,
    _: usize,
) -> isize {
    let back = id as RawWindow;
    match message {
        WM_WINDOWPOSCHANGED => place(front, back),
        WM_NCDESTROY => {
            RemoveWindowSubclass(front, Some(follow_front), id);
            ShowWindow(back, SW_HIDE);
        }
        _ => {}
    }
    DefSubclassProc(front, message, w, l)
}
impl Drop for Host {
    fn drop(&mut self) {
        // SAFETY: Detach the callback before destroying our own surface.
        unsafe {
            RemoveWindowSubclass(self.front as _, Some(follow_front), self.back as usize);
            DestroyWindow(self.back as _);
        }
    }
}
// This DWM call enables per-pixel WGL alpha. It does not supply the blur
// on current Windows versions and must not be gated on compositor support.
fn enable_alpha(hwnd: RawWindow) {
    // SAFETY: The HWND is borrowed on its UI thread. DWM copies the region.
    unsafe {
        let region = CreateRectRgn(0, 0, -1, -1);
        if !region.is_null() {
            let params = DWM_BLURBEHIND {
                dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
                fEnable: 1,
                hRgnBlur: region,
                fTransitionOnMaximized: 0,
            };
            DwmEnableBlurBehindWindow(hwnd, &params);
            DeleteObject(region);
        }
    }
}

fn effects_enabled() -> bool {
    windows::UI::ViewManagement::UISettings::new()
        .and_then(|settings| settings.AdvancedEffectsEnabled())
        .unwrap_or(false)
}

struct Pane {
    host: Host,
    background: Background,
    target: DesktopWindowTarget,
    surface: SpriteVisual,
    shape: CompositionRoundedRectangleGeometry,
}
impl Drop for Pane {
    fn drop(&mut self) {
        let _ = self.target.Close();
    }
}
#[derive(Default)]
struct Controller {
    panes: [Option<Pane>; 3], // song card, island, main window
    window: Option<(isize, [u32; 2], u32, Instant)>,
    background: Background,
    preference: compat::Preference,
    ui: Option<Compositor>,
    queue: Option<DispatcherQueueController>,
}
impl Controller {
    fn resize(
        &mut self,
        hwnd: isize,
        id: usize,
        size: [u32; 2],
        radius: f32,
    ) -> WinResult<Background> {
        // Respect Windows' transparency preference. The GL pass already
        // draws a translucent lens even when the native blur is unavailable.
        if id == 3 && compat::high_contrast() {
            self.panes[id - 1] = None;
            return Ok(Background::HighContrast);
        }
        if self.preference == compat::Preference::Transparent || !effects_enabled() {
            self.panes[id - 1] = None;
            return Ok(Background::Translucent);
        }
        if self.ui.is_none() {
            if self.queue.is_none() && DispatcherQueue::GetForCurrentThread().is_err() {
                let opts = DispatcherQueueOptions {
                    dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
                    threadType: DQTYPE_THREAD_CURRENT,
                    apartmentType: DQTAT_COM_NONE,
                };
                // SAFETY: Bind to the current UI thread and reuse its COM apartment.
                self.queue = Some(unsafe { CreateDispatcherQueueController(opts)? });
            }
            self.ui = Some(Compositor::new()?);
        }
        let ui = self.ui.as_ref().unwrap();
        let pane = &mut self.panes[id - 1];
        if pane.as_ref().is_none_or(|p| p.host.front != hwnd) {
            *pane = None;
            let host = Host::new(hwnd, id != 3)?;
            let background = self.preference.select(
                || host.enable_modern().is_ok(),
                || compat::enable_brush(host.back as _),
            );
            if background == Background::Translucent {
                return Ok(background);
            }
            let interop = ui.cast::<ICompositorDesktopInterop>()?;
            // SAFETY: The host is owned on this thread and outlives the target.
            let target = unsafe { interop.CreateDesktopWindowTarget(HWND(host.back), false)? };
            let surface = ui.CreateSpriteVisual()?;
            let shape = ui.CreateRoundedRectangleGeometry()?;
            let clip = ui.CreateGeometricClipWithGeometry(&shape)?;
            let brush = ui.CreateHostBackdropBrush()?;
            surface.SetBrush(&brush)?;
            surface.SetClip(&clip)?;
            target.SetRoot(&surface)?;
            *pane = Some(Pane {
                host,
                background,
                target,
                surface,
                shape,
            });
        }
        let pane = pane.as_ref().unwrap();
        let w = size[0] as f32;
        let h = size[1] as f32;
        let inset = if radius > 0. { 1. } else { 0. };
        let rad = (radius.min(w.min(h) * 0.5) - inset).max(0.);
        pane.surface.SetSize(Vector2 { X: w, Y: h })?;
        // Blend back a little detail. The system blur alone softens even
        // broad contours, especially at the scale of a full player window.
        // Leave 45% of the real desktop visible behind the legacy brush
        // even if a driver accepts the policy but supplies a black texture.
        pane.surface
            .SetOpacity(if pane.background == Background::LegacyBlur {
                0.55
            } else if id == 3 {
                0.86
            } else {
                0.85
            })?;
        pane.shape.SetOffset(Vector2 { X: inset, Y: inset })?;
        pane.shape.SetSize(Vector2 {
            X: (w - 2. * inset).max(0.),
            Y: (h - 2. * inset).max(0.),
        })?;
        pane.shape.SetCornerRadius(Vector2 { X: rad, Y: rad })?;
        pane.host.position();
        Ok(pane.background)
    }

    fn clear_player(&mut self) {
        self.panes[2] = None;
        self.window = None;
        self.background = Background::Translucent;
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.panes = [None, None, None];
        if let Some(ui) = self.ui.take() {
            let _ = ui.Close();
        }
        if let Some(q) = self.queue.take() {
            let _ = q.ShutdownQueueAsync();
        }
    }
}
#[derive(Default)]
pub(super) struct Backdrop(Arc<Mutex<Controller>>);
impl Backdrop {
    // Only mutate Composition on the UI thread. Recheck system transparency
    // at a low cadence and keep the brush alive across frames and page changes.
    pub(super) fn player(&self, hwnd: Option<isize>, size: [u32; 2], radius: f32) -> Background {
        let mut controller = self.0.lock();
        let Some(hwnd) = hwnd else {
            controller.clear_player();
            return controller.background;
        };
        if size[0] < 2 || size[1] < 2 {
            return controller.background;
        }
        match controller.window {
            Some((front, old_size, rad, time)) if front == hwnd => {
                if old_size == size
                    && rad == radius.to_bits()
                    && time.elapsed() < Duration::from_secs(2)
                {
                    return controller.background;
                }
            }
            _ => {
                controller.clear_player();
                enable_alpha(hwnd as _);
            }
        }
        controller.background = controller
            .resize(hwnd, 3, size, radius)
            .unwrap_or_else(|_| {
                controller.panes[2] = None;
                Background::Translucent
            });
        controller.window = Some((hwnd, size, radius.to_bits(), Instant::now()));
        controller.background
    }

    pub(super) fn hide(&self, active: [bool; OVERLAY_COUNT]) {
        for (i, v) in active.iter().skip(1).enumerate() {
            if !*v {
                self.0.lock().panes[i] = None;
            }
        }
    }
    pub(super) fn prepare(&self, ctx: &Context, index: usize, scale: f32, _title: &str) -> bool {
        let manager = self.0.clone();
        let scale = scale * ctx.pixels_per_point();
        let callback = eframe::egui_glow::CallbackFn::new(move |info, _painter| {
            // SAFETY: egui_glow invokes this callback on the window's render
            // thread with its GL context current. The DC and HWND are borrowed.
            unsafe {
                let dc = wglGetCurrentDC();
                if dc.is_null() {
                    return;
                }
                let hwnd = WindowFromDC(dc);
                if hwnd.is_null() {
                    return;
                }
                enable_alpha(hwnd);
                if index != 0 && index < OVERLAY_COUNT {
                    let mut controller = manager.lock();
                    if controller
                        .resize(
                            hwnd as isize,
                            index,
                            info.screen_size_px,
                            if index == 1 {
                                24. * scale
                            } else {
                                info.screen_size_px[1] as f32 * 0.5
                            },
                        )
                        .is_err()
                    {
                        controller.panes[index - 1] = None;
                    }
                }
            }
        });
        ctx.layer_painter(LayerId::background())
            .add(egui::PaintCallback {
                rect: ctx.screen_rect(),
                callback: std::sync::Arc::new(callback),
            });
        true
    }
}
