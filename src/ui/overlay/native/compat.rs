//! Windows 10 does not implement DWMWA_USE_HOSTBACKDROPBRUSH. Use its
//! optional accent policy to enable a host backdrop on the same clipped
//! surface. Any failure leaves per-pixel window alpha available.
use super::{Background, RawWindow};
use std::{ffi::c_void, mem::size_of, ptr};
use windows_sys::{
    core::{s, w},
    Win32::{
        System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST},
        },
    },
};

// Optional process-local override for diagnosing compositor/driver issues.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Preference {
    Auto,
    Legacy,
    Transparent,
}
impl Default for Preference {
    fn default() -> Self {
        match std::env::var("AURALIS_BACKDROP").as_deref() {
            Ok("legacy") => Self::Legacy,
            Ok("transparent") => Self::Transparent,
            _ => Self::Auto,
        }
    }
}

impl Preference {
    // Probe only as far as necessary. In particular, never apply an accent
    // policy on top of a working Windows 11 brush.
    pub(super) fn select(
        self,
        modern: impl FnOnce() -> bool,
        legacy: impl FnOnce() -> bool,
    ) -> Background {
        if self == Self::Auto && modern() {
            Background::Desktop
        } else if self != Self::Transparent && legacy() {
            Background::LegacyBlur
        } else {
            Background::Translucent
        }
    }
}

pub(super) fn high_contrast() -> bool {
    let mut settings = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        dwFlags: 0,
        lpszDefaultScheme: ptr::null_mut(),
    };
    // SAFETY: The system writes only to this caller-owned HIGHCONTRASTW.
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            settings.cbSize,
            ptr::from_mut(&mut settings).cast(),
            0,
        ) != 0
            && settings.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}

// WCA_ACCENT_POLICY is an optional desktop implementation detail. Resolve
// the function from the already loaded system library, never as a load-time
// dependency. The player doesn't need any companion DLLs.
#[repr(C)]
struct Attribute {
    id: i32,
    data: *mut c_void,
    size: usize,
}

type SetAttribute = unsafe extern "system" fn(RawWindow, *mut Attribute) -> i32;

pub(super) fn enable_brush(window: RawWindow) -> bool {
    const WCA_ACCENT_POLICY: i32 = 19;
    const ACCENT_ENABLE_HOSTBACKDROP: u32 = 5;
    // SAFETY: USER32 is an existing import of this desktop application.
    // policy contains state, flags, color and animation ID (four DWORDs).
    // Both buffers remain alive throughout the synchronous call.
    unsafe {
        let module = GetModuleHandleW(w!("user32.dll"));
        if module.is_null() {
            return false;
        }
        let Some(entry) = GetProcAddress(module, s!("SetWindowCompositionAttribute")) else {
            return false;
        };
        let set = std::mem::transmute::<unsafe extern "system" fn() -> isize, SetAttribute>(entry);
        let mut policy = [ACCENT_ENABLE_HOSTBACKDROP, 0, 0, 0];
        let mut attr = Attribute {
            id: WCA_ACCENT_POLICY,
            data: policy.as_mut_ptr().cast(),
            size: size_of::<[u32; 4]>(),
        };
        set(window, &mut attr) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_skips_unnecessary_apis_and_survives_missing_ones() {
        let unexpected = || panic!("unexpected backdrop API call");
        assert_eq!(
            Preference::Auto.select(|| true, unexpected),
            Background::Desktop
        );
        assert_eq!(
            Preference::Auto.select(|| false, || true),
            Background::LegacyBlur
        );
        assert_eq!(
            Preference::Auto.select(|| false, || false),
            Background::Translucent
        );
        assert_eq!(
            Preference::Legacy.select(unexpected, || true),
            Background::LegacyBlur
        );
        assert_eq!(
            Preference::Legacy.select(unexpected, || false),
            Background::Translucent
        );
        assert_eq!(
            Preference::Transparent.select(unexpected, unexpected),
            Background::Translucent
        );
    }
}
