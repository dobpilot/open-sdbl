//! Numeric point frequencies shared by selection and join estimates.
use crate::{ColumnFacts, EstimateBasis, ValueOrder, decimal::Decimal};
use std::collections::BTreeMap;

/// Observed non-null key frequencies after merging equivalent decimal spellings.
pub(super) struct NumericFrequencies {
    points: BTreeMap<Decimal, f64>,
    complete: bool,
    residual_mass: f64,
}

impl NumericFrequencies {
    /// Validate the observed mass and use the distinct count to check completeness.
    pub(super) fn read(column: &ColumnFacts) -> Option<Self> {
        // Use the canonical decimal key for all spellings of a measured value.
        if !matches!(column.ordering, Some(ValueOrder::Number)) {
            return None;
        }
        let mut points = BTreeMap::new();
        for (value, fraction) in &column.frequent {
            if !(0. ..=1.).contains(fraction) {
                return None;
            }
            if *fraction > 0. {
                *points.entry(Decimal::parse(value)?).or_default() += fraction;
            }
        }

        // Allow catalog rounding when the reported distinct count agrees with the point list.
        let nulls = column.null_fraction.unwrap_or(0.);
        let sum: f64 = points.values().sum();
        let remaining = 1. - nulls - sum;
        let tolerance = match column.distinct {
            Some(n) if n == points.len() as f64 => 1e-6,
            _ => 8. * f64::EPSILON,
        };
        if !(0. ..=1.).contains(&nulls) || remaining < -tolerance {
            return None;
        }
        let complete = remaining.abs() <= tolerance
            && column.distinct.is_none_or(|n| n == points.len() as f64);
        if complete {
            for fraction in points.values_mut() {
                *fraction *= (1. - nulls) / sum;
            }
        }
        Some(Self {
            points,
            complete,
            residual_mass: remaining.max(0.),
        })
    }

    /// Look up a numeric key or estimate its share of a consistent residual population.
    pub(super) fn estimate(
        &self,
        key: &Decimal,
        distinct: Option<f64>,
    ) -> Option<(f64, EstimateBasis)> {
        // The observed mass includes a known zero only for an exhaustive list.
        if let Some(&fraction) = self.points.get(key) {
            return Some((fraction, EstimateBasis::Frequency));
        }
        if self.complete {
            return Some((0., EstimateBasis::Frequency));
        }

        // Assign residual mass only when the catalog leaves distinct values to receive it.
        let keys = distinct? - self.points.len() as f64;
        (keys.is_finite() && keys > 0. && self.residual_mass > 0.)
            .then(|| (self.residual_mass / keys.max(1.), EstimateBasis::Uniform))
    }

    /// Return all non-null key frequencies only when they describe the whole population.
    pub(super) fn into_complete(self) -> Option<BTreeMap<Decimal, f64>> {
        self.complete.then_some(self.points)
    }
}
