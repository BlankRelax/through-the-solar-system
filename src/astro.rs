//! Time, orbits, rotation and reference frames, and the compressed scale the
//! game draws in.
//!
//! Positions are heliocentric, in astronomical units, in the J2000 ecliptic
//! frame (x toward the March equinox, z toward ecliptic north). The renderer
//! works in "display units" in a y-up frame; `to_display` converts.

use glam::DVec3;
use std::f64::consts::{PI, TAU};

pub const AU_KM: f64 = 149_597_870.7;
pub const EARTH_RADIUS_KM: f64 = 6_371.0;
pub const LIGHT_SECONDS_PER_AU: f64 = 499.004_784;
pub const DAYS_PER_YEAR: f64 = 365.25;
pub const DAYS_PER_CENTURY: f64 = 36_525.0;
const UNIX_EPOCH_JD: f64 = 2_440_587.5;
const J2000_JD: f64 = 2_451_545.0;
/// Obliquity of the ecliptic at J2000 (IAU 2006).
const OBLIQUITY_DEG: f64 = 23.439_279;

/// Display units per sqrt(AU): 1 AU is 60 units out, 100 AU is 600.
pub const DISTANCE_SCALE: f64 = 60.0;
/// The Sun is drawn smaller than the rule below would make it, so Mercury
/// still has room to orbit.
pub const SUN_DISPLAY_RADIUS: f64 = 8.0;

// --- time ---------------------------------------------------------------------

/// Days since J2000.0 (2000 January 1, 12:00) for a Unix time in
/// milliseconds, on the civil clock (UTC) that the time came from; the
/// models are evaluated in Terrestrial Time, which `tt_from_utc` gives.
pub fn days_from_unix_ms(ms: f64) -> f64 {
    ms / 86_400_000.0 + UNIX_EPOCH_JD - J2000_JD
}

pub fn unix_ms_from_days(days: f64) -> f64 {
    (days - UNIX_EPOCH_JD + J2000_JD) * 86_400_000.0
}

/// Days since J2000 for a decimal (Julian) year such as 2025.0.
pub fn days_from_year(year: f64) -> f64 {
    (year - 2000.0) * DAYS_PER_YEAR
}

pub fn year_from_days(days: f64) -> f64 {
    2000.0 + days / DAYS_PER_YEAR
}

/// ΔT, in seconds: how far Terrestrial Time, the uniform time the
/// planetary elements and the rotation models count, runs ahead of the
/// civil clock, which follows Earth's uneven spin. 13.7 s in 1800, −2.8 s
/// in 1900, 63.8 s in 2000 and 69 s since 2019. The polynomial fits of
/// Espenak and Meeus to the measured values up to 2005, then the measured
/// plateau, held into the future, where it is anyone's guess.
pub fn delta_t_seconds(days: f64) -> f64 {
    let y = year_from_days(days);
    let poly = |t: f64, c: &[f64]| c.iter().rev().fold(0.0, |sum, &k| sum * t + k);
    if y < 1860.0 {
        poly(
            y - 1800.0,
            &[13.72, -0.332_447, 0.006_861_2, 0.004_111_6, -0.000_374_36, 0.000_012_127_2, -0.000_000_169_9, 0.000_000_000_875],
        )
    } else if y < 1900.0 {
        poly(y - 1860.0, &[7.62, 0.5737, -0.251_754, 0.016_806_68, -0.000_447_362_4, 1.0 / 233_174.0])
    } else if y < 1920.0 {
        poly(y - 1900.0, &[-2.79, 1.494_119, -0.059_893_9, 0.006_196_6, -0.000_197])
    } else if y < 1941.0 {
        poly(y - 1920.0, &[21.20, 0.844_93, -0.076_100, 0.002_093_6])
    } else if y < 1961.0 {
        poly(y - 1950.0, &[29.07, 0.407, -1.0 / 233.0, 1.0 / 2_547.0])
    } else if y < 1986.0 {
        poly(y - 1975.0, &[45.45, 1.067, -1.0 / 260.0, -1.0 / 718.0])
    } else if y < 2005.0 {
        poly(y - 2000.0, &[63.86, 0.3345, -0.060_374, 0.001_727_5, 0.000_651_814, 0.000_023_735_99])
    } else {
        (64.69 + 0.32 * (y - 2005.0)).min(69.2)
    }
}

/// Days since J2000 in Terrestrial Time for days since J2000 on the civil
/// clock (UTC): what the models are evaluated at for a moment on the clock.
pub fn tt_from_utc(days: f64) -> f64 {
    days + delta_t_seconds(days) / 86_400.0
}

/// Calendar date and time (UTC, proleptic Gregorian) for days since J2000.
pub fn civil_from_days(days: f64) -> (i64, u32, u32, u32, u32) {
    // Rounded to the millisecond: the trip through days loses a few hundredths
    // of one, which would put an exact minute into the minute before.
    let ms = unix_ms_from_days(days).round();
    let total_minutes = (ms / 60_000.0).floor() as i64;
    let day = total_minutes.div_euclid(1440);
    let minute_of_day = total_minutes.rem_euclid(1440);
    // Howard Hinnant's days-to-civil algorithm.
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, (minute_of_day / 60) as u32, (minute_of_day % 60) as u32)
}

// --- frames -------------------------------------------------------------------

/// Ecliptic (z north) to the renderer's y-up frame. A proper rotation, so
/// cross products keep their meaning.
pub fn ecl_to_render(v: DVec3) -> DVec3 {
    DVec3::new(v.x, v.z, -v.y)
}

pub fn render_to_ecl(v: DVec3) -> DVec3 {
    DVec3::new(v.x, -v.z, v.y)
}

pub fn equatorial_to_ecliptic(v: DVec3) -> DVec3 {
    let (s, c) = OBLIQUITY_DEG.to_radians().sin_cos();
    DVec3::new(v.x, v.y * c + v.z * s, -v.y * s + v.z * c)
}

pub fn ecliptic_to_equatorial(v: DVec3) -> DVec3 {
    let (s, c) = OBLIQUITY_DEG.to_radians().sin_cos();
    DVec3::new(v.x, v.y * c - v.z * s, v.y * s + v.z * c)
}

/// Unit vector in the equatorial frame for a right ascension and declination.
pub fn radec(ra_deg: f64, dec_deg: f64) -> DVec3 {
    let (sa, ca) = ra_deg.to_radians().sin_cos();
    let (sd, cd) = dec_deg.to_radians().sin_cos();
    DVec3::new(cd * ca, cd * sa, sd)
}

/// Unit vector in the ecliptic frame for an ecliptic longitude and latitude.
pub fn ecliptic_dir(lon_deg: f64, lat_deg: f64) -> DVec3 {
    let (sl, cl) = lon_deg.to_radians().sin_cos();
    let (sb, cb) = lat_deg.to_radians().sin_cos();
    DVec3::new(cb * cl, cb * sl, sb)
}

/// Equatorial (J2000) to galactic coordinates (the standard IAU rotation).
pub fn equatorial_to_galactic(v: DVec3) -> DVec3 {
    DVec3::new(
        -0.054_875_560_4 * v.x - 0.873_437_090_2 * v.y - 0.483_835_015_5 * v.z,
        0.494_109_427_9 * v.x - 0.444_829_630_0 * v.y + 0.746_982_244_5 * v.z,
        -0.867_666_149_0 * v.x - 0.198_076_373_4 * v.y + 0.455_983_776_2 * v.z,
    )
}

/// Galactic to equatorial: the transpose of the rotation above.
pub fn galactic_to_equatorial(v: DVec3) -> DVec3 {
    DVec3::new(
        -0.054_875_560_4 * v.x + 0.494_109_427_9 * v.y - 0.867_666_149_0 * v.z,
        -0.873_437_090_2 * v.x - 0.444_829_630_0 * v.y - 0.198_076_373_4 * v.z,
        -0.483_835_015_5 * v.x + 0.746_982_244_5 * v.y + 0.455_983_776_2 * v.z,
    )
}

// --- the compressed scale ------------------------------------------------------

/// Distance from the Sun on screen for a real distance: the square root keeps
/// Mercury and the Oort cloud in one flyable scene.
pub fn au_to_display(r_au: f64) -> f64 {
    DISTANCE_SCALE * r_au.max(0.0).sqrt()
}

pub fn display_to_au(r: f64) -> f64 {
    let x = r / DISTANCE_SCALE;
    x * x
}

/// A heliocentric ecliptic position in AU, moved to where the game draws it:
/// same direction from the Sun, compressed distance.
pub fn to_display(p_au: DVec3) -> DVec3 {
    let r = p_au.length();
    if r < 1e-12 {
        return DVec3::ZERO;
    }
    ecl_to_render(p_au) * (au_to_display(r) / r)
}

/// The inverse of `to_display`.
#[cfg(test)]
pub fn from_display(p: DVec3) -> DVec3 {
    let r = p.length();
    if r < 1e-12 {
        return DVec3::ZERO;
    }
    render_to_ecl(p) * (display_to_au(r) / r)
}

/// Drawn radius for a real radius. Sizes grow as R^0.55, so Jupiter is still
/// clearly the giant but a 10 km moon is not invisible.
pub fn display_radius(radius_km: f64) -> f64 {
    (0.9 * (radius_km / EARTH_RADIUS_KM).powf(0.55)).max(0.012)
}

/// Drawn distance of a moon from its planet's centre, in display units.
pub fn moon_display_distance(parent_display: f64, a_km: f64, parent_km: f64) -> f64 {
    parent_display * (1.0 + 1.2 * (a_km / parent_km - 1.0).max(0.1).sqrt())
}

// --- orbits ---------------------------------------------------------------------

/// Keplerian elements in the form of JPL's "Approximate Positions of the
/// Planets" (Standish): a [AU], e, I, L, long. of perihelion, long. of the
/// ascending node [deg], each with a rate per Julian century.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kepler {
    pub at_j2000: [f64; 6],
    pub per_century: [f64; 6],
}

impl Kepler {
    /// From classical elements valid at `epoch_year`: semi-major axis [AU],
    /// eccentricity, inclination, node, argument of perihelion and mean
    /// anomaly [deg]. The mean motion follows from Kepler's third law. An
    /// unbound orbit (e > 1) has a negative semi-major axis, as JPL gives it.
    pub fn classical(a: f64, e: f64, i: f64, node: f64, peri: f64, mean_anomaly: f64, epoch_year: f64) -> Self {
        let lp = node + peri;
        let n_per_century = 360.0 / a.abs().powf(1.5) * 100.0;
        let centuries = (epoch_year - 2000.0) / 100.0;
        let l0 = mean_anomaly + lp - n_per_century * centuries;
        Kepler { at_j2000: [a, e, i, l0, lp, node], per_century: [0.0, 0.0, 0.0, n_per_century, 0.0, 0.0] }
    }

    fn elements(&self, days: f64) -> [f64; 6] {
        let t = days / DAYS_PER_CENTURY;
        let mut el = self.at_j2000;
        for (x, r) in el.iter_mut().zip(self.per_century) {
            *x += r * t;
        }
        el
    }

    /// Whether the orbit closes: an ellipse rather than a hyperbola.
    pub fn is_bound(&self) -> bool {
        self.at_j2000[1] < 1.0
    }

    /// Heliocentric ecliptic position in AU.
    pub fn position(&self, days: f64) -> DVec3 {
        let [a, e, i, _, lp, node] = self.elements(days);
        point_on_orbit(a, e, i, node, lp - node, self.anomaly(days))
    }

    /// Eccentric anomaly (hyperbolic, for an unbound orbit) at `days`.
    fn anomaly(&self, days: f64) -> f64 {
        let [_, e, _, l, lp, _] = self.elements(days);
        let m = (l - lp).to_radians();
        if e < 1.0 {
            solve_kepler(wrap_pi(m), e)
        } else {
            solve_hyperbolic(m, e)
        }
    }

    /// `n` points around the whole orbit as it is at `days`, evenly spaced in
    /// eccentric anomaly (denser near perihelion, where the orbit bends most).
    /// For a bound orbit only; see `arc` for a hyperbola.
    pub fn path(&self, days: f64, n: usize) -> Vec<DVec3> {
        let [a, e, i, _, lp, node] = self.elements(days);
        let (p, q) = orbit_axes(i, node, lp - node);
        (0..n).map(|k| point_on_axes(a, e, p, q, TAU * k as f64 / n as f64)).collect()
    }

    /// `n` points along the orbit from where the body is at `from_days` to
    /// where it is at `to_days`: the part of a hyperbola worth drawing.
    pub fn arc(&self, from_days: f64, to_days: f64, n: usize) -> Vec<DVec3> {
        let [a, e, i, _, lp, node] = self.elements(from_days);
        let (p, q) = orbit_axes(i, node, lp - node);
        let (h0, h1) = (self.anomaly(from_days), self.anomaly(to_days));
        (0..n).map(|k| point_on_axes(a, e, p, q, h0 + (h1 - h0) * k as f64 / (n - 1).max(1) as f64)).collect()
    }
}

fn wrap_pi(x: f64) -> f64 {
    (x + PI).rem_euclid(TAU) - PI
}

/// Eccentric anomaly for a mean anomaly (radians), by Newton's method.
pub fn solve_kepler(m: f64, e: f64) -> f64 {
    let mut ea = if e < 0.8 { m } else { PI.copysign(m) };
    for _ in 0..60 {
        let step = (ea - e * ea.sin() - m) / (1.0 - e * ea.cos());
        ea -= step;
        if step.abs() < 1e-13 {
            break;
        }
    }
    ea
}

/// Hyperbolic eccentric anomaly for a mean anomaly (radians, unwrapped) and
/// e > 1, by Newton's method on M = e sinh H − H.
pub fn solve_hyperbolic(m: f64, e: f64) -> f64 {
    // Start from the large-|H| asymptote, which also serves near perihelion.
    let mut h = (2.0 * m.abs() / e + 1.8).ln().copysign(m);
    for _ in 0..60 {
        let step = (e * h.sinh() - h - m) / (e * h.cosh() - 1.0);
        h -= step;
        if step.abs() < 1e-13 {
            break;
        }
    }
    h
}

/// The orbit's axes in the ecliptic frame: `p` toward perihelion and `q` a
/// quarter turn on in the direction of motion. They are fixed along an
/// orbit, so a whole path shares one pair.
fn orbit_axes(i_deg: f64, node_deg: f64, peri_deg: f64) -> (DVec3, DVec3) {
    let (so, co) = peri_deg.to_radians().sin_cos();
    let (sn, cn) = node_deg.to_radians().sin_cos();
    let (si, ci) = i_deg.to_radians().sin_cos();
    (
        DVec3::new(co * cn - so * sn * ci, co * sn + so * cn * ci, so * si),
        DVec3::new(-so * cn - co * sn * ci, -so * sn + co * cn * ci, co * si),
    )
}

/// The point at eccentric anomaly `ea` on the orbit with axes `p`, `q`. On
/// a hyperbola (e > 1, a < 0) `ea` is the hyperbolic anomaly.
fn point_on_axes(a: f64, e: f64, p: DVec3, q: DVec3, ea: f64) -> DVec3 {
    if e < 1.0 {
        p * (a * (ea.cos() - e)) + q * (a * (1.0 - e * e).sqrt() * ea.sin())
    } else {
        p * (a * (ea.cosh() - e)) + q * (-a * (e * e - 1.0).sqrt() * ea.sinh())
    }
}

fn point_on_orbit(a: f64, e: f64, i_deg: f64, node_deg: f64, peri_deg: f64, ea: f64) -> DVec3 {
    let (p, q) = orbit_axes(i_deg, node_deg, peri_deg);
    point_on_axes(a, e, p, q, ea)
}

// --- the Moon -------------------------------------------------------------------

/// Earth's equatorial radius, against which the Moon's parallax is measured.
const EARTH_EQUATORIAL_RADIUS_KM: f64 = 6_378.14;
/// General precession in ecliptic longitude, degrees per Julian century.
const PRECESSION_DEG_PER_CENTURY: f64 = 1.396_971;

/// The main periodic terms of the Moon's motion, from the Astronomical
/// Almanac's low-precision formulae: (k, a, b) stands for k · sin (or cos)
/// of (a + b·T) degrees, with T in Julian centuries from J2000.
const MOON_LONGITUDE: [(f64, f64, f64); 6] = [
    (6.29, 135.0, 477_198.87),
    (-1.27, 259.3, -413_335.36),
    (0.66, 235.7, 890_534.22),
    (0.21, 269.9, 954_397.74),
    (-0.19, 357.5, 35_999.05),
    (-0.11, 186.5, 966_404.03),
];
const MOON_LATITUDE: [(f64, f64, f64); 4] =
    [(5.13, 93.3, 483_202.02), (0.28, 228.2, 960_400.89), (-0.28, 318.3, 6_003.15), (-0.17, 217.6, -407_332.21)];
const MOON_PARALLAX: [(f64, f64, f64); 4] =
    [(0.0518, 135.0, 477_198.87), (0.0095, 259.3, -413_335.36), (0.0078, 235.7, 890_534.22), (0.0028, 269.9, 954_397.74)];

/// The Moon as seen from Earth: its direction (a unit vector in the J2000
/// ecliptic frame) and its distance in km. Its eccentric orbit and the
/// Sun's pull put it up to several degrees ahead of or behind a steady
/// motion; with the terms above it is good to about 0.3° on the sky and
/// 0.3% in distance.
pub fn moon_from_earth(days: f64) -> (DVec3, f64) {
    let t = days / DAYS_PER_CENTURY;
    let sum = |terms: &[(f64, f64, f64)], f: fn(f64) -> f64| terms.iter().map(|&(k, a, b)| k * f((a + b * t).to_radians())).sum::<f64>();
    // The series counts longitude from the equinox of the date; the
    // planets' elements count it from J2000's.
    let lon = 218.32 + 481_267.881 * t + sum(&MOON_LONGITUDE, f64::sin) - PRECESSION_DEG_PER_CENTURY * t;
    let lat = sum(&MOON_LATITUDE, f64::sin);
    let parallax = 0.9508 + sum(&MOON_PARALLAX, f64::cos);
    (ecliptic_dir(lon, lat), EARTH_EQUATORIAL_RADIUS_KM / parallax.to_radians().sin())
}

// --- eclipses -------------------------------------------------------------------

/// The Sun's mean radius, 695,700 km, in AU.
pub const SUN_RADIUS_AU: f64 = 695_700.0 / AU_KM;

/// How much of the Sun a body at `body_au` sees past a sphere of
/// `radius_au` centred at `caster_au` (heliocentric, AU): 1 in full
/// sunlight, 0 in the umbra, in between in the penumbra. The two discs are
/// taken as flat, which is fine for the few degrees they subtend.
pub fn sunlight(body_au: DVec3, caster_au: DVec3, radius_au: f64) -> f64 {
    let to_sun = -body_au;
    let to_caster = caster_au - body_au;
    let (d_sun, d_caster) = (to_sun.length(), to_caster.length());
    if d_caster < 1e-12 || d_caster >= d_sun {
        return 1.0;
    }
    let sun = (SUN_RADIUS_AU / d_sun).min(1.0).asin();
    let caster = (radius_au / d_caster).min(1.0).asin();
    1.0 - disc_overlap(sun, caster, to_sun.angle_between(to_caster)) / (PI * sun * sun)
}

/// The area two discs of radii `r1` and `r2`, centres `d` apart, share.
fn disc_overlap(r1: f64, r2: f64, d: f64) -> f64 {
    if d >= r1 + r2 {
        return 0.0;
    }
    if d <= (r1 - r2).abs() {
        return PI * r1.min(r2) * r1.min(r2);
    }
    let a1 = ((d * d + r1 * r1 - r2 * r2) / (2.0 * d * r1)).clamp(-1.0, 1.0).acos();
    let a2 = ((d * d + r2 * r2 - r1 * r1) / (2.0 * d * r2)).clamp(-1.0, 1.0).acos();
    let kite = ((-d + r1 + r2) * (d + r1 - r2) * (d - r1 + r2) * (d + r1 + r2)).max(0.0).sqrt();
    r1 * r1 * a1 + r2 * r2 * a2 - 0.5 * kite
}

// --- rotation -------------------------------------------------------------------

/// A body-fixed frame in render coordinates: `x` points at the prime meridian
/// on the equator, `y` at the north pole, `z = x × y`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: DVec3,
    pub y: DVec3,
    pub z: DVec3,
}

impl Frame {
    pub const IDENTITY: Frame = Frame { x: DVec3::X, y: DVec3::Y, z: DVec3::Z };

    pub fn from_pole_and_prime(pole: DVec3, prime: DVec3) -> Frame {
        let y = pole.normalize();
        let x = (prime - y * prime.dot(y)).normalize();
        Frame { x, y, z: x.cross(y) }
    }
}

/// IAU rotation model: north pole at (ra, dec), prime meridian at
/// W = w0 + rate · days measured from the node of the body's equator on the
/// Earth's equator.
pub fn iau_frame(ra_deg: f64, dec_deg: f64, w0: f64, rate_deg_per_day: f64, days: f64) -> Frame {
    let pole = radec(ra_deg, dec_deg);
    let (sa, ca) = ra_deg.to_radians().sin_cos();
    let node = DVec3::new(-sa, ca, 0.0);
    let (sw, cw) = (w0 + rate_deg_per_day * days).to_radians().sin_cos();
    let prime = node * cw + pole.cross(node) * sw;
    let to_render = |v| ecl_to_render(equatorial_to_ecliptic(v));
    Frame::from_pole_and_prime(to_render(pole), to_render(prime))
}

/// A steady spin about ecliptic north (for bodies whose pole is unknown).
pub fn simple_frame(period_hours: f64, days: f64) -> Frame {
    let angle = TAU * days * 24.0 / period_hours;
    let (s, c) = angle.sin_cos();
    let prime = ecl_to_render(DVec3::new(c, s, 0.0));
    Frame::from_pole_and_prime(DVec3::Y, prime)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn earth() -> Kepler {
        Kepler {
            at_j2000: [1.000_002_61, 0.016_711_23, -0.000_015_31, 100.464_571_66, 102.937_681_93, 0.0],
            per_century: [0.000_005_62, -0.000_043_92, -0.012_946_68, 35_999.372_449_81, 0.323_273_64, 0.0],
        }
    }

    #[test]
    fn earth_at_j2000() {
        // Earth–Moon barycentre on 2000 Jan 1.5: about (-0.177, 0.967, 0) AU.
        let p = earth().position(0.0);
        assert!((p.x + 0.177).abs() < 0.01 && (p.y - 0.967).abs() < 0.01, "{p:?}");
    }

    #[test]
    fn perihelion_in_early_january() {
        let k = earth();
        let jan3 = days_from_year(2025.0) + 2.5;
        let jul4 = jan3 + 182.0;
        assert!(k.position(jan3).length() < 0.984);
        assert!(k.position(jul4).length() > 1.015);
    }

    #[test]
    fn kepler_solver_handles_comets() {
        for &e in &[0.0, 0.2, 0.9, 0.967, 0.99] {
            for k in -20..=20 {
                let m = k as f64 * 0.157;
                let ea = solve_kepler(m, e);
                assert!((ea - e * ea.sin() - m).abs() < 1e-9, "e={e} m={m}");
            }
        }
    }

    #[test]
    fn hyperbolic_solver_and_orbit() {
        for &e in &[1.05, 1.2, 3.36, 6.12] {
            for k in -40..=40 {
                let m = k as f64 * 0.9;
                let h = solve_hyperbolic(m, e);
                assert!((e * h.sinh() - h - m).abs() < 1e-9, "e={e} m={m}");
            }
        }
        // A hyperbola with q = 1.5 AU, perihelion at the epoch: closest then,
        // symmetric about it, and with the speed of an unbound orbit far out.
        let k = Kepler::classical(-0.5, 4.0, 10.0, 40.0, 70.0, 0.0, 2020.0);
        assert!(!k.is_bound());
        let t0 = days_from_year(2020.0);
        let r = |dt: f64| k.position(t0 + dt).length();
        assert!((r(0.0) - 1.5).abs() < 1e-9 && r(30.0) > 1.5 && r(-30.0) > 1.5);
        assert!((r(100.0) - r(-100.0)).abs() < 1e-6);
        let v_inf_au_per_day = (k.position(t0 + 5000.0) - k.position(t0 + 4000.0)).length() / 1000.0;
        let expected = 0.017_202 / 0.5_f64.sqrt(); // sqrt(GM/|a|), with GM = k² AU³/day²
        assert!((v_inf_au_per_day - expected).abs() / expected < 0.01, "{v_inf_au_per_day} {expected}");
        // The arc runs from where it was to where it will be.
        let arc = k.arc(t0 - 1000.0, t0 + 2000.0, 7);
        assert!((arc[0] - k.position(t0 - 1000.0)).length() < 1e-9);
        assert!((arc[6] - k.position(t0 + 2000.0)).length() < 1e-9);
    }

    #[test]
    fn moon_distance_follows_perigee_and_apogee() {
        // The closest perigee of 2016: 356,509 km, on 14 November at 11:22 UTC.
        let (_, km) = moon_from_earth(days_from_unix_ms(1_479_122_520_000.0));
        assert!((km - 356_509.0).abs() < 1_500.0, "{km}");
        // Over a year it swings between about 357,000 and 406,000 km.
        let start = days_from_year(2025.0);
        let year: Vec<f64> = (0..365 * 8).map(|k| moon_from_earth(start + k as f64 / 8.0).1).collect();
        let (near, far) = year.iter().fold((f64::MAX, 0.0f64), |(lo, hi), &d| (lo.min(d), hi.max(d)));
        assert!(near < 360_000.0 && far > 404_000.0, "{near} {far}");
    }

    #[test]
    fn display_scale_round_trips() {
        let p = DVec3::new(3.0, -4.0, 1.0);
        assert!((from_display(to_display(p)) - p).length() < 1e-9);
        assert!((au_to_display(1.0) - DISTANCE_SCALE).abs() < 1e-12);
    }

    #[test]
    fn calendar() {
        assert_eq!(civil_from_days(0.0), (2000, 1, 1, 12, 0));
        let ms = 1_761_350_400_000.0; // 2025-10-25T00:00:00Z
        assert_eq!(civil_from_days(days_from_unix_ms(ms)), (2025, 10, 25, 0, 0));
        // Exact minutes stay in their minute whatever the rounding on the way
        // (integer days fall at noon, so midnight is half a day on).
        for year in 1800..=2050 {
            let day = days_from_year(year as f64 + 0.37).floor() + 0.5;
            for minute in [0.0, 433.0, 720.0, 1110.0, 1439.0] {
                let days = day + minute / 1440.0;
                let (_, _, _, hh, mm) = civil_from_days(days_from_unix_ms(unix_ms_from_days(days)));
                assert_eq!(f64::from(hh * 60 + mm), minute, "{year} {days}");
            }
        }
    }

    #[test]
    fn terrestrial_time_runs_ahead_of_the_clock_by_delta_t() {
        // Measured ΔT (IERS, Astronomical Almanac): the Earth ran fast around
        // 1900, and has held steady since 2019.
        for (year, measured) in [
            (1800.0, 13.7),
            (1850.0, 7.1),
            (1900.0, -2.8),
            (1950.0, 29.1),
            (1975.0, 45.5),
            (2000.0, 63.8),
            (2010.0, 66.1),
            (2020.0, 69.4),
            (2025.0, 69.2),
        ] {
            let dt = delta_t_seconds(days_from_year(year));
            assert!((dt - measured).abs() < 0.6, "{year}: {dt} s against {measured}");
        }
        // The fits join to within a second, and TT is the clock plus ΔT.
        for year in [1860.0, 1900.0, 1920.0, 1941.0, 1961.0, 1986.0, 2005.0] {
            let (before, after) = (delta_t_seconds(days_from_year(year - 1e-6)), delta_t_seconds(days_from_year(year + 1e-6)));
            assert!((before - after).abs() < 1.0, "{year}: {before} s then {after} s");
        }
        let now = days_from_year(2026.98);
        assert!(((tt_from_utc(now) - now) * 86_400.0 - 69.2).abs() < 1e-6);
    }

    #[test]
    fn sunlight_has_an_umbra_and_a_penumbra() {
        // Earth's shadow at the Moon's distance: the umbra reaches out to
        // about 4,600 km from its axis, the penumbra to about 8,200 km.
        let earth = DVec3::new(1.0, 0.0, 0.0);
        let behind = |side_km: f64| sunlight(earth + DVec3::new(384_400.0, side_km, 0.0) / AU_KM, earth, EARTH_RADIUS_KM / AU_KM);
        assert!(behind(0.0) < 1e-9 && behind(4_000.0) < 1e-9);
        let half = behind(6_400.0);
        assert!(half > 0.3 && half < 0.7, "{half}");
        assert!(behind(9_000.0) > 1.0 - 1e-9);
        // In front of Earth (a new moon) nothing is in the way.
        assert!(sunlight(earth - DVec3::new(384_400.0, 0.0, 0.0) / AU_KM, earth, EARTH_RADIUS_KM / AU_KM) > 1.0 - 1e-9);
    }

    #[test]
    fn galactic_rotation_is_orthonormal() {
        let v = DVec3::new(0.3, -0.5, 0.81).normalize();
        assert!((galactic_to_equatorial(equatorial_to_galactic(v)) - v).length() < 1e-8);
        // The galactic centre lies at RA 266.4°, Dec −28.9°.
        let gc = galactic_to_equatorial(DVec3::X);
        let ra = gc.y.atan2(gc.x).to_degrees().rem_euclid(360.0);
        let dec = gc.z.asin().to_degrees();
        assert!((ra - 266.4).abs() < 0.2 && (dec + 28.94).abs() < 0.2, "{ra} {dec}");
    }

    #[test]
    fn earth_rotation_puts_noon_on_greenwich_in_daylight() {
        // At 2000 Jan 1 12:00 UT the Sun is near Greenwich's meridian, so the
        // prime meridian should point roughly at the Sun (opposite Earth's
        // heliocentric position).
        let f = iau_frame(0.0, 90.0, 190.147, 360.985_623_5, 0.0);
        let sun_dir = ecl_to_render(-earth().position(0.0)).normalize();
        let along = f.x.dot(sun_dir);
        assert!(along > 0.9, "{along}");
    }
}
