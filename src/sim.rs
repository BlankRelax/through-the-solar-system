//! Where every body is, and which way it faces, at a given moment.

use crate::astro::{self, Frame, Kepler};
use crate::catalog::{Body, Kind, Motion, OrbitSpec, Return, Spin, Swing, BODIES};
use glam::DVec3;
use std::f64::consts::TAU;

/// Dates outside this range are clamped: the planetary elements are fitted
/// to 1800–2050, and the spacecraft paths are rough even inside it.
pub const FIRST_DAY: f64 = -73_048.5; // 1800 Jan 1
pub const LAST_DAY: f64 = 18_627.5 - 1.0 / 1_440.0; // 2050 Dec 31, 23:59 UTC

#[derive(Clone, Copy, Debug)]
pub struct State {
    /// Where it is drawn (display units, render frame).
    pub pos: DVec3,
    /// Where it really is: heliocentric ecliptic position in AU.
    pub au: DVec3,
    pub frame: Frame,
    /// Drawn radius (display units); 0 for regions.
    pub radius: f64,
    /// Normal of the orbit plane, for moons (render frame).
    pub orbit_normal: DVec3,
    /// How much of the Sun a moon sees past its planet, from the true
    /// geometry: 1 in full sunlight, 0 in the umbra. 1 for everything else.
    pub sunlight: f64,
    /// False before a spacecraft's launch.
    pub exists: bool,
}

pub struct Sim {
    pub parent: Vec<Option<usize>>,
    pub kepler: Vec<Option<Kepler>>,
    pub states: Vec<State>,
    pub days: f64,
}

/// The elements to use at `days`; only a comet's change with the date.
pub fn kepler_for(spec: &OrbitSpec, days: f64) -> Kepler {
    match *spec {
        OrbitSpec::Jpl(at_j2000, per_century) => Kepler { at_j2000, per_century },
        OrbitSpec::Classical { a, e, i, node, peri, m, epoch } => Kepler::classical(a, e, i, node, peri, m, epoch),
        OrbitSpec::Returns(returns) => comet_kepler(returns, days),
    }
}

/// Years over which one return's elements give way to the next, centred on
/// the aphelion between them.
const RETURN_BLEND_YEARS: f64 = 8.0;

/// A comet between two returns: on each return's own ellipse from its
/// perihelion out, and blended from one to the next around aphelion, so
/// every perihelion falls on its recorded date and the comet never jumps.
fn comet_kepler(returns: &[Return], days: f64) -> Kepler {
    let next = returns.iter().position(|r| r.tp > days).unwrap_or(returns.len());
    let (from, to) = (returns[next.saturating_sub(1)], returns[next.min(returns.len() - 1)]);
    let mid = 0.5 * (from.tp + to.tp);
    let w = crate::camera::smoothstep((days - mid) / (RETURN_BLEND_YEARS * astro::DAYS_PER_YEAR) + 0.5);
    let lerp = |a: f64, b: f64| a + (b - a) * w;
    // Mean anomaly on each ellipse, counted on from the earlier perihelion
    // so the two agree to within a few degrees near aphelion.
    let anomaly = |r: Return| 360.0 / r.a.powf(1.5) * (days - r.tp) / astro::DAYS_PER_YEAR;
    let m = lerp(anomaly(from), if to.tp > from.tp { anomaly(to) + 360.0 } else { anomaly(to) });
    Kepler::classical(
        lerp(from.a, to.a),
        lerp(from.e, to.e),
        lerp(from.i, to.i),
        lerp(from.node, to.node),
        lerp(from.peri, to.peri),
        m,
        astro::year_from_days(days),
    )
}

pub fn display_radius(b: &Body) -> f64 {
    match b.motion {
        Motion::Sun => astro::SUN_DISPLAY_RADIUS,
        Motion::Region { .. } => 0.0,
        // Spacecraft are a few metres across; drawn as tiny models.
        _ if b.kind == Kind::Spacecraft => 0.035,
        _ => astro::display_radius(b.radius_km),
    }
}

/// The node of a planet's equator on the ecliptic: a fixed reference
/// direction in its equatorial plane for laying out moon orbits.
fn equator_axes(pole: DVec3) -> (DVec3, DVec3) {
    let mut e1 = DVec3::Y.cross(pole);
    if e1.length_squared() < 1e-10 {
        e1 = DVec3::X;
    }
    let e1 = e1.normalize();
    (e1, pole.cross(e1))
}

impl Sim {
    /// Everything as it is `days` after J2000 in Terrestrial Time, the
    /// uniform time the ephemerides keep (`astro::tt_from_utc` for a moment
    /// on the civil clock).
    pub fn new(days: f64) -> Sim {
        let parent = BODIES.iter().map(|b| b.parent.and_then(crate::catalog::index_of)).collect();
        let kepler = BODIES
            .iter()
            .map(|b| match &b.motion {
                Motion::Orbit(spec) | Motion::Craft { orbit: spec, .. } => Some(kepler_for(spec, days)),
                _ => None,
            })
            .collect();
        let blank = State {
            pos: DVec3::ZERO,
            au: DVec3::ZERO,
            frame: Frame::IDENTITY,
            radius: 0.0,
            orbit_normal: DVec3::Y,
            sunlight: 1.0,
            exists: true,
        };
        let mut sim = Sim { parent, kepler, states: vec![blank; BODIES.len()], days };
        sim.update(days);
        sim
    }

    pub fn update(&mut self, days: f64) {
        let days = days.clamp(FIRST_DAY, LAST_DAY);
        self.days = days;
        for (i, b) in BODIES.iter().enumerate() {
            if let Motion::Orbit(spec @ OrbitSpec::Returns(_)) = &b.motion {
                self.kepler[i] = Some(kepler_for(spec, days));
            }
        }
        for i in 0..BODIES.len() {
            self.states[i] = self.compute(i, days);
        }
    }

    fn compute(&self, i: usize, days: f64) -> State {
        let b = &BODIES[i];
        let radius = display_radius(b);
        let mut orbit_normal = DVec3::Y;
        let mut exists = true;
        let parent = self.parent[i].map(|p| (p, self.states[p], &BODIES[p]));

        let (pos, au) = match b.motion {
            Motion::Sun => (DVec3::ZERO, DVec3::ZERO),
            Motion::Orbit(_) => {
                let au = self.kepler[i].unwrap().position(days);
                (astro::to_display(au), au)
            }
            Motion::Craft { launched, .. } => {
                exists = astro::year_from_days(days) >= launched;
                let au = self.kepler[i].unwrap().position(days);
                (astro::to_display(au), au)
            }
            Motion::Lagrange { au: beyond, launched } => {
                let (_, ps, pb) = parent.unwrap();
                exists = astro::year_from_days(days) >= launched;
                // Straight on from the Sun through the parent.
                let out_ecl = ps.au.normalize_or(DVec3::X);
                let out = astro::ecl_to_render(out_ecl);
                let d = astro::moon_display_distance(ps.radius, beyond * astro::AU_KM, pb.radius_km);
                (ps.pos + out * d, ps.au + out_ecl * beyond)
            }
            Motion::Fixed { lon, lat, au } => {
                let au = astro::ecliptic_dir(lon, lat) * au;
                (astro::to_display(au), au)
            }
            Motion::Region { at: (lon, lat, au), .. } => {
                let au = astro::ecliptic_dir(lon, lat) * au;
                (astro::to_display(au), au)
            }
            Motion::Probe { lon, lat, au_2025, au_per_year, launched } => {
                let year = astro::year_from_days(days);
                exists = year >= launched;
                let r = (au_2025 + (year - 2025.0) * au_per_year).max(1.0);
                let au = astro::ecliptic_dir(lon, lat) * r;
                (astro::to_display(au), au)
            }
            Motion::Lunar => {
                let (_, ps, pb) = parent.unwrap();
                let (dir_ecl, km) = astro::moon_from_earth(days);
                // The mean plane of the orbit, 5.145° to the ecliptic, its
                // node regressing once in 18.6 years.
                let node = (125.044_5 - 0.052_953_8 * days).to_radians();
                let incl = 5.145_f64.to_radians();
                let n_ecl = DVec3::new(incl.sin() * node.sin(), -incl.sin() * node.cos(), incl.cos());
                orbit_normal = astro::ecl_to_render(n_ecl);
                let dir = astro::ecl_to_render(dir_ecl);
                // Drawn at the mean distance, so it stays on its orbit line.
                let d = astro::moon_display_distance(ps.radius, 384_400.0, pb.radius_km);
                (ps.pos + dir * d, ps.au + dir_ecl * (km / astro::AU_KM))
            }
            Motion::Moon { a_km, period_days, phase, incl, node, node_rate, swing } => {
                let (_, ps, pb) = parent.unwrap();
                let pole = ps.frame.y;
                let (e1, e2) = equator_axes(pole);
                // Where the orbit rises through the equator, as it turns.
                let node = (node + node_rate * days / astro::DAYS_PER_YEAR).to_radians();
                let rise = e1 * node.cos() + e2 * node.sin();
                let (si, ci) = incl.to_radians().sin_cos();
                let v2 = pole.cross(rise) * ci + pole * si;
                orbit_normal = rise.cross(v2);
                // The mean longitude, with any departure from a steady
                // motion, less the stretch of it along the equator, is the
                // angle along the orbit from its node. A backward orbit runs
                // along the equator the other way.
                let years = days / astro::DAYS_PER_YEAR;
                let swing = match swing {
                    Swing::None => 0.0,
                    Swing::Accelerating(a) => a * years * years,
                    Swing::Libration { amplitude, period_years, phase } => {
                        amplitude * (TAU * years / period_years + phase.to_radians()).sin()
                    }
                };
                let longitude = (phase + swing).to_radians() + TAU * days / period_days;
                let theta = if incl > 90.0 { longitude + node } else { longitude - node };
                let dir = rise * theta.cos() + v2 * theta.sin();
                let d = astro::moon_display_distance(ps.radius, a_km, pb.radius_km);
                (ps.pos + dir * d, ps.au + astro::render_to_ecl(dir) * (a_km / astro::AU_KM))
            }
        };

        // A moon's planet is drawn far too close and too large to shadow it
        // properly, so its eclipses come from the real positions and sizes.
        let sunlight = match (b.motion, parent) {
            (Motion::Moon { .. } | Motion::Lunar, Some((_, ps, pb))) => astro::sunlight(au, ps.au, pb.radius_km / astro::AU_KM),
            _ => 1.0,
        };

        let frame = match b.spin {
            Spin::Iau { ra, dec, ra_rate, dec_rate, w0, rate } => {
                // The pole as the model moves it from J2000: for Earth, the
                // precession of the equinoxes.
                let t = days / astro::DAYS_PER_CENTURY;
                astro::iau_frame(ra + ra_rate * t, dec + dec_rate * t, w0, rate, days)
            }
            Spin::Simple { hours } => astro::simple_frame(hours, days),
            Spin::Locked => {
                let (toward_parent, parent_pole) = parent.map_or((DVec3::X, DVec3::Y), |(_, ps, _)| (ps.pos - pos, ps.frame.y));
                // North is on the planet's north side (the IAU convention), so
                // a moon on a backward orbit, like Triton, spins backward
                // about it rather than having its poles swapped.
                let mut pole = if orbit_normal.dot(parent_pole) < 0.0 { -orbit_normal } else { orbit_normal };
                if matches!(b.motion, Motion::Lunar) {
                    // Cassini's laws: the Moon's axis is tilted 6.68° to its
                    // orbit, on the far side of ecliptic north from the
                    // orbit's pole, so it stands 1.54° from ecliptic north.
                    let k = DVec3::Y;
                    let tilt = (orbit_normal - k * orbit_normal.dot(k)).normalize();
                    let (s, c) = 1.54_f64.to_radians().sin_cos();
                    pole = k * c - tilt * s;
                }
                Frame::from_pole_and_prime(pole, toward_parent)
            }
            Spin::FaceSun => {
                // The dish or shield (+y) faces the Sun. The roll about that
                // line is not modelled, so it is pinned with ecliptic north
                // up: left to any_orthonormal_vector, which branches on the
                // sign of z, the craft flipped half a turn whenever its
                // direction from the Sun crossed the line of the equinoxes.
                let to_sun = (-pos).normalize_or(DVec3::Y);
                let up = if to_sun.y.abs() < 0.99 { DVec3::Y } else { to_sun.any_orthonormal_vector() };
                Frame::from_pole_and_prime(to_sun, up)
            }
            Spin::None => Frame::IDENTITY,
        };

        State { pos, au, frame, radius, orbit_normal, sunlight, exists }
    }

    /// Where the Sun is, in display units, as body `i` is lit. A moon is
    /// drawn far closer to its planet than it really is, so from where it
    /// is drawn the Sun would lie up to about 10° from its true direction,
    /// and the moon's phase with it; it is lit as its planet is, from the
    /// Sun moved by the moon's offset from the planet.
    pub fn light_source(&self, i: usize) -> DVec3 {
        match self.parent[i] {
            Some(p) if matches!(BODIES[i].motion, Motion::Moon { .. } | Motion::Lunar) => self.states[i].pos - self.states[p].pos,
            _ => DVec3::ZERO,
        }
    }

    /// The direction sunlight travels at body `i`, from `light_source`
    /// (display frame): for a moon, its planet's direction from the Sun.
    /// None for the Sun itself.
    pub fn light_dir(&self, i: usize) -> Option<DVec3> {
        (self.states[i].pos - self.light_source(i)).try_normalize()
    }

    /// Moon `i` as it casts its shadow on its planet: its centre relative to
    /// the planet's and its radius, in display units, from its true distance
    /// and size, with the whole system scaled so that the planet has its
    /// drawn radius. Where the moon is drawn, far nearer its planet than it
    /// is and several times too big for it, its shadow would be several
    /// times too wide (five, for Io on Jupiter) and would cross the planet
    /// far too often: the Moon's would fall on Earth at every new moon, not
    /// only at solar eclipses. None for a body with no parent.
    pub fn shadow_caster(&self, i: usize) -> Option<(DVec3, f64)> {
        let p = self.parent[i]?;
        let per_km = self.states[p].radius / BODIES[p].radius_km;
        let offset = astro::ecl_to_render(self.states[i].au - self.states[p].au) * (astro::AU_KM * per_km);
        Some((offset, BODIES[i].radius_km * per_km))
    }

    /// Where the camera should end up to look at body `i`: an offset from
    /// the body (or, for regions, from the Sun).
    pub fn vantage(&self, i: usize) -> (usize, DVec3) {
        let b = &BODIES[i];
        let s = &self.states[i];
        if let Motion::Region { view: (lon, lat, au), .. } = b.motion {
            return (0, astro::to_display(astro::ecliptic_dir(lon, lat) * au));
        }
        // Look at the lit side, from a little above and to one side.
        let to_sun = self.light_dir(i).map_or(DVec3::X, |d| -d);
        let side = to_sun.cross(DVec3::Y).normalize_or(DVec3::Z);
        let mut dir = (to_sun * 0.75 + side * 0.55 + DVec3::Y * 0.3).normalize();
        // Rings: look from the face the Sun lights, which near a ring-plane
        // crossing can be the southern one.
        if b.look.rings.is_some() {
            let n = s.frame.y;
            let sun_side = if to_sun.dot(n) < 0.0 { -1.0 } else { 1.0 };
            let along = dir.dot(n);
            dir = (dir - n * along + n * sun_side * along.abs().max(0.35)).normalize();
        }
        (i, dir * self.view_distance(i))
    }

    pub fn view_distance(&self, i: usize) -> f64 {
        let b = &BODIES[i];
        let r = self.states[i].radius;
        match (b.motion, b.look.rings) {
            (Motion::Sun, _) => r * 5.0,
            _ if b.kind == Kind::Spacecraft => r * 9.0,
            // Far enough back to take in the rings, however wide they reach
            // (Quaoar's lie at 7.5 radii; the planets' views are unchanged).
            (_, Some(rings)) => r * 5.5_f64.max(2.15 * f64::from(rings.outer)),
            _ => (r * 4.0).max(0.12),
        }
    }

    /// Heliocentric distance (AU) of a point in display space.
    pub fn au_from_sun(p: DVec3) -> f64 {
        astro::display_to_au(p.length())
    }

    /// Where a visitor at `p` (display units) beside body `i` really is:
    /// heliocentric ecliptic position in AU. Sizes are enlarged far more
    /// than distances are squeezed, so the visitor's offset from the body
    /// counts in the body's own radii: four drawn radii out is four true
    /// radii out. Read on the squeezed scale instead, as `au_from_sun`
    /// reads it, a visitor to Jupiter stood a whole AU sunward of it, and
    /// one to Webb, drawn 17 units beyond Earth, 0.6 AU beyond it. A region
    /// has no size to count in, so for one the offset counts for nothing.
    pub fn visitor_au(&self, i: usize, p: DVec3) -> DVec3 {
        let s = &self.states[i];
        let km_per_unit = if s.radius > 0.0 { BODIES[i].radius_km / s.radius } else { 0.0 };
        s.au + astro::render_to_ecl(p - s.pos) * (km_per_unit / astro::AU_KM)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::index_of;

    #[test]
    fn distances_are_plausible_in_2025() {
        let sim = Sim::new(astro::days_from_year(2025.0));
        let r = |id| sim.states[index_of(id).unwrap()].au.length();
        assert!((r("earth") - 0.983).abs() < 0.01, "earth {}", r("earth"));
        assert!((r("eris") - 95.6).abs() < 1.5, "eris {}", r("eris"));
        assert!((r("sedna") - 83.5).abs() < 2.0, "sedna {}", r("sedna"));
        assert!((r("halley") - 35.0).abs() < 1.5, "halley {}", r("halley"));
        assert!((r("makemake") - 52.6).abs() < 1.0, "makemake {}", r("makemake"));
        assert!((r("haumea") - 50.0).abs() < 1.5, "haumea {}", r("haumea"));
        // JPL Horizons, 2025 Jan 1: (6.854, -41.686, 5.931) AU.
        let quaoar = sim.states[index_of("quaoar").unwrap()].au;
        assert!((quaoar - DVec3::new(6.854, -41.686, 5.931)).length() < 0.05, "quaoar {quaoar}");
        // JPL Horizons, 2025 Jan 1: Gonggong (81.196, -37.594, -1.572) AU, Orcus (-43.711, 11.072, -16.502) AU.
        let gonggong = sim.states[index_of("gonggong").unwrap()].au;
        assert!((gonggong - DVec3::new(81.196, -37.594, -1.572)).length() < 0.05, "gonggong {gonggong}");
        let orcus = sim.states[index_of("orcus").unwrap()].au;
        assert!((orcus - DVec3::new(-43.711, 11.072, -16.502)).length() < 0.05, "orcus {orcus}");
        let jupiter = r("jupiter");
        assert!((4.9..5.5).contains(&jupiter));
    }

    #[test]
    fn halley_reaches_perihelion_on_the_recorded_dates() {
        // 16 November 1835, 20 April 1910 and 9 February 1986 (JPL), as days
        // since J2000; the game's closest approach should fall within days
        // of each, and the comet should move smoothly through aphelion.
        let halley = index_of("halley").unwrap();
        let r = |days| Sim::new(days).states[halley].au.length();
        for (name, recorded) in [("1835", -59_946.0), ("1910", -32_763.0), ("1986", -5_074.0)] {
            let (mut best, mut at) = (f64::MAX, 0.0);
            for k in -400..=400 {
                let days = recorded + k as f64 * 0.5;
                if r(days) < best {
                    (best, at) = (r(days), days);
                }
            }
            assert!((at - recorded).abs() < 10.0, "{name}: perihelion {} days off", at - recorded);
            assert!(best < 0.6, "{name}: {best} AU");
        }
        let positions: Vec<DVec3> = (0..200).map(|k| Sim::new(astro::days_from_year(2018.0 + k as f64 * 0.05)).states[halley].au).collect();
        for pair in positions.windows(2) {
            assert!((pair[1] - pair[0]).length() < 0.02, "Halley jumps near aphelion: {pair:?}");
        }
    }

    #[test]
    fn the_interstellar_comet_follows_its_hyperbola() {
        // JPL Horizons for 3I/ATLAS: discovered 1 July 2025 at 4.51 AU from
        // the Sun; perihelion 29 October 2025 at 1.36 AU; about 1.8 AU from
        // Earth on 19 December 2025; 0.36 AU from Jupiter on 16 March 2026;
        // 14.4 AU out on 15 December 2026.
        let (comet, earth, jupiter) = (index_of("3i-atlas").unwrap(), index_of("earth").unwrap(), index_of("jupiter").unwrap());
        let at = |jd: f64| Sim::new(jd - 2_451_545.0);
        let r = |jd| at(jd).states[comet].au.length();
        assert!((r(2_460_857.5) - 4.514).abs() < 0.02, "discovery: {}", r(2_460_857.5));
        assert!((r(2_461_389.5) - 14.37).abs() < 0.05, "now: {}", r(2_461_389.5));
        let (mut best, mut at_jd) = (f64::MAX, 0.0);
        for k in -200..=200 {
            let jd = 2_460_977.94 + k as f64 * 0.1;
            if r(jd) < best {
                (best, at_jd) = (r(jd), jd);
            }
        }
        assert!((at_jd - 2_460_977.94).abs() < 0.3 && (best - 1.356).abs() < 0.01, "perihelion {at_jd} {best}");
        let from = |i: usize, jd: f64| {
            let sim = at(jd);
            (sim.states[comet].au - sim.states[i].au).length()
        };
        assert!((from(earth, 2_461_028.5) - 1.80).abs() < 0.03, "earth: {}", from(earth, 2_461_028.5));
        assert!((from(jupiter, 2_461_115.5) - 0.358).abs() < 0.03, "jupiter: {}", from(jupiter, 2_461_115.5));
        // It is drawn on its line: the arc's ends are where it is at the
        // ends of the game's dates, and its direction of travel is outward now.
        let arc = sim_kepler(comet).arc(FIRST_DAY, LAST_DAY, 9);
        assert!((arc[0] - at(FIRST_DAY + 2_451_545.0).states[comet].au).length() < 1e-6);
        assert!((arc[8] - at(LAST_DAY + 2_451_545.0).states[comet].au).length() < 1e-6);
        assert!(arc[0].length() > 2_000.0 && arc[8].length() > 250.0, "{} {}", arc[0].length(), arc[8].length());
    }

    fn sim_kepler(i: usize) -> Kepler {
        Sim::new(0.0).kepler[i].unwrap()
    }

    #[test]
    fn parker_skims_the_sun_on_its_recorded_dates() {
        // JPL Horizons: (0.1243, -0.3070, -0.0114) AU on 1 January 2025;
        // perihelion at 0.0459 AU on JD 2460668.99 (24 December 2024, the
        // record pass) and, eight orbits on, about JD 2461376.5 (1-2 December
        // 2026, the 30th). Launched in August 2018.
        let parker = index_of("parker").unwrap();
        let at = |jd: f64| Sim::new(jd - 2_451_545.0).states[parker];
        let jan = at(2_460_676.5).au;
        assert!((jan - DVec3::new(0.124_25, -0.306_97, -0.011_38)).length() < 0.002, "{jan}");
        for (name, recorded) in [("2024", 2_460_668.99), ("2026", 2_461_376.5)] {
            let (mut best, mut at_jd) = (f64::MAX, 0.0);
            for k in -100..=100 {
                let jd = recorded + k as f64 * 0.02;
                if at(jd).au.length() < best {
                    (best, at_jd) = (at(jd).au.length(), jd);
                }
            }
            assert!((at_jd - recorded).abs() < 0.3 && (best - 0.045_9).abs() < 0.000_5, "{name}: perihelion {at_jd} at {best} AU");
        }
        // 1 July and 9 October 2018.
        assert!(!at(2_458_300.5).exists && at(2_458_400.5).exists);
    }

    #[test]
    fn the_roadster_is_where_jpl_puts_it() {
        // JPL Horizons: (1.2888, -1.0479, 0.0022) AU on 1 January 2025, and
        // 0.0495 AU from Mars on 7 October 2020. Launched in February 2018.
        let (car, mars) = (index_of("tesla-roadster").unwrap(), index_of("mars").unwrap());
        let at = |jd: f64| Sim::new(jd - 2_451_545.0);
        let jan = at(2_460_676.5).states[car].au;
        assert!((jan - DVec3::new(1.288_76, -1.047_95, 0.002_18)).length() < 0.002, "{jan}");
        let (mut best, mut at_jd) = (f64::MAX, 0.0);
        for k in -100..=100 {
            let jd = 2_459_130.0 + k as f64 * 0.1;
            let sim = at(jd);
            let d = (sim.states[car].au - sim.states[mars].au).length();
            if d < best {
                (best, at_jd) = (d, jd);
            }
        }
        assert!((at_jd - 2_459_130.0).abs() < 1.5 && (best - 0.049_5).abs() < 0.01, "Mars: {at_jd} at {best} AU");
        // 1 January and 3 March 2018.
        assert!(!at(2_458_119.5).states[car].exists && at(2_458_180.5).states[car].exists);
    }

    #[test]
    fn webb_sits_beyond_earth_from_the_sun() {
        // 1.5 million km (0.01 AU) straight on from the Sun through Earth,
        // from its launch at the end of 2021, never in Earth's shadow.
        let (webb, earth) = (index_of("jwst").unwrap(), index_of("earth").unwrap());
        let at = |jd: f64| Sim::new(jd - 2_451_545.0);
        for jd in [2_460_676.5, 2_460_857.5, 2_461_389.5] {
            let sim = at(jd);
            let (e, w) = (sim.states[earth].au, sim.states[webb].au);
            assert!(((w - e).length() - 0.010_04).abs() < 1e-9 && (w - e).angle_between(e) < 1e-6, "{jd}: {w} {e}");
            assert!(w.length() > e.length() && sim.states[webb].sunlight == 1.0);
        }
        // 13 October 2021 and 21 January 2022.
        assert!(!at(2_459_500.5).states[webb].exists && at(2_459_600.5).states[webb].exists);
    }

    #[test]
    fn voyagers_cross_the_heliopause_where_they_did() {
        // The heliosphere's facts: Voyager 1 crossed at 121.6 AU on 25 August
        // 2012, Voyager 2 at about 119 AU on 5 November 2018.
        let at = |ms| Sim::new(astro::tt_from_utc(astro::days_from_unix_ms(ms)));
        let (v1, v2, earth) = (index_of("voyager-1").unwrap(), index_of("voyager-2").unwrap(), index_of("earth").unwrap());
        let r1 = at(1_345_852_800_000.0).states[v1].au.length();
        let r2 = at(1_541_376_000_000.0).states[v2].au.length();
        assert!((r1 - 121.6).abs() < 0.2 && (r2 - 119.0).abs() < 0.2, "{r1} {r2}");
        // Voyager 1 passed one light-day from Earth in November 2026.
        let light_days = |ms| {
            let sim = at(ms);
            (sim.states[v1].au - sim.states[earth].au).length() * astro::LIGHT_SECONDS_PER_AU / 86_400.0
        };
        let (nov, dec) = (light_days(1_793_491_200_000.0), light_days(1_796_083_200_000.0));
        assert!(nov < 1.0 && dec > 1.0, "{nov} {dec}");
    }

    #[test]
    fn the_probes_head_where_jpl_horizons_sends_them() {
        // Each probe's heliocentric position from JPL Horizons on 1 January
        // 2025 and 20 December 2026, in AU. The game sends them out along
        // fixed lines at steady speeds, which should hold their directions
        // to within a degree and their distances to within one percent.
        let horizons = [
            ("voyager-1", [(-31.399, -131.809, 95.371), (-32.259, -137.453, 99.449)]),
            ("voyager-2", [(38.341, -102.022, -85.532), (40.084, -105.896, -90.226)]),
            ("new-horizons", [(18.887, -57.662, 2.109), (21.092, -62.853, 2.313)]),
        ];
        for (id, places) in horizons {
            let i = index_of(id).unwrap();
            for (jd, (x, y, z)) in [2_460_676.5, 2_461_394.5].into_iter().zip(places) {
                let p = Sim::new(jd - 2_451_545.0).states[i].au;
                let h = DVec3::new(x, y, z);
                let off = p.angle_between(h).to_degrees();
                assert!(off < 1.0, "{id} on JD {jd}: {off:.2}° from where Horizons has it");
                assert!(
                    (p.length() / h.length() - 1.0).abs() < 0.01,
                    "{id} on JD {jd}: {} AU against Horizons' {}",
                    p.length(),
                    h.length()
                );
            }
        }
    }

    #[test]
    fn small_bodies_are_where_jpl_horizons_puts_them() {
        // Each asteroid's and trans-Neptunian object's heliocentric position
        // from JPL Horizons on 1 January 1800, 1.5 January 2000, 21 December
        // 2026 and 31 December 2050, in AU, and how far from that direction
        // the game may put it. Each runs on one fixed ellipse, with mean
        // elements fitted to Horizons positions a year apart over 1800–2050:
        // Jupiter swings Ceres's and Vesta's elements about, so they get a
        // degree; the others hold to a tenth. Before the fit Vesta was on
        // the wrong side of its orbit (86°–114° out), Arrokoth 7°–11° out
        // and Makemake 3°–7°.
        const DATES: [f64; 4] = [2_378_496.5, 2_451_545.0, 2_461_395.5, 2_470_171.5];
        let horizons: [(&str, [[f64; 3]; 4]); 10] = [
            ("ceres", [[2.9042, -0.1243, -0.5444], [-2.3793, 0.7955, 0.4630], [-0.5698, 2.5461, 0.1856], [-2.4814, -0.6407, 0.4356]]),
            ("vesta", [[-2.2185, -0.3096, 0.2776], [-1.3536, -1.6731, 0.2149], [2.0154, 1.4827, -0.2894], [-0.6438, -2.0494, 0.1384]]),
            ("arrokoth", [[39.156, 17.590, -1.301], [-5.943, -43.453, 1.827], [19.144, -38.532, 1.247], [36.058, -22.701, 0.355]]),
            ("quaoar", [[41.757, 0.003, 0.910], [-16.767, -39.832, 5.159], [8.714, -41.273, 5.914], [28.983, -29.973, 4.787]]),
            ("haumea", [[5.906, -39.580, 8.554], [-45.990, -5.120, 22.386], [-36.528, -24.225, 23.499], [-20.957, -36.581, 19.917]]),
            ("makemake", [[-6.026, -46.782, -1.460], [-43.578, 11.478, 24.918], [-45.913, -9.808, 24.025], [-40.447, -27.308, 19.267]]),
            ("eris", [[25.987, -41.368, -47.065], [88.393, 30.765, -26.094], [85.043, 39.766, -17.167], [79.692, 46.679, -8.730]]),
            ("gonggong", [[-2.493, 45.698, 24.463], [70.267, -44.226, -7.769], [81.931, -37.010, -1.078], [89.586, -29.320, 4.934]]),
            ("orcus", [[-43.475, -5.856, -16.251], [-35.139, 28.702, -13.450], [-43.994, 9.524, -16.592], [-42.333, -9.779, -15.788]]),
            ("sedna", [[174.222, -26.732, -16.831], [61.951, 63.876, -18.589], [38.517, 71.280, -16.980], [16.021, 74.871, -14.831]]),
        ];
        for (id, places) in horizons {
            let i = index_of(id).unwrap();
            let tolerance = if matches!(id, "ceres" | "vesta") { 1.0 } else { 0.1 };
            for (jd, place) in DATES.into_iter().zip(places) {
                let p = Sim::new(jd - 2_451_545.0).states[i].au;
                let h = DVec3::from(place);
                let off = p.angle_between(h).to_degrees();
                assert!(off < tolerance, "{id} on JD {jd}: {off:.2}° from where Horizons has it");
                assert!((p - h).length() < 0.06, "{id} on JD {jd}: {} AU from where Horizons has it", (p - h).length());
            }
        }
    }

    #[test]
    fn planets_are_where_jpl_horizons_puts_them() {
        // Each planet's heliocentric position from JPL Horizons (DE441; J2000
        // ecliptic, AU) on 1 January 1800, 1 January 1900, 1.5 January 2000,
        // 22 December 2026 and 31 December 2050: the Earth–Moon barycentre
        // for Earth, which is what its elements describe, and the Pluto
        // system's for Pluto. The approximate elements hold the planets to a
        // few hundredths of a degree over the whole range, and Jupiter and
        // Saturn, whose pull on each other the elements only average, to
        // 0.09° and 0.16°.
        const DATES: [f64; 5] = [2_378_496.5, 2_415_020.5, 2_451_545.0, 2_461_396.5, 2_470_171.5];
        let horizons: [(&str, f64, [[f64; 3]; 5]); 9] = [
            (
                "mercury",
                0.05,
                [
                    [-0.21102, 0.25049, 0.03987],
                    [-0.38738, -0.16265, 0.02239],
                    [-0.13009, -0.44729, -0.02460],
                    [-0.15232, -0.43979, -0.02197],
                    [-0.38871, -0.01350, 0.03452],
                ],
            ),
            (
                "venus",
                0.05,
                [
                    [-0.61467, 0.37005, 0.04043],
                    [0.69985, -0.19368, -0.04305],
                    [-0.71830, -0.03265, 0.04101],
                    [-0.41406, 0.58631, 0.03195],
                    [-0.58189, 0.41978, 0.03936],
                ],
            ),
            (
                "earth",
                0.05,
                [
                    [-0.22499, 0.95712, 0.00042],
                    [-0.19689, 0.96332, 0.00021],
                    [-0.17716, 0.96722, 0.0],
                    [0.00414, 0.98374, -0.00006],
                    [-0.14991, 0.97187, -0.00011],
                ],
            ),
            (
                "mars",
                0.05,
                [
                    [-1.09627, -1.10940, 0.00426],
                    [0.43537, -1.35251, -0.03908],
                    [1.39072, -0.01342, -0.03447],
                    [-0.91684, 1.35903, 0.05096],
                    [1.01342, 1.05563, -0.00266],
                ],
            ),
            (
                "jupiter",
                0.12,
                [
                    [-0.02950, 5.13225, -0.01979],
                    [-3.01604, -4.46019, 0.08580],
                    [4.00118, 2.93858, -0.10179],
                    [-3.93997, 3.59298, 0.07323],
                    [-4.45391, 2.97836, 0.08715],
                ],
            ),
            (
                "saturn",
                0.2,
                [
                    [-5.68611, 7.11000, 0.09822],
                    [-0.36697, -10.05835, 0.19158],
                    [6.40641, 6.56999, -0.36908],
                    [9.13710, 2.21260, -0.40225],
                    [6.33385, -7.64296, -0.11998],
                ],
            ),
            (
                "uranus",
                0.05,
                [
                    [-18.27117, 0.98167, 0.24201],
                    [-6.47926, -17.85344, 0.01776],
                    [14.43186, -13.73432, -0.23814],
                    [8.64022, 17.39910, -0.04741],
                    [-18.09659, 2.59568, 0.24392],
                ],
            ),
            (
                "neptune",
                0.05,
                [
                    [-20.31024, -22.49417, 0.93091],
                    [1.51488, 29.82557, -0.64911],
                    [16.81205, -24.99176, 0.12722],
                    [29.82243, 1.63853, -0.72100],
                    [16.44953, 24.85275, -0.89090],
                ],
            ),
            (
                "pluto",
                0.05,
                [
                    [36.32750, -16.70039, -8.71722],
                    [10.29715, 45.14573, -7.81389],
                    [-9.87535, -27.95880, 5.85045],
                    [20.18356, -29.28246, -2.70422],
                    [37.95304, -14.36330, -9.44170],
                ],
            ),
        ];
        for (id, tolerance, places) in horizons {
            let i = index_of(id).unwrap();
            for (jd, place) in DATES.into_iter().zip(places) {
                let p = Sim::new(jd - 2_451_545.0).states[i].au;
                let h = DVec3::from(place);
                let off = p.angle_between(h).to_degrees();
                assert!(off < tolerance, "{id} on JD {jd}: {off:.3}° from where Horizons has it");
                let radial = (p.length() / h.length() - 1.0).abs();
                assert!(radial < 0.002, "{id} on JD {jd}: {:.4} AU from the Sun against Horizons' {:.4}", p.length(), h.length());
            }
        }
    }

    #[test]
    fn planets_show_the_right_face_to_the_sun() {
        // The point under the Sun on Earth, Mars, Jupiter and Saturn from JPL
        // Horizons: the sub-observer point seen from the Sun's centre, as
        // planetodetic longitude (east for Earth, west for the others) and
        // latitude in degrees, with the light time in minutes, on 2 January
        // 1800, 1 January 1900, 1.5 January 2000, 22 December 2026 and
        // 31 December 2050. Horizons gives the point for the moment the light
        // left the planet, so the game is read that many minutes earlier,
        // and its table keeps civil time, so the game is read in Terrestrial
        // Time, 69 s on today: read at the civil time itself, Jupiter and
        // Saturn stood 0.7° short. With the poles drifting as the IAU
        // models have them (Earth's precessing) the longitudes agree to
        // 0.2°; turned about its J2000 pole, Earth stood 1.5° out in 1800
        // and 0.3° in 2050, and Mars 0.2° in 1800.
        const DATES: [f64; 5] = [2_378_497.5, 2_415_020.5, 2_451_545.0, 2_461_396.5, 2_470_171.5];
        let horizons: [(&str, bool, f64, [[f64; 3]; 5]); 4] = [
            (
                "earth",
                true,
                0.3,
                [
                    [183.115996, -23.111858, 8.17720244],
                    [182.907585, -23.201953, 8.17757596],
                    [2.869866, -23.171323, 8.17808762],
                    [181.629403, -23.578112, 8.18137054],
                    [182.739401, -23.231202, 8.17814938],
                ],
            ),
            (
                "mars",
                false,
                0.1,
                [
                    [24.876663, 15.917047, 12.96127669],
                    [315.553434, -9.516315, 11.82143614],
                    [35.996227, -25.373976, 11.57028968],
                    [6.493295, 15.717851, 13.64082169],
                    [76.285634, -15.643226, 12.17016147],
                ],
            ),
            (
                "jupiter",
                false,
                0.2,
                [
                    [268.684414, 2.595883, 42.68748904],
                    [228.049851, -3.522175, 44.78493346],
                    [42.616458, 3.501802, 41.29578448],
                    [104.853095, -0.025384, 44.35107290],
                    [209.543143, -0.556221, 44.56675811],
                ],
            ),
            (
                "saturn",
                false,
                0.3,
                [
                    [186.060151, -22.346983, 75.72206255],
                    [150.544387, 31.653946, 83.72356433],
                    [263.022613, -25.016372, 76.37982690],
                    [149.029964, -10.845480, 78.25888373],
                    [241.832124, 21.988507, 82.56107576],
                ],
            ),
        ];
        for (id, east, tolerance, points) in horizons {
            let i = index_of(id).unwrap();
            // Horizons' latitude is planetodetic; the planetocentric one,
            // which the direction of the Sun gives, lies nearer the equator
            // on a flattened body: a few degrees on the giants, 0.14° on
            // Earth and up to 0.3° on Mars, which are drawn oblate too.
            let flattening = f64::from(BODIES[i].look.shape[1]);
            for (jd, [lon, lat, light_minutes]) in DATES.into_iter().zip(points) {
                let st = Sim::new(astro::tt_from_utc(jd - 2_451_545.0 - light_minutes / 1_440.0)).states[i];
                let to_sun = -st.pos.normalize();
                // Longitude runs east from the prime meridian (frame.x) toward
                // -frame.z, as the sphere mesh is laid out.
                let game_lon = (-to_sun.dot(st.frame.z)).atan2(to_sun.dot(st.frame.x)).to_degrees();
                let game_lat = to_sun.dot(st.frame.y).asin().to_degrees();
                let east_lon = if east { lon } else { -lon };
                let off = (game_lon - east_lon + 540.0).rem_euclid(360.0) - 180.0;
                assert!(off.abs() < tolerance, "{id} on JD {jd}: the Sun stands {off:.2}° in longitude from where Horizons puts it");
                let centric = (lat.to_radians().tan() * flattening * flattening).atan().to_degrees();
                assert!(
                    (game_lat - centric).abs() < 0.1,
                    "{id} on JD {jd}: the Sun stands at latitude {game_lat:.2}°, Horizons' {centric:.2}°"
                );
            }
        }
    }

    #[test]
    fn a_visitor_stands_beside_the_object_it_visits() {
        // From each object's arrival view the visitor is as many true radii
        // from it as it stands drawn radii, so its distance from the Sun is
        // the object's own to the readout's precision (the Sun's visitor
        // stands five solar radii out). On the squeezed scale Jupiter's
        // visitor stood an AU sunward of Jupiter, and Webb's 0.6 AU beyond.
        let sim = Sim::new(9_480.0);
        for (i, b) in BODIES.iter().enumerate().filter(|(_, b)| !b.is_region()) {
            let (target, offset) = sim.vantage(i);
            assert_eq!(target, i, "{}", b.id);
            let at = sim.visitor_au(i, sim.states[i].pos + offset);
            let radii = (at - sim.states[i].au).length() * astro::AU_KM / b.radius_km;
            assert!((radii - offset.length() / sim.states[i].radius).abs() < 1e-6, "{}: {radii} radii out", b.id);
            if i != 0 {
                let off = at.length() - sim.states[i].au.length();
                assert!(off.abs() < 0.005, "{}'s visitor is {off} AU from it", b.id);
            }
        }
    }

    #[test]
    fn moons_stay_outside_their_planets_and_rings() {
        let sim = Sim::new(9000.0);
        for (i, b) in BODIES.iter().enumerate() {
            if let Some(p) = sim.parent[i] {
                if matches!(b.motion, Motion::Moon { .. } | Motion::Lunar) {
                    let gap = (sim.states[i].pos - sim.states[p].pos).length();
                    let mut clear = sim.states[p].radius + sim.states[i].radius;
                    if let Some(rings) = BODIES[p].look.rings {
                        clear = clear.max(sim.states[p].radius * rings.outer as f64);
                    }
                    assert!(gap > clear, "{} overlaps its parent", b.id);
                }
            }
        }
    }

    #[test]
    fn moon_is_new_and_full_on_time() {
        // New and full moons at total eclipses (UTC). At new moon the Moon's
        // ecliptic longitude is the Sun's; at full moon it is opposite.
        let events = [
            (934_369_680_000.0, 0.0),     // 1999-08-11 11:08, new (solar eclipse)
            (948_429_600_000.0, 180.0),   // 2000-01-21 04:40, full (lunar eclipse)
            (1_503_340_200_000.0, 0.0),   // 2017-08-21 18:30, new (solar eclipse)
            (1_667_905_320_000.0, 180.0), // 2022-11-08 11:02, full (lunar eclipse)
            (1_712_600_460_000.0, 0.0),   // 2024-04-08 18:21, new (solar eclipse)
            (1_741_935_300_000.0, 180.0), // 2025-03-14 06:55, full (lunar eclipse)
            (1_772_537_880_000.0, 180.0), // 2026-03-03 11:38, full (lunar eclipse)
        ];
        let lon = |v: DVec3| v.y.atan2(v.x).to_degrees();
        for (ms, phase) in events {
            let sim = Sim::new(astro::tt_from_utc(astro::days_from_unix_ms(ms)));
            let earth = sim.states[index_of("earth").unwrap()].au;
            let moon = sim.states[index_of("moon").unwrap()].au - earth;
            let off = (lon(moon) - lon(-earth) - phase + 540.0).rem_euclid(360.0) - 180.0;
            assert!(off.abs() < 0.5, "{ms}: {off}°");
            // An eclipse needs the Moon near a node of its orbit, on the ecliptic.
            let lat = (moon.z / moon.length()).asin().to_degrees();
            assert!(lat.abs() < 0.7, "{ms}: latitude {lat}°");
        }
    }

    #[test]
    fn the_range_runs_from_1800_to_the_end_of_2050() {
        assert_eq!(astro::civil_from_days(FIRST_DAY), (1800, 1, 1, 0, 0));
        assert_eq!(astro::civil_from_days(LAST_DAY), (2050, 12, 31, 23, 59));
    }

    #[test]
    fn the_moons_axis_follows_cassinis_laws() {
        // 1.54° from ecliptic north, on the opposite side from the orbit's
        // pole (which is 5.145° from it), whatever the node's position.
        let moon = index_of("moon").unwrap();
        for days in [0.0, 1234.5, 3400.0, -40_000.0] {
            let st = Sim::new(days).states[moon];
            let (pole, normal) = (st.frame.y, st.orbit_normal);
            let from_north = pole.dot(DVec3::Y).acos().to_degrees();
            assert!((from_north - 1.54).abs() < 0.01, "{days}: {from_north}°");
            let flat = |v: DVec3| DVec3::new(v.x, 0.0, v.z);
            assert!(flat(pole).dot(flat(normal)) < 0.0, "{days}: pole on the orbit normal's side");
            assert!((pole.dot(normal).acos().to_degrees() - 6.685).abs() < 0.01);
        }
    }

    #[test]
    fn the_moon_is_eclipsed_only_at_a_node() {
        // Full moons of 2025: 13 January 22:27 UTC, with the Moon 5° from the
        // ecliptic and no eclipse; 14 March 06:59 UTC, greatest eclipse of a
        // total one (NASA). Jupiter's shadow falls on Io once an orbit.
        let lit = |id, ms| Sim::new(astro::tt_from_utc(astro::days_from_unix_ms(ms))).states[index_of(id).unwrap()].sunlight;
        assert!(lit("moon", 1_736_807_220_000.0) > 0.999, "{}", lit("moon", 1_736_807_220_000.0));
        assert!(lit("moon", 1_741_935_540_000.0) < 0.1, "{}", lit("moon", 1_741_935_540_000.0));
        let io: Vec<f64> = (0..200).map(|k| Sim::new(9_000.0 + k as f64 * 0.01).states[index_of("io").unwrap()].sunlight).collect();
        assert!(io.iter().any(|&l| l < 1e-6) && io.iter().filter(|&&l| l > 0.999).count() > 150, "{io:?}");
    }

    #[test]
    fn the_moons_shadow_falls_on_earth_only_at_solar_eclipses() {
        // Greatest eclipse of the six solar eclipses of 2024 to 2026 (NASA,
        // UTC): total on 8 April 2024, annular on 2 October 2024, partial on
        // 29 March and 21 September 2025, annular on 17 February 2026 and
        // total on 12 August 2026. Hour by hour through those three years,
        // the Moon's shadow as the renderer casts it reaches Earth's disc
        // within a few hours of each, and at no other time.
        let eclipses = [
            1_712_600_220_000.0, // 2024-04-08 18:17
            1_727_894_700_000.0, // 2024-10-02 18:45
            1_743_245_220_000.0, // 2025-03-29 10:47
            1_758_483_720_000.0, // 2025-09-21 19:42
            1_771_330_320_000.0, // 2026-02-17 12:12
            1_786_556_760_000.0, // 2026-08-12 17:46
        ]
        .map(|ms| astro::tt_from_utc(astro::days_from_unix_ms(ms)));
        let (earth, moon) = (index_of("earth").unwrap(), index_of("moon").unwrap());
        let start = astro::tt_from_utc(astro::days_from_unix_ms(1_704_067_200_000.0)); // 2024 Jan 1
        let mut sim = Sim::new(start);
        let mut seen = [false; 6];
        for hour in 0..3 * 8_766 {
            sim.update(start + hour as f64 / 24.0);
            let e = sim.states[earth];
            let (at, radius) = sim.shadow_caster(moon).unwrap();
            // As planet.frag has it: the shadow reaches as far from its
            // axis as the Moon's radius plus the Sun's at the Moon's distance.
            let to_sun = -e.pos.normalize();
            let along = at.dot(to_sun);
            let reach = e.radius + radius + along * astro::SUN_RADIUS_AU / e.au.length();
            if along > 0.0 && (at - to_sun * along).length() < reach {
                let k = eclipses.iter().position(|&g| (sim.days - g).abs() < 4.0 / 24.0);
                let date = astro::civil_from_days(sim.days);
                seen[k.unwrap_or_else(|| panic!("the Moon's shadow falls on Earth on {date:?}, with no eclipse"))] = true;
            }
        }
        assert_eq!(seen, [true; 6], "eclipses with no shadow on Earth");
        // And it is the Moon's true size for Earth as drawn.
        let (_, radius) = sim.shadow_caster(moon).unwrap();
        assert!((radius / sim.states[earth].radius - 1_737.4 / 6_371.0).abs() < 1e-9);
    }

    #[test]
    fn moons_are_lit_and_approached_by_their_planets_light() {
        // A moon is drawn far nearer its planet than it is, so from where it
        // is drawn the Sun lies up to about 10° from its true direction. It
        // is lit as its planet is, and approached from that light: at the
        // same angle to it wherever the moon is on its orbit.
        for (i, b) in BODIES.iter().enumerate() {
            let period = match b.motion {
                Motion::Moon { period_days, .. } => period_days,
                Motion::Lunar => 27.32,
                _ => continue,
            };
            let angles: Vec<f64> = (0..24)
                .map(|k| {
                    let sim = Sim::new(9_000.0 + period * k as f64 / 24.0);
                    let planet = sim.states[sim.parent[i].unwrap()].pos;
                    let light = sim.light_dir(i).unwrap();
                    assert!(light.angle_between(planet.normalize()) < 1e-9, "{} is not lit as its planet is", b.id);
                    sim.vantage(i).1.angle_between(-light).to_degrees()
                })
                .collect();
            let (lo, hi) = angles.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &a| (lo.min(a), hi.max(a)));
            assert!(hi - lo < 0.5, "{} is approached {lo:.1}° to {hi:.1}° from its light", b.id);
        }
    }

    #[test]
    fn locked_moons_face_their_planet() {
        let sim = Sim::new(1234.5);
        for (i, b) in BODIES.iter().enumerate().filter(|(_, b)| matches!(b.spin, Spin::Locked)) {
            let p = sim.parent[i].unwrap();
            let to_planet = (sim.states[p].pos - sim.states[i].pos).normalize();
            assert!(sim.states[i].frame.x.dot(to_planet) > 0.99, "{}", b.id);
            assert!(sim.states[i].frame.y.dot(sim.states[p].frame.y) > 0.0, "{}'s north pole is on the south side", b.id);
        }
    }

    #[test]
    fn moons_go_round_the_way_their_planet_turns() {
        // The regular moons orbit in the sense their planet spins, which for
        // Uranus is backward about its IAU north pole (the pole on the north
        // side of the Solar System's plane). Triton, a captured body, is the
        // one that goes the other way.
        let (now, later) = (Sim::new(1234.5), Sim::new(1234.5 + 0.01));
        for (i, b) in BODIES.iter().enumerate().filter(|(_, b)| matches!(b.motion, Motion::Moon { .. } | Motion::Lunar)) {
            let p = now.parent[i].unwrap();
            let Spin::Iau { rate, .. } = BODIES[p].spin else { panic!("{} has no spin model", BODIES[p].id) };
            let spin = now.states[p].frame.y * rate.signum();
            let at = |sim: &Sim| sim.states[i].pos - sim.states[p].pos;
            let along = at(&now).cross(at(&later)).dot(spin);
            let backward = b.id == "triton";
            assert!((along < 0.0) == backward, "{} goes round {} the wrong way", b.id, BODIES[p].id);
        }
    }

    #[test]
    fn moons_are_where_jpl_horizons_puts_them() {
        // Each moon's place relative to its planet (J2000 ecliptic, km) from
        // JPL Horizons on 1 January 1850, 1.5 January 2000 and 17 December
        // 2026, and how far from that direction the game may put it. Titan's
        // and Iapetus's eccentric orbits carry them a few degrees ahead of
        // and behind a steady motion, and what is left of Mimas's 44° swing
        // to either side of its mean place every 70 years, in resonance with
        // Tethys, once a libration has taken most of it out; Phobos's
        // spiral inward, which would have put it 15° out, is modelled too.
        // (Charon follows Pluto's spin; see pluto_and_charon_face_each_other.)
        const DATES: [f64; 3] = [2_396_758.5, 2_451_545.0, 2_461_391.5];
        let horizons: [(&str, f64, [[f64; 3]; 3]); 12] = [
            ("phobos", 2.5, [[5.3725e3, -6.8524e3, -3.1427e3], [-1.9890e3, -9.2875e3, 5.5816e2], [3.0678e3, 8.6781e3, -1.0173e3]]),
            ("deimos", 1.5, [[-2.0142e4, -7.9436e3, 9.0390e3], [1.0366e4, -1.9995e4, -6.5305e3], [-1.7848e4, 1.2476e4, 8.7085e3]]),
            ("io", 1.0, [[2.6943e5, 3.2635e5, 1.5814e4], [3.9971e5, 1.2927e5, 1.0663e4], [1.3465e4, -4.2024e5, -1.5034e4]]),
            ("europa", 1.5, [[5.5303e5, -3.8164e5, -3.6997e3], [-5.6124e5, -3.5601e5, -1.7954e4], [-3.1758e5, 5.8478e5, 1.1145e4]]),
            ("ganymede", 1.0, [[1.0379e6, 2.7029e5, 1.9657e4], [-8.2135e5, -6.8539e5, -3.4558e4], [7.1769e5, -7.9054e5, -1.9710e4]]),
            ("callisto", 1.5, [[-1.7048e6, 8.0190e5, 1.5275e4], [3.2508e5, 1.8523e6, 6.4755e4], [3.4135e5, 1.8454e6, 6.2394e4]]),
            ("mimas", 4.5, [[6.4424e4, 1.5386e5, -8.1092e4], [1.4099e5, -1.0764e5, 4.4399e4], [2.0092e4, -1.6400e5, 8.9833e4]]),
            ("enceladus", 1.0, [[2.0272e5, 1.0213e5, -7.3094e4], [1.6171e5, -1.5932e5, 6.7787e4], [2.2470e5, -7.4255e4, 1.7165e4]]),
            ("titan", 4.0, [[-1.2084e6, 1.4890e4, 1.0169e5], [-9.4680e5, 7.6687e5, -3.0296e5], [9.2152e5, -7.0347e5, 2.7105e5]]),
            ("iapetus", 4.5, [[3.4002e6, -1.3253e5, -6.1983e5], [-2.8538e6, -2.0199e6, 1.0508e6], [-7.0265e5, -3.4080e6, 9.2439e5]]),
            ("miranda", 2.0, [[-8.6070e4, 1.4508e4, -9.6336e4], [-1.0433e5, 4.5977e3, -7.7053e4], [-1.1874e5, 4.0555e4, 3.2938e4]]),
            ("triton", 0.5, [[1.1648e5, -2.8790e5, -1.7149e5], [-2.0570e5, 1.2406e5, 2.6100e5], [2.3245e5, -7.0928e4, -2.5848e5]]),
        ];
        for (id, tolerance, places) in horizons {
            let i = index_of(id).unwrap();
            for (jd, place) in DATES.into_iter().zip(places) {
                let sim = Sim::new(jd - 2_451_545.0);
                let from_planet = sim.states[i].au - sim.states[sim.parent[i].unwrap()].au;
                let off = from_planet.angle_between(DVec3::from(place)).to_degrees();
                assert!(off < tolerance, "{id} on JD {jd}: {off:.1}° from where Horizons has it");
            }
        }
    }

    #[test]
    fn triton_spins_backward_about_a_north_pole_on_neptunes_side() {
        // Triton orbits backward. By the IAU convention its north pole is on
        // the same side as Neptune's and it spins backward about it, so its
        // southern polar cap, which Voyager 2 saw, is drawn in the south.
        let (n, t) = (index_of("neptune").unwrap(), index_of("triton").unwrap());
        let (now, later) = (Sim::new(1234.5), Sim::new(1234.6));
        let triton = now.states[t].frame;
        assert!(triton.y.dot(now.states[n].frame.y) > 0.5);
        let turn = triton.x.cross(later.states[t].frame.x).dot(triton.y);
        assert!(turn < 0.0, "{turn}");
    }

    #[test]
    fn a_sun_facing_craft_turns_no_faster_than_its_sun_line() {
        // A craft's dish or shield faces the Sun; its roll about that line
        // is not modelled, so it is at least steady. Picked by
        // any_orthonormal_vector, it flipped half a turn as the craft's
        // direction from the Sun crossed the line of the equinoxes: Webb
        // every March and September, Parker twice an orbit.
        for (i, b) in BODIES.iter().enumerate().filter(|(_, b)| matches!(b.spin, Spin::FaceSun)) {
            let start = astro::days_from_year(2024.0);
            let mut prev = Sim::new(start).states[i].frame;
            for k in 1..=366 * 4 {
                let frame = Sim::new(start + k as f64 / 4.0).states[i].frame;
                let sun = prev.y.angle_between(frame.y).to_degrees();
                let roll = prev.x.angle_between(frame.x).max(prev.z.angle_between(frame.z)).to_degrees();
                let (y, m, d, _, _) = astro::civil_from_days(start + k as f64 / 4.0);
                assert!(roll < 2.0 * sun + 1.0, "{} turned {roll:.0}° in six hours on {y}-{m:02}-{d:02}, its Sun line {sun:.1}°", b.id);
                prev = frame;
            }
        }
    }

    #[test]
    fn pluto_and_charon_face_each_other() {
        // Pluto's prime meridian is defined as the mean sub-Charon meridian,
        // so it should point at Charon whatever the date, with Charon's orbit
        // and Pluto's spin turning the same way.
        let (p, c) = (index_of("pluto").unwrap(), index_of("charon").unwrap());
        for year in [1800.0, 1930.0, 2015.5, 2050.9] {
            let sim = Sim::new(astro::days_from_year(year));
            let to_charon = (sim.states[c].pos - sim.states[p].pos).normalize();
            let facing = sim.states[p].frame.x.dot(to_charon);
            assert!(facing > 0.999, "{year}: {facing}");
            assert!(sim.states[c].frame.x.dot(-to_charon) > 0.999);
        }
    }

    #[test]
    fn ringed_worlds_are_approached_from_the_lit_face_of_their_rings() {
        // The arrival view of a ringed world looks at the face of its rings
        // the Sun lights, standing at least 19° over the ring plane, so
        // the rings are never a line seen edge-on nor a dim sheet seen from
        // their dark face. Which face that is changes at every ring-plane
        // crossing: the Sun crossed to the south face of Saturn's rings in
        // May 2025, and crosses twice an orbit, seventeen times over the
        // game's dates; Jupiter's forty-two times.
        let mut crossings = [0; 6];
        let mut last = [0.0f64; 6];
        let ringed: Vec<(usize, &Body)> = BODIES.iter().enumerate().filter(|(_, b)| b.look.rings.is_some()).collect();
        assert_eq!(ringed.len(), 6);
        for month in 0..=250 * 12 {
            let sim = Sim::new(FIRST_DAY + f64::from(month) * astro::DAYS_PER_YEAR / 12.0);
            for (k, &(i, b)) in ringed.iter().enumerate() {
                let pole = sim.states[i].frame.y;
                // The Sun's height over the ring plane, as a share of the distance.
                let sun = -sim.states[i].pos.normalize().dot(pole);
                let (target, offset) = sim.vantage(i);
                assert_eq!(target, i, "{}", b.id);
                let view = offset.normalize().dot(pole).asin().to_degrees();
                let (y, m, _, _, _) = astro::civil_from_days(sim.days);
                assert!(
                    view.signum() == sun.signum(),
                    "{} in {y}-{m:02}: the view stands {view:.1}° over the rings, the Sun {:.1}°",
                    b.id,
                    sun.asin().to_degrees()
                );
                assert!(view.abs() > 19.0, "{} in {y}-{m:02}: the view stands only {view:.1}° over the rings", b.id);
                crossings[k] += usize::from(month > 0 && last[k].signum() != sun.signum());
                last[k] = sun;
            }
        }
        for (k, (i, b)) in ringed.iter().enumerate() {
            let expected = match b.id {
                "saturn" => Some(17),
                "jupiter" => Some(42),
                _ => None,
            };
            assert!(
                expected.is_none_or(|n| n == crossings[k]) && crossings[k] >= 2,
                "{}: {} ring-plane crossings",
                BODIES[*i].id,
                crossings[k]
            );
        }
    }
}
