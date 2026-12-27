//! Optional glass refraction. Windows composites a slightly magnified copy of
//! the scene behind the text, clipped to our glyphs. No desktop pixels enter
//! the player. The GL bevel remains usable without this Windows feature.
use super::{
    text::{Projection, Strip},
    *,
};
use std::ptr::{null, null_mut};
use std::sync::{
    atomic::{AtomicIsize, Ordering},
    Arc,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::{Gdi::*, OpenGL::wglGetCurrentDC},
        UI::{Magnification::*, WindowsAndMessaging::*},
    },
};

const ZOOM: f32 = 1.023;
type Geometry = Vec<(TextureId, [i32; 4])>;

#[derive(Default)]
pub(super) struct Lens {
    front: Arc<AtomicIsize>,
    host: Option<Host>,
    failed: bool,
    shape: Geometry,
    refreshed: Option<Instant>,
}

impl Lens {
    pub(super) fn present(&mut self, c: &Canvas, parts: &[(&Strip, Projection)], opacity: f32) {
        if self.failed {
            return;
        }
        let front = self.front.load(Ordering::Relaxed) as HWND;
        if front.is_null() {
            let id = self.front.clone();
            let cb = eframe::egui_glow::CallbackFn::new(move |_, _| {
                // SAFETY: This callback runs on the viewport's UI thread.
                // Only borrow the HWND of our current WGL drawable.
                unsafe {
                    let dc = wglGetCurrentDC();
                    if !dc.is_null() {
                        id.store(WindowFromDC(dc) as isize, Ordering::Relaxed);
                    }
                }
            });
            c.p.add(egui::PaintCallback {
                rect: c.ctx().screen_rect(),
                callback: Arc::new(cb),
            });
            c.ctx().request_repaint();
            return;
        }
        if parts.is_empty() {
            self.host = None;
            self.shape.clear();
            return;
        }
        let scale = c.s * c.ctx().pixels_per_point();
        let signature: Geometry = parts.iter().map(|(s, p)| s.geometry(*p, scale)).collect();
        let dirty = self.shape != signature;
        if !dirty
            && self
                .refreshed
                .is_some_and(|t| t.elapsed() < Duration::from_millis(32))
        {
            return;
        }
        self.refreshed = Some(Instant::now());
        if self.host.is_none() {
            self.host = Host::new(front);
        }
        let result = self.host.as_mut().is_some_and(|host| {
            if dirty {
                let mut spans = Vec::new();
                for (s, p) in parts {
                    s.spans(*p, scale, |y, x, right| spans.push((y, x, right)));
                }
                if !host.clip(spans) {
                    return false;
                }
            }
            host.update(front, opacity)
        });
        if !result {
            // A protected desktop or unsupported compositor must never leave
            // an unmasked rectangle or interrupt ordinary lyrics.
            self.host = None;
            self.failed = true;
        }
        self.shape = signature;
    }

    #[cfg(debug_assertions)]
    pub(super) fn active(&self) -> bool {
        self.host.is_some()
    }
}

struct Host {
    back: HWND,
    control: HWND,
    area: [i32; 4],
    opacity: u8,
}
impl Host {
    fn new(front: HWND) -> Option<Self> {
        // SAFETY: No global lens or input transform is installed. Both
        // windows are our own non-activating surfaces on the UI thread.
        unsafe {
            if IsWindow(front) == 0 || MagInitialize() == 0 {
                return None;
            }
            let mut host = Self {
                back: null_mut(),
                control: null_mut(),
                area: [0; 4],
                opacity: 0,
            };
            host.back = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_TRANSPARENT,
                w!("STATIC"),
                null(),
                WS_POPUP | WS_CLIPCHILDREN | WS_DISABLED,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            if host.back.is_null() || SetLayeredWindowAttributes(host.back, 0, 0, LWA_ALPHA) == 0 {
                return None;
            }
            host.control = CreateWindowExW(
                0,
                WC_MAGNIFIER,
                null(),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                1,
                1,
                host.back,
                null_mut(),
                null_mut(),
                null(),
            );
            if host.control.is_null() {
                return None;
            }
            let mut transform = MAGTRANSFORM {
                v: [ZOOM, 0., 0., 0., ZOOM, 0., 0., 0., 1.],
            };
            let mut exclude = [front, host.back];
            if MagSetWindowTransform(host.control, &mut transform) == 0
                || MagSetWindowFilterList(
                    host.control,
                    MW_FILTERMODE_EXCLUDE,
                    2,
                    exclude.as_mut_ptr(),
                ) == 0
            {
                return None;
            }
            Some(host)
        }
    }

    fn clip(&self, spans: Vec<(i32, i32, i32)>) -> bool {
        let Some(data) = region_data(spans) else {
            return false;
        };
        // SAFETY: data is a DWORD-aligned RGNDATAHEADER followed by sorted
        // non-overlapping RECTs. A successful SetWindowRgn owns the HRGN.
        unsafe {
            let region = ExtCreateRegion(null(), (data.len() * 4) as u32, data.as_ptr().cast());
            if region.is_null() {
                return false;
            }
            if SetWindowRgn(self.back, region, 1) == 0 {
                DeleteObject(region);
                return false;
            }
            true
        }
    }

    fn update(&mut self, front: HWND, amount: f32) -> bool {
        // SAFETY: Clip and exclusions are in place before the first show.
        // Rectangles passed to the child control use physical screen pixels.
        unsafe {
            let mut b = std::mem::zeroed::<RECT>();
            if GetWindowRect(front, &mut b) == 0 {
                return false;
            }
            if IsWindowVisible(front) == 0 || IsIconic(front) != 0 {
                ShowWindow(self.back, SW_HIDE);
                self.area = [0; 4];
                return true;
            }
            let (w, h) = (b.right - b.left, b.bottom - b.top);
            if w < 1 || h < 1 {
                return false;
            }
            let area = [b.left, b.top, w, h];
            if area != self.area
                && SetWindowPos(
                    self.control,
                    null_mut(),
                    0,
                    0,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                ) == 0
            {
                return false;
            }
            let inset = |n: i32| (n as f32 * (1. - ZOOM.recip()) * 0.5).round() as i32;
            let (x, y) = (inset(w), inset(h));
            let sample = RECT {
                left: b.left + x,
                top: b.top + y,
                right: b.right - x,
                bottom: b.bottom - y,
            };
            if MagSetWindowSource(self.control, sample) == 0 {
                return false;
            }
            let opacity = (amount * 147.) as u8;
            if opacity != self.opacity {
                if SetLayeredWindowAttributes(self.back, 0, opacity, LWA_ALPHA) == 0 {
                    return false;
                }
                self.opacity = opacity;
            }
            if area != self.area {
                if SetWindowPos(
                    self.back,
                    front,
                    b.left,
                    b.top,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
                ) == 0
                {
                    return false;
                }
                self.area = area;
            }
            InvalidateRect(self.control, null(), 0);
            true
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        // SAFETY: Destroying the host also releases the child control. There
        // is one successful MagInitialize per host, including error paths.
        unsafe {
            if !self.back.is_null() {
                DestroyWindow(self.back);
            }
            MagUninitialize();
        }
    }
}

// Pack an RGNDATAHEADER and RECT runs, with no padding between them.
// Signed window coordinates and DWORDs both occupy one 32-bit slot.
fn region_data(mut spans: Vec<(i32, i32, i32)>) -> Option<Vec<i32>> {
    if spans.is_empty() || spans.len() > 200_000 {
        return None;
    }
    spans.sort_unstable();
    let mut data = vec![32, RDH_RECTANGLES as i32, 0, 0, i32::MAX, i32::MAX, 0, 0];
    for (y, left, right) in spans {
        data[4] = data[4].min(left);
        data[5] = data[5].min(y);
        data[6] = data[6].max(right);
        data[7] = data[7].max(y + 1);
        let n = data.len();
        if n > 8 && data[n - 3] == y && data[n - 2] >= left {
            data[n - 2] = data[n - 2].max(right);
        } else {
            data.extend_from_slice(&[left, y, right, y + 1]);
        }
    }
    data[2] = (data.len() / 4 - 2) as i32;
    data[3] = data[2] * 16;
    Some(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regions_are_tightly_clipped_sorted_and_without_overlaps() {
        assert!(region_data(Vec::new()).is_none());
        let data = region_data(vec![(32, 1, 2), (31, 6, 12), (31, 3, 8), (31, 15, 19)]).unwrap();
        assert_eq!(std::mem::size_of::<RGNDATAHEADER>(), 32);
        assert_eq!(&data[..8], &[32, 1, 3, 48, 1, 31, 19, 33]);
        assert_eq!(&data[8..], &[3, 31, 12, 32, 15, 31, 19, 32, 1, 32, 2, 33]);
    }
}
