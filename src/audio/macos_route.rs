//! Route selection is independent of the HAL. A saved device missing at
//! launch can fall back to the system default until it first appears.
//! A disconnected device that was already in use must not leak audio to
//! other speakers, so we then wait for the requested device to return.
pub(super) struct Route {
    missing_at_launch: Option<String>,
}

impl Route {
    pub(super) fn new(saved: String) -> Self {
        Self {
            missing_at_launch: (!saved.is_empty()).then_some(saved),
        }
    }

    pub(super) fn resolve(
        &mut self,
        name: &str,
        lookup: impl Fn(&str) -> Option<u32>,
    ) -> Option<u32> {
        let selected = lookup(name);
        if selected.is_none() && self.missing_at_launch.as_deref() == Some(name) {
            return lookup("");
        }
        self.missing_at_launch = None;
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn devices(default: u32, headphones: Option<u32>) -> impl Fn(&str) -> Option<u32> {
        move |name| match name {
            "" => Some(default),
            "USB" => headphones,
            _ => None,
        }
    }

    #[test]
    fn follow_default_only_when_requested() {
        let mut route = Route::new(String::new());
        assert_eq!(route.resolve("", devices(1, Some(1))), Some(1));
        assert_eq!(route.resolve("", devices(2, Some(1))), Some(2));
        assert_eq!(route.resolve("USB", devices(2, Some(1))), Some(1));
        assert_eq!(route.resolve("USB", devices(3, Some(1))), Some(1));
        assert_eq!(route.resolve("USB", devices(3, None)), None);
        assert_eq!(route.resolve("USB", devices(3, Some(5))), Some(5));
        assert_eq!(route.resolve("", devices(3, Some(5))), Some(3));
    }

    #[test]
    fn startup_fallback_ends_on_connection_or_manual_change() {
        let mut route = Route::new("USB".into());
        assert_eq!(route.resolve("USB", devices(1, None)), Some(1));
        assert_eq!(route.resolve("USB", devices(2, None)), Some(2));
        assert_eq!(route.resolve("USB", devices(2, Some(2))), Some(2));
        assert_eq!(route.resolve("USB", devices(2, None)), None);
        let mut route = Route::new("USB".into());
        assert_eq!(route.resolve("USB", devices(4, None)), Some(4));
        assert_eq!(route.resolve("", devices(3, None)), Some(3));
        assert_eq!(route.resolve("USB", devices(3, None)), None);
    }
}
