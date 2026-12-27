use super::*;

fn bounded(v: Vec2, limit: f32) -> Vec2 {
    if v.length_sq() > limit * limit {
        v.normalized() * limit
    } else {
        v
    }
}

#[derive(Default)]
pub(super) struct Motion {
    pub row: f32,
    velocity: f32,
    cursor: Option<Pos2>,
    pub offset: Vec2,
    speed: Vec2,
}

impl Motion {
    pub fn update(&mut self, target: usize, dt: f32, snap: bool, cursor: Option<Pos2>) {
        let target = target as f32;
        let dt = dt.clamp(0., 0.05);
        if snap || (target - self.row).abs() > 4. {
            self.row = target;
            self.velocity = 0.;
        }
        if snap || cursor.is_none() {
            self.offset = Vec2::ZERO;
            self.speed = Vec2::ZERO;
            self.cursor = None;
        }
        let displacement = cursor
            .zip(self.cursor)
            .map(|(p, prev)| p - prev)
            .unwrap_or_default();
        self.cursor = cursor;
        // A screen change or a cursor warp should not throw the lyrics across the display.
        let target_sway = if displacement.length() > 360. {
            Vec2::ZERO
        } else {
            bounded(-displacement * (0.008 / dt.max(0.005)), 13.)
        };
        // Small fixed-size substeps keep the damped springs stable when minimized.
        let steps = (dt * 120.).ceil().max(1.) as u32;
        let step = dt / steps as f32;
        for _ in 0..steps {
            self.velocity += ((target - self.row) * 150. - self.velocity * 22.) * step;
            self.row += self.velocity * step;
            self.speed += ((target_sway - self.offset) * 227. - self.speed * 16.6) * step;
            self.offset = bounded(self.offset + self.speed * step, 16.);
        }
        if (self.row - target).abs() < 0.001 && self.velocity.abs() < 0.015 {
            self.row = target;
            self.velocity = 0.;
        }
    }
    pub fn moving(&self) -> bool {
        self.velocity.abs() > 0.01 || self.speed.length_sq() > 0.1 || self.offset.length_sq() > 0.01
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Theme {
    accent: C,
    hues: [C; 3],
}

fn bright(color: C) -> C {
    let max = color.r().max(color.g()).max(color.b());
    if max < 13 {
        return C::WHITE;
    }
    let channel = |v: u8| (v as f32 * 255. / max as f32).round() as u8;
    C::from_rgb(channel(color.r()), channel(color.g()), channel(color.b()))
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            accent: C::from_rgb(255, 174, 204),
            hues: [C::from_rgb(255, 174, 204); 3],
        }
    }
}
impl Theme {
    pub fn art(art: &Art) -> Self {
        Self {
            accent: bright(art.accent),
            hues: art.palette.map(bright),
        }
    }
    pub fn blend(self, to: Self, t: f32) -> Self {
        Self {
            accent: bright(mix(self.accent, to.accent, t)),
            hues: std::array::from_fn(|i| bright(mix(self.hues[i], to.hues[i], t))),
        }
    }
    fn ramp(self, u: f32, cycle: bool) -> C {
        let at = if cycle {
            u.rem_euclid(1.) * 3.
        } else {
            u.clamp(0., 1.) * 2.
        };
        let i = (at.floor() as usize).min(2);
        bright(mix(self.hues[i], self.hues[(i + 1) % 3], at.fract()))
    }
    pub fn ink(self, prefs: &CockpitSettings, u: f32, row: usize, t: f32) -> C {
        let line = row as f32;
        match prefs.colors {
            1 => {
                let [r, g, b] = prefs.color;
                bright(C::from_rgb(r, g, b))
            }
            2 => self.ramp(u, false),
            3 => egui::ecolor::Hsva::new(
                (u * 0.55 + line * 0.06 + t * 0.12).rem_euclid(1.),
                0.72,
                1.,
                1.,
            )
            .into(),
            4 if self.hues[0] != self.hues[1] => self.ramp(u * 0.6 - t * 0.08 + line * 0.05, true),
            4 => {
                let col = self.accent;
                let other = C::from_rgb(col.b(), col.r(), col.g());
                bright(mix(
                    col,
                    other,
                    0.30 * (1. + (u * 3. - t * 0.9 + line * 0.4).sin()),
                ))
            }
            _ => self.accent,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeking_and_pointer_sway_are_bounded_and_settle() {
        let mut m = Motion::default();
        m.update(1, 0.016, true, Some(pos2(0., 0.)));
        m.update(2, 0.016, false, Some(pos2(35., 10.)));
        assert!(m.row > 1. && m.row < 2. && m.offset.x < 0.);
        for i in 2..120 {
            m.update(2, 0.03, false, Some(pos2(i as f32 * 35., 10.)));
            assert!(m.offset.length() < 16.01);
        }
        for _ in 0..120 {
            m.update(2, 0.016, false, Some(pos2(4165., 10.)))
        }
        assert_eq!(m.row, 2.);
        assert!(!m.moving());
        m.update(19, 0.016, false, None);
        assert_eq!(m.row, 19.);
        assert_eq!(m.offset, Vec2::ZERO);
        m.update(0, 0.016, true, None);
        assert_eq!(m.row, 0.);
    }
    #[test]
    fn five_color_modes_and_white_fallback() {
        let t = Theme {
            accent: C::GREEN,
            hues: [C::RED, C::GREEN, C::BLUE],
        };
        let mut p = CockpitSettings::default();
        assert_eq!(t.ink(&p, 0., 0, 1.), C::GREEN);
        p.colors = 1;
        assert_eq!(t.ink(&p, 1., 0, 1.), C::from_rgb(142, 197, 255));
        p.color = [0; 3];
        assert_eq!(t.ink(&p, 0., 0, 0.), C::WHITE);
        p.colors = 2;
        assert_eq!(t.ink(&p, 0., 0, 1.), C::RED);
        assert_eq!(t.ink(&p, 1., 0, 1.), C::BLUE);
        for mode in [3, 4] {
            p.colors = mode;
            assert_ne!(t.ink(&p, 0.4, 5, 1.), t.ink(&p, 0.4, 5, 2.));
        }
    }
}
