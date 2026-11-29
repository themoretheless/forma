//! Colour transitions of a control.

fn premul(color: [u8; 4]) -> [f32; 4] {
    let a = color[3] as f32;
    let factor = a / 255.;
    [
        color[0] as f32 * factor,
        color[1] as f32 * factor,
        color[2] as f32 * factor,
        a,
    ]
}

pub(crate) struct Animation {
    pub(crate) from: [f32; 4],
    pub(crate) current: [f32; 4],
    pub(crate) target: [f32; 4],
    pub(crate) elapsed: f32,
    pub(crate) duration: f32,
}
impl Animation {
    pub(crate) fn new(color: [u8; 4]) -> Self {
        let c = premul(color);
        Self {
            from: c,
            current: c,
            target: c,
            elapsed: 0.,
            duration: 0.,
        }
    }
    pub(crate) fn target(&mut self, color: [u8; 4], duration: f32) {
        let c = premul(color);
        if c != self.target {
            let scaled = if self.active() && c == self.from && self.duration > 0. {
                duration * (self.elapsed / self.duration).clamp(0., 1.)
            } else {
                duration
            };
            self.from = self.current;
            self.target = c;
            self.duration = scaled;
            self.elapsed = 0.;
            if scaled == 0. {
                self.current = c;
            }
        }
    }
    pub(crate) fn active(&self) -> bool {
        self.current != self.target && self.elapsed < self.duration
    }
    pub(crate) fn tick(&mut self, dt: f32) -> bool {
        if !self.active() {
            return false;
        }
        self.elapsed = (self.elapsed + dt).min(self.duration);
        let t = self.elapsed / self.duration;
        let eased = t * t * (3. - 2. * t);
        for k in 0..4 {
            self.current[k] = self.from[k] + (self.target[k] - self.from[k]) * eased;
        }
        if t == 1. {
            self.current = self.target;
        }
        self.active()
    }
    pub(crate) fn color(&self) -> [u8; 4] {
        let a = self.current[3].clamp(0., 255.);
        if a <= 0.5 {
            return [0, 0, 0, 0];
        }
        let inv = 255. / a;
        [
            (self.current[0] * inv).round().clamp(0., 255.) as u8,
            (self.current[1] * inv).round().clamp(0., 255.) as u8,
            (self.current[2] * inv).round().clamp(0., 255.) as u8,
            a.round() as u8,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_black_to_light_preserves_target_hue_without_darkening() {
        let mut anim = Animation::new([0, 0, 0, 0]);
        let target = [238, 233, 223, 255];
        anim.target(target, 180.);

        let mut prev_alpha = 0;
        for _ in 0..5 {
            anim.tick(30.);
            let c = anim.color();
            assert!(c[3] > prev_alpha && c[3] < 255);
            prev_alpha = c[3];
            assert!((c[0] as i16 - 238).abs() <= 1, "unexpected R: {c:?}");
            assert!((c[1] as i16 - 233).abs() <= 1, "unexpected G: {c:?}");
            assert!((c[2] as i16 - 223).abs() <= 1, "unexpected B: {c:?}");
        }

        anim.tick(180.);
        assert_eq!(anim.color(), target);

        anim.target([0, 0, 0, 0], 180.);
        anim.tick(90.);
        let mid_out = anim.color();
        assert!(mid_out[3] > 0 && mid_out[3] < 255);
        assert!(
            (mid_out[0] as i16 - 238).abs() <= 1,
            "unexpected R on fade out: {mid_out:?}"
        );
        assert!(
            (mid_out[1] as i16 - 233).abs() <= 1,
            "unexpected G on fade out: {mid_out:?}"
        );
        assert!(
            (mid_out[2] as i16 - 223).abs() <= 1,
            "unexpected B on fade out: {mid_out:?}"
        );

        anim.tick(180.);
        assert_eq!(anim.color(), [0, 0, 0, 0]);
    }

    #[test]
    fn opaque_and_semitransparent_colors_blend_premultiplied() {
        let mut opaque = Animation::new([100, 150, 200, 255]);
        opaque.target([200, 50, 100, 255], 100.);
        opaque.tick(50.);
        assert_eq!(opaque.color(), [150, 100, 150, 255]);
        opaque.tick(50.);
        assert_eq!(opaque.color(), [200, 50, 100, 255]);

        let mut semi = Animation::new([255, 0, 0, 51]);
        semi.target([0, 0, 255, 255], 100.);
        semi.tick(50.);
        let c = semi.color();
        assert_eq!(c[3], 153);
        assert!(c[2] > c[0] * 4, "higher-alpha target dominates RGB: {c:?}");
    }

    #[test]
    fn reversing_mid_transition_scales_duration_proportionally() {
        let mut anim = Animation::new([0, 0, 0, 0]);
        anim.target([238, 233, 223, 255], 180.);
        assert!(anim.tick(45.));
        anim.target([0, 0, 0, 0], 180.);
        assert!(
            (anim.duration - 45.).abs() < 1e-4,
            "duration={}",
            anim.duration
        );
        assert!(!anim.tick(46.));
        assert_eq!(anim.color(), [0, 0, 0, 0]);

        anim.target([238, 233, 223, 255], 180.);
        assert_eq!(anim.duration, 180.);
    }
}
