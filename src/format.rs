//! Numbers and durations as the readouts show them.

use crate::astro;

pub fn fmt_num(x: f64, decimals: usize) -> String {
    let s = format!("{x:.decimals$}");
    let (int, frac) = s.split_once('.').map_or((s.as_str(), None), |(a, b)| (a, Some(b)));
    let (sign, digits) = int.strip_prefix('-').map_or(("", int), |d| ("-", d));
    let mut grouped = String::new();
    for (k, ch) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    match frac {
        Some(f) => format!("{sign}{grouped}.{f}"),
        None => format!("{sign}{grouped}"),
    }
}

pub fn fmt_au(au: f64) -> String {
    if au < 0.01 {
        return format!("{} km", fmt_num(au * astro::AU_KM, 0));
    }
    // Three decimals below 0.1 AU, two below 10, one below 100, none
    // beyond: about three significant figures, judged on the rounded value
    // so 9.997 AU reads "10.0 AU" rather than "10.00 AU". Parker Solar
    // Probe skims the Sun at 0.046 AU, which two decimals made "0.05 AU".
    let decimals = if (au * 1_000.0).round() < 100.0 {
        3
    } else if (au * 100.0).round() < 1_000.0 {
        2
    } else if (au * 10.0).round() < 1_000.0 {
        1
    } else {
        0
    };
    format!("{} AU", fmt_num(au, decimals))
}

/// A light-travel time, in the largest sensible units.
pub fn fmt_duration(seconds: f64) -> String {
    let s = seconds.max(0.0);
    if (s * 10.0).round() < 600.0 {
        return format!("{s:.1} s");
    }
    // Whole seconds from here on, rounded before the unit is chosen, so
    // 59.96 s reads "1 min 0 s" rather than "60.0 s".
    let r = s.round();
    let m = (r / 60.0).round();
    if r < 3_600.0 {
        format!("{} min {} s", (r / 60.0) as u64, (r % 60.0) as u64)
    } else if m < 1_440.0 * 2.0 {
        format!("{} h {} min", (m / 60.0) as u64, (m % 60.0) as u64)
    } else if r < 86_400.0 * 365.25 {
        format!("{} days", fmt_num(r / 86_400.0, 0))
    } else {
        format!("{} years", fmt_num(r / (86_400.0 * 365.25), 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(fmt_num(1234567.891, 1), "1,234,567.9");
        assert_eq!(fmt_num(-1234.0, 0), "-1,234");
        assert_eq!(fmt_duration(499.0), "8 min 19 s");
        assert_eq!(fmt_duration(86_000.0), "23 h 53 min");
        assert_eq!(fmt_au(5.2034), "5.20 AU");
        assert_eq!(fmt_au(170.6), "171 AU");
        // Values that round up into the next band take that band's precision.
        assert_eq!(fmt_au(9.994), "9.99 AU");
        assert_eq!(fmt_au(9.997), "10.0 AU");
        assert_eq!(fmt_au(99.97), "100 AU");
        // Under 0.1 AU a third decimal keeps the figures: Parker Solar
        // Probe's perihelion, and Webb's distance from Earth.
        assert_eq!(fmt_au(0.0459), "0.046 AU");
        assert_eq!(fmt_au(0.01004), "0.010 AU");
        assert_eq!(fmt_au(0.0995), "0.10 AU");
        assert_eq!(fmt_au(0.0099), "1,481,019 km");
        assert_eq!(fmt_duration(59.94), "59.9 s");
        assert_eq!(fmt_duration(59.96), "1 min 0 s");
        assert_eq!(fmt_duration(3_599.7), "1 h 0 min");
        assert_eq!(fmt_duration(172_790.0), "2 days");
    }
}
