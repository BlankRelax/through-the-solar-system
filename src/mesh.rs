//! Geometry built once at start-up.

use crate::astro;
use crate::belts::Rng;
use crate::milky_way_stars::MILKY_WAY_STARS;
use glam::DVec3;
use std::f64::consts::{PI, TAU};

/// A unit sphere: interleaved position (3) and texture coordinate (2), with
/// the seam duplicated so textures wrap cleanly. Longitude runs east from
/// the prime meridian (+x) toward −z; u = 0.5 at longitude 0, v = 0 at the
/// north pole (+y).
pub fn sphere(segments: u32, rings: u32) -> (Vec<f32>, Vec<u16>) {
    let mut verts = Vec::with_capacity(((segments + 1) * (rings + 1) * 5) as usize);
    for j in 0..=rings {
        let v = j as f64 / rings as f64;
        let lat = PI / 2.0 - v * PI;
        for i in 0..=segments {
            let u = i as f64 / segments as f64;
            let lon = (u - 0.5) * TAU;
            let p = [lat.cos() * lon.cos(), lat.sin(), -lat.cos() * lon.sin()];
            verts.extend([p[0] as f32, p[1] as f32, p[2] as f32, u as f32, v as f32]);
        }
    }
    let mut idx = Vec::with_capacity((segments * rings * 6) as usize);
    let row = segments + 1;
    for j in 0..rings {
        for i in 0..segments {
            let a = (j * row + i) as u16;
            let b = a + row as u16;
            idx.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    (verts, idx)
}

/// A flat ring as a triangle strip: (cos θ, sin θ, edge) with edge 0 at the
/// inner radius and 1 at the outer; the shader scales it.
pub fn annulus(segments: u32) -> Vec<f32> {
    let mut out = Vec::with_capacity(((segments + 1) * 6) as usize);
    for i in 0..=segments {
        let t = TAU * i as f64 / segments as f64;
        let (s, c) = t.sin_cos();
        out.extend([c as f32, s as f32, 0.0, c as f32, s as f32, 1.0]);
    }
    out
}

/// The background stars: directions (render frame), brightness and colour.
/// Most lie near the plane of the Milky Way. Floats per star: x, y, z,
/// brightness, r, g, b.
pub fn stars(count: usize) -> Vec<f32> {
    let mut rng = Rng::new(42);
    let mut out = Vec::with_capacity(count * 7);
    for k in 0..count {
        let gal = if k % 5 < 2 {
            // Concentrated toward the galactic plane.
            let l = rng.f() * TAU;
            let b = (rng.normal() * 9.0).to_radians().clamp(-PI / 2.0, PI / 2.0);
            DVec3::new(b.cos() * l.cos(), b.cos() * l.sin(), b.sin())
        } else {
            let z: f64 = rng.range(-1.0, 1.0);
            let l = rng.f() * TAU;
            let rr = (1.0 - z * z).sqrt();
            DVec3::new(rr * l.cos(), rr * l.sin(), z)
        };
        let dir = astro::ecl_to_render(astro::equatorial_to_ecliptic(astro::galactic_to_equatorial(gal)));
        // Many faint stars, few bright ones.
        let bright = 0.18 + 0.82 * rng.f().powi(6);
        let t = rng.f();
        let rgb = if t < 0.12 {
            [0.68, 0.78, 1.0]
        } else if t < 0.55 {
            [0.95, 0.96, 1.0]
        } else if t < 0.85 {
            [1.0, 0.93, 0.8]
        } else {
            [1.0, 0.78, 0.6]
        };
        out.extend([dir.x as f32, dir.y as f32, dir.z as f32, bright as f32, rgb[0], rgb[1], rgb[2]]);
    }
    out
}

/// The stars of the Milky Way map (`MILKY_WAY_STARS`), in the layout of
/// `stars`. Painted into the map, a star was a texel, which the backdrop
/// showed as a blurred blob eight pixels across on a 1,280-pixel screen and,
/// toward the galactic poles, where a texel narrows as the map's columns
/// converge, drew out into a streak; drawn as points among the background
/// stars they stay round.
/// Their brightness follows the map's: its brightest (Ankaa, Arcturus and
/// Sirius saturate it) are drawn with twice the weight of the brightest
/// background star, its faintest like the faintest.
pub fn milky_way_stars() -> Vec<f32> {
    let mut out = Vec::with_capacity(MILKY_WAY_STARS.len() * 7);
    for star in &MILKY_WAY_STARS {
        let (l, b) = ((f64::from(star.lon) / 100.0).to_radians(), (f64::from(star.lat) / 100.0).to_radians());
        let gal = DVec3::new(b.cos() * l.cos(), b.cos() * l.sin(), b.sin());
        let dir = astro::ecl_to_render(astro::equatorial_to_ecliptic(astro::galactic_to_equatorial(gal)));
        let peak = f64::from(star.rgb.into_iter().max().unwrap_or(1).max(1));
        let bright = 2.0 * (peak / 255.0).sqrt();
        let [r, g, bl] = star.rgb.map(|c| (f64::from(c) / peak) as f32);
        out.extend([dir.x as f32, dir.y as f32, dir.z as f32, bright as f32, r, g, bl]);
    }
    out
}

/// Where the interstellar wind blows from (ecliptic longitude and latitude,
/// IBEX): the heliosphere's nose points into it, and its tail streams away.
pub const NOSE: (f64, f64) = (255.4, 5.2);

/// One of the heliosphere's boundaries as the game draws it: how far out
/// its nose stands, and how many times further its tail reaches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shell {
    pub nose_au: f64,
    pub tail: f64,
}

/// Where the solar wind slows below the speed of sound: Voyager 1 crossed
/// it at 94 AU in 2004 and Voyager 2 at 84 AU in 2007, the "about 84–94 AU"
/// of the heliosphere's panel; the Sun's changing wind moves it in and out.
pub const TERMINATION_SHOCK: Shell = Shell { nose_au: 90.0, tail: 3.5 };
/// Where the solar wind ends and interstellar space begins: Voyager 1
/// crossed it at 121.6 AU in 2012, 30° from the nose, and Voyager 2 at
/// 119 AU in 2018, 54° from it.
pub const HELIOPAUSE: Shell = Shell { nose_au: 121.0, tail: 5.5 };

impl Shell {
    /// The shell's distance from the Sun, in AU, `cos_theta` being the
    /// cosine of the angle θ from the nose. The two Voyagers crossed the
    /// heliopause at much the same distance though 30° and 54° from the
    /// nose, so the upwind half is round: the tail's stretch grows as
    /// sin⁸(θ/2), under 1% of the nose's distance out to 45° from it and
    /// 2% at 54°, then flares down the tail. Grown as (1 − cos θ)^1.5, a
    /// comet's flare from the nose itself, the heliopause stood 130 AU out
    /// in Voyager 1's direction and 172 AU in Voyager 2's, where the probes
    /// crossed it at 121.6 and 119 AU, and Voyager 2, 145 AU out, was
    /// drawn inside the bubble its panel says it left in 2018.
    pub fn radius(self, cos_theta: f64) -> f64 {
        self.nose_au * (1.0 + (self.tail - 1.0) * (0.5 * (1.0 - cos_theta)).powi(4))
    }
}

/// A boundary of the heliosphere as a sphere mesh stretched into a comet
/// shape (`Shell::radius`), its nose toward the interstellar wind. Positions
/// are already in display space; floats per vertex: position, smoothed
/// normal.
pub fn heliosphere(shell: Shell, segments: u32, rings: u32) -> (Vec<f32>, Vec<u16>) {
    let (unit, idx) = sphere(segments, rings);
    let nose = astro::ecl_to_render(astro::ecliptic_dir(NOSE.0, NOSE.1));
    // Point the mesh's +y at the nose.
    let q = glam::DQuat::from_rotation_arc(DVec3::Y, nose);
    let mut pos = Vec::with_capacity(unit.len() / 5);
    for v in unit.chunks(5) {
        let d = DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64);
        let dir = q * d;
        let r_au = shell.radius(dir.dot(nose));
        pos.push(astro::to_display(astro::render_to_ecl(dir) * r_au));
    }
    // Area-weighted vertex normals; the seam's duplicate vertices are merged
    // by position so no crease shows.
    let mut normals = vec![DVec3::ZERO; pos.len()];
    for t in idx.chunks(3) {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let n = (pos[b] - pos[a]).cross(pos[c] - pos[a]);
        for k in [a, b, c] {
            normals[k] += n;
        }
    }
    let row = segments as usize + 1;
    for j in 0..=rings as usize {
        let (first, last) = (j * row, j * row + segments as usize);
        let sum = normals[first] + normals[last];
        normals[first] = sum;
        normals[last] = sum;
    }
    let mut out = Vec::with_capacity(pos.len() * 6);
    for (p, n) in pos.iter().zip(&normals) {
        let n = n.normalize_or(DVec3::Y);
        out.extend([p.x, p.y, p.z, n.x, n.y, n.z].map(|x| x as f32));
    }
    (out, idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_heliospheres_boundaries_lie_where_the_voyagers_crossed_them() {
        // The heliosphere's panel gives the crossings: Voyager 1 met the
        // termination shock at 94 AU and the heliopause at 121.6 AU, and
        // Voyager 2 at 84 and 119 AU, the one 30° from the nose and the
        // other 54°. The shells are drawn as surfaces of revolution about
        // the nose, so each must pass near both crossings: the heliopause
        // within 3% of each, and the termination shock, which the Sun's
        // changing wind moves in and out by some 10 AU, within the panel's
        // "about 84–94 AU" at both. Drawn as a comet that flared from the
        // nose as (1 − cos θ)^1.5, the heliopause stood 172 AU out in
        // Voyager 2's direction, 53 AU beyond the crossing, and the shock
        // 111 AU, so the probe, 145 AU out, flew inside the bubble its
        // panel says it left in 2018. Both probes fly outside the shells
        // now, as their panels say, and the region's label sits at the
        // heliopause's nose.
        use crate::catalog::{index_of, Motion, BODIES};
        use crate::sim::Sim;
        let nose = astro::ecliptic_dir(NOSE.0, NOSE.1);
        let now = Sim::new(astro::days_from_year(2027.0));
        for (id, shock_au, heliopause_au) in [("voyager-1", 94.0, 121.6), ("voyager-2", 84.0, 119.0)] {
            let i = index_of(id).unwrap();
            let Motion::Probe { lon, lat, .. } = BODIES[i].motion else { panic!("{id} is not a probe") };
            let cos = nose.dot(astro::ecliptic_dir(lon, lat));
            let shock = TERMINATION_SHOCK.radius(cos);
            assert!(
                (84.0..=94.0).contains(&shock),
                "{id}: the termination shock is drawn {shock:.1} AU out where the probe crossed it at {shock_au} AU"
            );
            let heliopause = HELIOPAUSE.radius(cos);
            assert!(
                (heliopause - heliopause_au).abs() < 0.03 * heliopause_au,
                "{id}: the heliopause is drawn {heliopause:.1} AU out where the probe crossed it at {heliopause_au} AU"
            );
            let r = now.states[i].au.length();
            assert!(r > heliopause, "{id} is {r:.1} AU out, inside the heliopause drawn {heliopause:.1} AU out");
        }
        let Motion::Region { at, .. } = BODIES[index_of("heliosphere").unwrap()].motion else { panic!() };
        assert_eq!(at, (NOSE.0, NOSE.1, HELIOPAUSE.nose_au));
        // The mesh follows the shape: each vertex stands at the shell's
        // radius in its own direction, and the tail reaches as far as the
        // shell says.
        for shell in [TERMINATION_SHOCK, HELIOPAUSE] {
            let (verts, idx) = heliosphere(shell, 96, 48);
            assert!(idx.iter().all(|&i| (i as usize) < verts.len() / 6));
            let mut farthest = 0f64;
            for v in verts.chunks(6) {
                let p = astro::from_display(DVec3::new(f64::from(v[0]), f64::from(v[1]), f64::from(v[2])));
                let r = p.length();
                assert!((r - shell.radius(p.dot(nose) / r)).abs() < 1e-3 * r, "{shell:?}: a vertex {r:.2} AU out");
                assert!(r >= shell.nose_au * (1.0 - 1e-6), "{shell:?}: a vertex {r:.2} AU out, inside the nose");
                farthest = farthest.max(r);
            }
            assert!((farthest - shell.nose_au * shell.tail).abs() < 1e-3 * farthest, "{shell:?}: the tail reaches {farthest:.1} AU");
        }
    }

    #[test]
    fn sphere_puts_greenwich_at_u_half() {
        let (v, idx) = sphere(8, 4);
        // The equator row (j = 2), column 4 is u = 0.5: longitude 0, +x.
        let k = (2 * 9 + 4) * 5;
        assert!((v[k] - 1.0).abs() < 1e-6 && v[k + 3] == 0.5);
        // Longitude 90°E (u = 0.75) is at −z.
        let k = (2 * 9 + 6) * 5;
        assert!((v[k + 2] + 1.0).abs() < 1e-6);
        assert!(idx.iter().all(|&i| (i as usize) < v.len() / 5));
    }

    #[test]
    fn the_milky_way_stars_are_the_real_ones() {
        // The map is a photograph of the sky, so its stars are real ones: the
        // brightest of the night sky, at their galactic coordinates (SIMBAD,
        // J2000), each lie within a texel of the map (0.35°) of one of its
        // thirty brightest stars. The table is read out in the frame the
        // background stars use, with a unit direction, the map's brightness
        // and a colour whose strongest channel is full.
        let named = [
            ("Sirius", 227.23, -8.89),
            ("Canopus", 261.21, -25.29),
            ("Arcturus", 15.05, 69.11),
            ("Vega", 67.45, 19.24),
            ("Capella", 162.59, 4.57),
            ("Rigel", 209.24, -25.25),
            ("Procyon", 213.70, 13.02),
            ("Achernar", 290.84, -58.79),
            ("Betelgeuse", 199.79, -8.96),
            ("Altair", 47.74, -8.91),
            ("Alpha Centauri", 315.73, -0.68),
            ("Fomalhaut", 20.49, -64.91),
        ];
        let gal = |l: f64, b: f64| {
            let (l, b) = (l.to_radians(), b.to_radians());
            DVec3::new(b.cos() * l.cos(), b.cos() * l.sin(), b.sin())
        };
        let stars = milky_way_stars();
        assert_eq!(stars.len(), MILKY_WAY_STARS.len() * 7);
        let mut last_weight = f32::MAX;
        for (star, row) in MILKY_WAY_STARS.iter().zip(stars.chunks(7)) {
            let dir = DVec3::new(f64::from(row[0]), f64::from(row[1]), f64::from(row[2]));
            assert!((dir.length() - 1.0).abs() < 1e-6);
            assert!(row[3] > 0.0 && row[3] <= 2.0, "{star:?}: weight {}", row[3]);
            assert!((row[4..7].iter().fold(0f32, |m, &c| m.max(c)) - 1.0).abs() < 1e-6, "{star:?}");
            // And it is where the table says, in the frame the sky is drawn in.
            let expected = astro::ecl_to_render(astro::equatorial_to_ecliptic(astro::galactic_to_equatorial(gal(
                f64::from(star.lon) / 100.0,
                f64::from(star.lat) / 100.0,
            ))));
            assert!((dir - expected).length() < 1e-6, "{star:?}");
            assert!(row[3] <= last_weight, "{star:?} is listed after a fainter star");
            last_weight = row[3];
        }
        for (name, l, b) in named {
            let here = gal(l, b);
            let (rank, off) = MILKY_WAY_STARS
                .iter()
                .take(30)
                .enumerate()
                .map(|(k, s)| (k, here.angle_between(gal(f64::from(s.lon) / 100.0, f64::from(s.lat) / 100.0)).to_degrees()))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            assert!(off < 0.35, "{name} is {off:.2}° from the nearest of the thirty brightest (number {rank})");
        }
        // Most of them lie along the band of the Milky Way.
        let near_plane = MILKY_WAY_STARS.iter().filter(|s| s.lat.abs() < 2_000).count();
        assert!(near_plane * 2 > MILKY_WAY_STARS.len(), "{near_plane} of {} within 20° of the plane", MILKY_WAY_STARS.len());
    }
}
