//! Ordering of decimal statistic values without rounding through a binary float.
use std::cmp::Ordering;

/// Significant digits and decimal-point position of a nonzero magnitude.
#[derive(PartialEq, Eq)]
pub(super) struct Decimal {
    sign: i8,
    point: i64,
    digits: String,
}

impl Decimal {
    /// Read signed integer, fractional, and scientific storage representations.
    pub(super) fn parse(text: &str) -> Option<Self> {
        // Separate the sign and exponent from the decimal significand.
        let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
        let (mantissa, exponent) = match unsigned.split_once(['e', 'E']) {
            Some((mantissa, exponent)) => (mantissa, exponent.parse::<i64>().ok()?),
            None => (unsigned, 0),
        };
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        if whole.is_empty() && fraction.is_empty()
            || !whole
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return None;
        }

        // Align the decimal point with the first nonzero digit, including for subunit values.
        let digits = format!("{whole}{fraction}");
        let significant = digits.trim_start_matches('0');
        if significant.is_empty() {
            return Some(Self {
                sign: 0,
                point: 0,
                digits: String::new(),
            });
        }
        let leading = i64::try_from(digits.len() - significant.len()).ok()?;
        let point = i64::try_from(whole.len())
            .ok()?
            .checked_sub(leading)?
            .checked_add(exponent)?;

        // Remove insignificant trailing zeros so equal values share a representation.
        Some(Self {
            sign: if text.starts_with('-') { -1 } else { 1 },
            point,
            digits: significant.trim_end_matches('0').to_owned(),
        })
    }
}

impl Ord for Decimal {
    /// Compare the signs and reverse the magnitude ordering for negative values.
    fn cmp(&self, other: &Self) -> Ordering {
        let magnitude = (self.point, &self.digits).cmp(&(other.point, &other.digits));
        self.sign.cmp(&other.sign).then(if self.sign < 0 {
            magnitude.reverse()
        } else {
            magnitude
        })
    }
}

impl PartialOrd for Decimal {
    /// Parsed decimals have a total order.
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Compare by sign, then magnitude, reversing the magnitude ordering for negatives.
pub(super) fn compare(left: &str, right: &str) -> Option<Ordering> {
    // Decimal positions allow comparison even when exponents differ by thousands.
    Some(Decimal::parse(left)?.cmp(&Decimal::parse(right)?))
}
