//! Inclusive point masses and uniform interpolation inside residual histogram buckets.
use super::{ColumnFacts, ValueOrder, decimal, equality_fraction};
use open_sdbl::query::ParameterDate;
use std::cmp::Ordering;

/// Map validated calendar values to a common time axis without a timezone conversion.
fn seconds(text: &str) -> Option<f64> {
    let s = text.trim();
    if !s.is_ascii() {
        return None;
    }
    let (date, time) = s.split_once([' ', 'T']).unwrap_or((s, "00:00:00"));
    let (year, month, day) = match date.len() {
        8 => (&date[..4], &date[4..6], &date[6..]),
        10 if &date[4..5] == "-" && &date[7..8] == "-" => (&date[..4], &date[5..7], &date[8..]),
        _ => return None,
    };
    let (year, month, day) = (
        year.parse::<u16>().ok()?,
        month.parse::<u8>().ok()?,
        day.parse::<u8>().ok()?,
    );
    let mut parts = time.split(':');
    let hour = parts.next()?.parse::<u8>().ok()?;
    let minute = parts.next()?.parse::<u8>().ok()?;
    let second = parts.next()?.parse::<f64>().ok()?;
    if parts.next().is_some() || !(0. ..60.).contains(&second) {
        return None;
    }
    ParameterDate::new(year, month, day, hour, minute, second as u8).ok()?;
    let y = i32::from(year) - 1;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = 365 * y + y / 4 - y / 100
        + y / 400
        + [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][usize::from(month - 1)]
        + i32::from(month > 2 && leap)
        + i32::from(day)
        - 1;
    Some(f64::from(days) * 86400. + f64::from(hour) * 3600. + f64::from(minute) * 60. + second)
}

/// Count inclusive calendar buckets only for validated, ordered endpoints.
pub(crate) fn months([lo, hi]: &[String; 2]) -> Option<f64> {
    let month = |s: &str| {
        let s = s.trim();
        let start = if s.as_bytes().get(4) == Some(&b'-') {
            5
        } else {
            4
        };
        Some(s.get(..4)?.parse::<i32>().ok()? * 12 + s.get(start..start + 2)?.parse::<i32>().ok()?)
    };
    if seconds(lo)? > seconds(hi)? {
        return Some(0.);
    }
    Some(f64::from(month(hi)? - month(lo)? + 1))
}

fn cmp(order: ValueOrder, a: &str, b: &str) -> Option<Ordering> {
    match order {
        ValueOrder::Number => decimal::compare(a, b),
        ValueOrder::Date => seconds(a)?.partial_cmp(&seconds(b)?),
        _ => None,
    }
}

/// Compare exact numeric endpoints first. Refuse interpolation when floating-point
/// conversion would collapse an interior value onto a bucket boundary.
fn position(order: ValueOrder, a: &str, b: &str, x: &str) -> Option<f64> {
    if !cmp(order, x, a)?.is_gt() {
        return Some(0.);
    }
    if !cmp(order, x, b)?.is_lt() {
        return Some(1.);
    }
    let coordinate = |s: &str| match order {
        ValueOrder::Number => s.parse::<f64>().ok(),
        ValueOrder::Date => seconds(s),
        _ => None,
    };
    let (a, b, x) = (coordinate(a)?, coordinate(b)?, coordinate(x)?);
    let t = (x - a) / (b - a);
    (t > 0. && t < 1.).then_some(t)
}

pub(super) fn fraction(col: &ColumnFacts, [lo, hi]: &[String; 2]) -> Option<f64> {
    let order = col.ordering?;
    let comparison = cmp(order, lo, hi)?;
    if comparison.is_gt() {
        return Some(0.);
    }
    let mass = 1. - col.null_fraction.unwrap_or(0.);
    if !(0. ..=1.).contains(&mass) {
        return None;
    }
    let mut residual = mass;
    let mut matched = 0.;
    let mut point = false;
    for (v, f) in &col.frequent {
        if !(0. ..=1.).contains(f) {
            return None;
        }
        residual -= f;
        if !cmp(order, v, lo)?.is_lt() && !cmp(order, v, hi)?.is_gt() {
            matched += f;
            point = true;
        }
    }
    const EPS: f64 = 1e-6;
    if residual < -EPS {
        return None;
    }
    if residual <= EPS {
        return Some(matched.min(mass));
    }
    if comparison.is_eq() {
        return if point {
            Some(matched)
        } else {
            equality_fraction(col, lo).map(|(p, _)| p.min(mass))
        };
    }
    let (first, start) = col.histogram.first()?;
    if !(0. ..=residual + EPS).contains(start) {
        return None;
    }
    // Some providers omit the lower endpoint of the first histogram step.
    if *start > 0. && cmp(order, lo, first)?.is_lt() {
        return None;
    }
    for window in col.histogram.windows(2) {
        let [(a, prev), (b, next)] = window else {
            unreachable!()
        };
        if !(*prev..=residual + EPS).contains(next) || cmp(order, a, b)?.is_gt() {
            return None;
        }
        let delta = next - prev;
        if delta == 0. {
            continue;
        }
        if cmp(order, a, b)?.is_eq() {
            if !cmp(order, a, lo)?.is_lt() && !cmp(order, a, hi)?.is_gt() {
                matched += delta;
            }
        } else {
            matched += delta * (position(order, a, b, hi)? - position(order, a, b, lo)?);
        }
    }
    ((col.histogram.last()?.1 - residual).abs() <= EPS).then(|| matched.clamp(0., mass))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inclusive_points_and_residual_buckets() {
        let mut col = ColumnFacts {
            ordering: Some(ValueOrder::Number),
            null_fraction: Some(0.1),
            frequent: vec![("5.0".into(), 0.2), ("15".into(), 0.1)],
            histogram: vec![("0".into(), 0.), ("10".into(), 0.4), ("20".into(), 0.6)],
            ..Default::default()
        };
        let estimate = |c: &ColumnFacts, a: &str, b: &str| fraction(c, &[a.into(), b.into()]);
        assert!((estimate(&col, "5", "15").unwrap() - 0.6).abs() < 1e-10);
        assert_eq!(estimate(&col, "5", "5"), Some(0.2));
        assert_eq!(estimate(&col, "15", "5"), Some(0.));
        assert_eq!(estimate(&col, "30", "40"), Some(0.));
        col.histogram[1].1 = 0.7;
        assert_eq!(estimate(&col, "5", "15"), None);
        col.histogram.clear();
        assert_eq!(estimate(&col, "5", "15"), None);
    }

    #[test]
    fn dates_interpolate_across_leap_day_and_match_iso_points() {
        let col = ColumnFacts {
            ordering: Some(ValueOrder::Date),
            frequent: vec![("2024-02-29T00:00:00".into(), 0.2)],
            histogram: vec![
                ("2024-02-28".into(), 0.),
                ("2024-03-01 00:00:00".into(), 0.8),
            ],
            ..Default::default()
        };
        let range = |a: &str, b: &str| fraction(&col, &[a.into(), b.into()]);
        assert!((range("20240229", "2024-02-29 12:00:00").unwrap() - 0.4).abs() < 1e-10);
        assert_eq!(range("20240229", "20240229"), Some(0.2));
        assert_eq!(range("20230229", "20240229"), None);
    }
}
