//! The point of view: where you are and which way you face.

use glam::{DMat3, DQuat, DVec2, DVec3, Mat4, Vec3};

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub pos: DVec3,
    pub rot: DQuat,
    /// Vertical field of view, radians.
    pub fov: f64,
    /// Lens shift in normalised device coordinates: moves the picture on
    /// screen (to keep an object clear of a panel) without turning the view.
    pub shift: DVec2,
}

impl Camera {
    pub fn forward(&self) -> DVec3 {
        self.rot * DVec3::NEG_Z
    }

    pub fn up(&self) -> DVec3 {
        self.rot * DVec3::Y
    }

    pub fn right(&self) -> DVec3 {
        self.rot * DVec3::X
    }

    /// View matrix without translation: everything is drawn relative to the
    /// camera, so large coordinates never reach the GPU.
    pub fn view_rotation(&self) -> Mat4 {
        Mat4::from_quat(self.rot.inverse().as_quat())
    }

    /// Screen position (CSS pixels) and depth for a point relative to the
    /// camera, or None if it is behind.
    pub fn project(&self, rel: DVec3, width: f64, height: f64) -> Option<(f64, f64, f64)> {
        let v = self.rot.inverse() * rel;
        if v.z > -1e-9 {
            return None;
        }
        let depth = -v.z;
        let f = 1.0 / (self.fov / 2.0).tan();
        let x = v.x * f / (width / height) / depth + self.shift.x;
        let y = v.y * f / depth + self.shift.y;
        Some(((x + 1.0) * 0.5 * width, (1.0 - y) * 0.5 * height, depth))
    }

    /// The projection matrix, lens shift included.
    pub fn projection(&self, aspect: f64, near: f32, far: f32) -> Mat4 {
        Mat4::from_translation(Vec3::new(self.shift.x as f32, self.shift.y as f32, 0.0))
            * Mat4::perspective_rh_gl(self.fov as f32, aspect as f32, near, far)
    }

    /// Pixels per display unit at a given depth.
    pub fn pixels_per_unit(&self, depth: f64, height: f64) -> f64 {
        height / (2.0 * (self.fov / 2.0).tan() * depth)
    }

    /// The line of sight through a point on the screen (CSS pixels): a unit
    /// vector in the world frame, the inverse of `project`.
    pub fn ray(&self, x: f64, y: f64, width: f64, height: f64) -> DVec3 {
        let f = 1.0 / (self.fov / 2.0).tan();
        let nx = 2.0 * x / width - 1.0 - self.shift.x;
        let ny = 1.0 - 2.0 * y / height - self.shift.y;
        (self.rot * DVec3::new(nx * (width / height) / f, ny / f, -1.0)).normalize()
    }
}

/// Where a line of sight (`Camera::ray`) crosses a ring: a flat annulus
/// about `center` (relative to the camera) with the given normal, between
/// the `inner` and `outer` radii. The crossing relative to the camera, if
/// there is one in front of it; none for a ring seen exactly edge-on,
/// which has no face to land on.
pub fn ring_hit(ray: DVec3, center: DVec3, normal: DVec3, inner: f64, outer: f64) -> Option<DVec3> {
    let along = ray.dot(normal);
    if along.abs() < 1e-9 {
        return None;
    }
    let t = center.dot(normal) / along;
    if t <= 0.0 {
        return None;
    }
    let p = ray * t;
    (inner..=outer).contains(&(p - center).length()).then_some(p)
}

/// A rotation that looks along `forward` with `up` roughly up.
pub fn look_rotation(forward: DVec3, up: DVec3) -> DQuat {
    let f = forward.normalize();
    let mut r = f.cross(up);
    if r.length_squared() < 1e-10 {
        r = f.cross(DVec3::X);
        if r.length_squared() < 1e-10 {
            r = f.cross(DVec3::Z);
        }
    }
    let r = r.normalize();
    let u = r.cross(f);
    DQuat::from_mat3(&DMat3::from_cols(r, u, -f)).normalize()
}

pub fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A body as it lies under a point on the screen, for `pick`: how far the
/// point is from the body's centre on screen, the radius of its disc there
/// (0 for one drawn as an outline, which hides nothing), the radius of the
/// target that counts as hitting it (its disc, or more for a body too small
/// to click on), all in pixels, its depth, and whether the point lies on
/// its rings (`ring_hit`).
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub index: usize,
    pub offset: f64,
    pub disc: f64,
    pub target: f64,
    pub depth: f64,
    pub ring: bool,
}

impl Hit {
    /// How far out in the target the point lies, 0 at the centre and 1 at
    /// its edge; a point on the rings alone is as far out as one can be.
    fn share(&self) -> f64 {
        if self.offset < self.target {
            self.offset / self.target
        } else {
            1.0
        }
    }
}

/// The body meant by a click at a point: of those whose targets hold the
/// point, the one it lies most centrally in, as a share of the target, so
/// that a small moon can be picked off the face of its planet. Nothing
/// behind the nearest disc the point lies on is picked, though: it is
/// hidden there (a moon behind its planet, Mercury behind the Sun), with no
/// marker or label to say so, and a click on the disc should select what
/// is drawn. A point on a planet's rings picks the planet, unless it lies
/// in some body's target too: the rings are its widest part on screen, and
/// a moon crossing them is still the smaller mark.
pub fn pick(hits: &[Hit]) -> Option<usize> {
    let covering = hits.iter().filter(|h| h.offset < h.disc).map(|h| h.depth).fold(f64::INFINITY, f64::min);
    hits.iter()
        .filter(|h| (h.offset < h.target || h.ring) && h.depth <= covering)
        .min_by(|a, b| a.share().total_cmp(&b.share()))
        .map(|h| h.index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_rotation_faces_forward() {
        let q = look_rotation(DVec3::new(1.0, 0.2, 0.3), DVec3::Y);
        let cam = Camera { pos: DVec3::ZERO, rot: q, fov: 1.0, shift: DVec2::ZERO };
        assert!((cam.forward() - DVec3::new(1.0, 0.2, 0.3).normalize()).length() < 1e-9);
        let (x, y, _) = cam.project(DVec3::new(1.0, 0.2, 0.3) * 5.0, 800.0, 600.0).unwrap();
        assert!((x - 400.0).abs() < 1e-6 && (y - 300.0).abs() < 1e-6);
        assert!(cam.up().y > 0.0);
        // Straight up or down, where `up` gives no sideways direction, it
        // still faces the way asked.
        for f in [DVec3::Y, DVec3::NEG_Y] {
            let q = look_rotation(f, DVec3::Y);
            assert!((q.length() - 1.0).abs() < 1e-9 && (q * DVec3::NEG_Z - f).length() < 1e-9, "{f}");
        }
    }

    #[test]
    fn project_agrees_with_the_projection_matrix() {
        // The labels are placed by `project`, the scene drawn through
        // `projection` and `view_rotation`: with a lens shift and a wide
        // screen both must put a point on the same pixel, or the labels
        // drift off the objects they name.
        let rot = look_rotation(DVec3::new(0.3, -0.2, -1.0), DVec3::Y);
        let cam = Camera { pos: DVec3::ZERO, rot, fov: 55f64.to_radians(), shift: DVec2::new(-0.35, 0.2) };
        let (w, h) = (1280.0, 720.0);
        let to_clip = cam.projection(w / h, 1e-5, 1e6) * cam.view_rotation();
        for p in [DVec3::new(1.0, 0.5, -4.0), DVec3::new(-3.0, 2.0, -10.0), DVec3::new(0.2, -0.7, -1.5), DVec3::new(5.0, 5.0, -3.0)] {
            let (x, y, depth) = cam.project(p, w, h).unwrap();
            let clip = to_clip * p.as_vec3().extend(1.0);
            let (gx, gy) = ((f64::from(clip.x / clip.w) + 1.0) * 0.5 * w, (1.0 - f64::from(clip.y / clip.w)) * 0.5 * h);
            assert!((x - gx).abs() < 0.01 && (y - gy).abs() < 0.01, "{p}: ({x}, {y}) on the labels, ({gx}, {gy}) on the canvas");
            assert!((depth - f64::from(clip.w)).abs() < 1e-4, "{p}: depth {depth} against {}", clip.w);
        }
        // A unit length across the view at depth d spans pixels_per_unit(d) pixels.
        let d = 7.0;
        let (ax, ay, _) = cam.project(cam.rot * DVec3::new(0.0, 0.0, -d), w, h).unwrap();
        let (bx, by, _) = cam.project(cam.rot * DVec3::new(0.0, 1.0, -d), w, h).unwrap();
        assert!((((bx - ax).powi(2) + (by - ay).powi(2)).sqrt() - cam.pixels_per_unit(d, h)).abs() < 1e-6);
        // Behind the camera there is no pixel.
        assert!(cam.project(cam.rot * DVec3::new(0.0, 0.0, 2.0), w, h).is_none());
    }

    #[test]
    fn a_click_picks_what_is_drawn_under_it() {
        let hit = |index, offset, disc, target, depth| Hit { index, offset, disc, target, depth, ring: false };
        // Mercury, a 5 px disc with the 14 px target of a body too small to
        // click on, lies behind the Sun's 44 px disc: the Sun is picked,
        // where the share of the target the point lies at (3/14 against
        // 20/44) would have picked hidden Mercury.
        let sun = hit(0, 20.0, 44.0, 44.0, 100.0);
        assert_eq!(pick(&[sun, hit(2, 3.0, 5.0, 14.0, 140.0)]), Some(0));
        // In front of the Sun the same point picks Mercury.
        assert_eq!(pick(&[sun, hit(2, 3.0, 5.0, 14.0, 60.0)]), Some(2));
        // A moon half behind its planet: a point on the half that shows
        // picks the moon, one on the half the planet covers picks the planet.
        let earth = |offset| hit(3, offset, 30.0, 30.0, 50.0);
        let moon = |offset| hit(5, offset, 15.0, 15.0, 58.0);
        assert_eq!(pick(&[earth(46.0), moon(6.0)]), Some(5));
        assert_eq!(pick(&[earth(28.0), moon(12.0)]), Some(3));
        // Beside the planet's disc, inside the moon's target only, the moon.
        assert_eq!(pick(&[earth(38.0), moon(12.0)]), Some(5));
        // A hypothetical world drawn as an outline hides nothing behind it.
        assert_eq!(pick(&[hit(45, 4.0, 0.0, 20.0, 10.0), hit(44, 2.0, 3.0, 14.0, 30.0)]), Some(44));
        // Nothing under the point.
        assert_eq!(pick(&[hit(0, 50.0, 44.0, 44.0, 100.0), hit(2, 15.0, 5.0, 14.0, 140.0)]), None);
    }

    #[test]
    fn the_ray_through_a_pixel_is_the_inverse_of_project() {
        let rot = look_rotation(DVec3::new(0.3, -0.2, -1.0), DVec3::Y);
        let cam = Camera { pos: DVec3::ZERO, rot, fov: 55f64.to_radians(), shift: DVec2::new(-0.35, 0.2) };
        let (w, h) = (1280.0, 720.0);
        for p in [DVec3::new(1.0, 0.5, -4.0), DVec3::new(-3.0, 2.0, -10.0), DVec3::new(0.2, -0.7, -1.5), DVec3::new(5.0, 5.0, -3.0)] {
            let (x, y, _) = cam.project(p, w, h).unwrap();
            let ray = cam.ray(x, y, w, h);
            assert!((ray.length() - 1.0).abs() < 1e-12);
            assert!((ray - p.normalize()).length() < 1e-9, "{p}: the ray through ({x}, {y}) is {ray}");
        }
        // The middle of the screen looks along the camera's forward, once
        // the lens shift is undone.
        let level = Camera { shift: DVec2::ZERO, ..cam };
        assert!((level.ray(w / 2.0, h / 2.0, w, h) - level.forward()).length() < 1e-9);
    }

    #[test]
    fn a_click_on_the_rings_picks_the_planet() {
        // Saturn as the arrival view has it: 17 units off, its rings seen
        // from above the ring plane, which is tilted toward the camera.
        let cam = Camera { pos: DVec3::ZERO, rot: DQuat::IDENTITY, fov: 55f64.to_radians(), shift: DVec2::ZERO };
        let (w, h) = (1280.0, 800.0);
        let center = DVec3::new(0.0, 0.0, -17.0);
        let normal = DVec3::new(0.0, 0.8, 0.6).normalize();
        let (inner, outer) = (1.166 * 3.1, 2.327 * 3.1);
        let hit_at = |p: DVec3| {
            let (x, y, _) = cam.project(p, w, h).unwrap();
            ring_hit(cam.ray(x, y, w, h), center, normal, inner, outer)
        };
        // A point on the rings projects to a pixel whose ray lands back on it.
        let across = normal.cross(DVec3::X).normalize();
        for r in [inner + 0.01, 0.5 * (inner + outer), outer - 0.01] {
            for dir in [DVec3::X, -DVec3::X, across, -across] {
                let on = center + dir * r;
                let found = hit_at(on).unwrap_or_else(|| panic!("the ring at {on} is missed"));
                assert!((found - on).length() < 1e-6, "{on}: found {found}");
            }
        }
        // Just inside the inner edge, and just outside the outer, miss.
        assert!(hit_at(center + DVec3::X * (inner - 0.01)).is_none());
        assert!(hit_at(center + DVec3::X * (outer + 0.01)).is_none());
        // Above the plane, where the ring is not, the ray crosses the plane
        // elsewhere: a point over the middle of the planet is no ring hit.
        assert!(hit_at(center + normal * 2.0).is_none());
        // A ring plane behind the camera, or seen exactly edge-on, is never hit.
        assert!(ring_hit(DVec3::NEG_Z, DVec3::new(0.0, 0.0, 17.0), normal, inner, outer).is_none());
        assert!(ring_hit(DVec3::NEG_Z, center, DVec3::Y, inner, outer).is_none());

        // In `pick`, a point on the rings outside the disc (offset 200 px,
        // disc 130 px) selects the planet, where before nothing was picked.
        let hit = |index, offset, disc, target, depth, ring| Hit { index, offset, disc, target, depth, ring };
        let saturn = |ring| hit(19, 200.0, 130.0, 130.0, 17.0, ring);
        assert_eq!(pick(&[saturn(false)]), None);
        assert_eq!(pick(&[saturn(true)]), Some(19));
        // A moon whose 14 px target holds the point, in front of or behind
        // the ring plane, is the smaller mark and wins; one whose disc covers
        // the point from in front leaves the planet out altogether.
        assert_eq!(pick(&[saturn(true), hit(20, 9.0, 6.0, 14.0, 16.0, false)]), Some(20));
        assert_eq!(pick(&[saturn(true), hit(20, 9.0, 6.0, 14.0, 18.0, false)]), Some(20));
        assert_eq!(pick(&[saturn(true), hit(20, 3.0, 6.0, 14.0, 16.0, false)]), Some(20));
        // The rings behind a nearer planet's disc are hidden by it.
        assert_eq!(pick(&[saturn(true), hit(4, 10.0, 40.0, 40.0, 9.0, false)]), Some(4));
    }
}
