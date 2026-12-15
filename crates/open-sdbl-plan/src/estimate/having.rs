//! HAVING models use the two populations on either side of aggregation.
use super::{Context, EstimateBasis, StageEstimate};
use crate::{ValueOrder, selectivity::equality_fraction};
use open_sdbl::query::analysis::{AggregateFactor, AggregateTest, StagePredicate};
use std::collections::BTreeMap;

type Key<'a> = (usize, &'a [String]);

struct Product<'a> {
    // The same physical factor can appear in both sums or more than once.
    nonzero: BTreeMap<Key<'a>, f64>,
    nonnull: f64,
}

impl Product<'_> {
    fn probability(&self) -> f64 {
        self.nonzero.values().product()
    }

    fn union(&self, other: &Self) -> f64 {
        // Factor shared inputs out of P(A or B), especially the coefficient.
        let mut common = 1.;
        let mut left = 1.;
        let mut right = 1.;
        for (key, p) in &self.nonzero {
            if other.nonzero.contains_key(key) {
                common *= p;
            } else {
                left *= p;
            }
        }
        for (key, p) in &other.nonzero {
            if !self.nonzero.contains_key(key) {
                right *= p;
            }
        }
        (common * (left + (1. - left) * right)).clamp(0., 1.)
    }
}

// Stable even for rare events and very large groups.
fn any(p: f64, n: f64) -> f64 {
    if n == 0. || p == 0. {
        0.
    } else {
        -((-p).ln_1p() * n).exp_m1()
    }
}

impl Context<'_> {
    fn product<'a>(&self, factors: &'a [AggregateFactor]) -> Option<Product<'a>> {
        if factors.is_empty() {
            return None;
        }
        let mut nonzero = BTreeMap::new();
        let mut required = BTreeMap::new();
        for factor in factors {
            let f = &factor.field;
            let col = self.column(f)?;
            if !matches!(col.ordering, Some(ValueOrder::Number)) {
                return None;
            }
            let key = (f.occurrence, f.columns.as_slice());
            let null = col.null_fraction.or(col.not_null.then_some(0.))?;
            if !(0. ..=1.).contains(&null) {
                return None;
            }
            let mass = 1. - null;
            let zero = if mass == 0. {
                0.
            } else {
                equality_fraction(col, "0")?.0
            };
            if !(0. ..=mass + 1e-8).contains(&zero) {
                return None;
            }
            nonzero.insert(key, (mass - zero).max(0.));
            if !factor.null_as_zero {
                required.insert(key, mass);
            }
        }
        Some(Product {
            nonzero,
            nonnull: required.values().product(),
        })
    }

    pub(super) fn having_estimate(
        &self,
        predicate: &StagePredicate,
        scalar: bool,
        input: Option<f64>,
        groups: Option<f64>,
        lines: &mut Vec<String>,
    ) -> Option<StageEstimate> {
        use StagePredicate::{AggregateZero, And, Or};
        let size = if scalar {
            input
        } else {
            input
                .zip(groups)
                .and_then(|(n, g)| (g > 0.).then(|| (n / g).max(1.)))
        };
        let empty = groups == Some(0.) || input == Some(0.);
        let (first, second) = match predicate {
            And(a, b) | Or(a, b)
                if [a, b].iter().all(|p| {
                    matches!(
                        p.as_ref(),
                        AggregateZero {
                            test: AggregateTest::Product(_),
                            nonzero: true,
                            ..
                        }
                    )
                }) =>
            {
                (a.as_ref(), Some(b.as_ref()))
            }
            AggregateZero { .. } => (predicate, None),
            _ => return None,
        };
        let mut basis = EstimateBasis::AggregateZero;
        let mut products = Vec::new();
        let mut fraction = None;
        for (i, term) in std::iter::once(first).chain(second).enumerate() {
            let AggregateZero {
                label,
                test,
                nonzero,
            } = term
            else {
                return None;
            };
            let prefix = if i == 0 {
                "Condition"
            } else if matches!(predicate, Or(..)) {
                "OR"
            } else {
                "AND"
            };
            let mut reason = "insufficient numeric statistics".to_owned();
            let pass = match test {
                AggregateTest::CountAll => {
                    basis = EstimateBasis::CountZero;
                    reason = "unknown input size".into();
                    let populated = if scalar {
                        input.map(|n| n > 0.)
                    } else {
                        Some(true)
                    };
                    populated.map(|v| f64::from(v == *nonzero))
                }
                AggregateTest::Product(_) if empty => Some(0.),
                AggregateTest::Product(factors) => {
                    let product = self.product(factors);
                    let pass = product.as_ref().and_then(|p| {
                        let prob = p.probability();
                        reason = format!("row nonzero {:.4}%, unknown group size", 100. * prob);
                        let n = size?;
                        let hit = any(prob, n);
                        // SUM/AVG of all NULLs fails both strict comparisons.
                        Some(if *nonzero {
                            hit
                        } else {
                            (any(p.nonnull, n) - hit).max(0.)
                        })
                    });
                    if let Some(p) = product {
                        products.push(p);
                    }
                    pass
                }
            };
            let status = pass.map_or(reason, |s| format!("group selectivity {:.4}%", 100. * s));
            lines.push(format!("  {prefix} {label} ({status})"));
            fraction = pass;
        }
        if second.is_some() && !empty {
            fraction = match (products.as_slice(), size) {
                ([a, b], Some(n)) => {
                    let union = any(a.union(b), n);
                    Some(if matches!(predicate, Or(..)) {
                        union
                    } else {
                        (any(a.probability(), n) + any(b.probability(), n) - union).clamp(0., 1.)
                    })
                }
                _ => None,
            };
        }
        // Under the no-cancellation model an additional row cannot remove a hit.
        // Show a conditional lower bound, never a point estimate, for unknown sizes.
        if !scalar
            && size.is_none()
            && !empty
            && matches!(first, AggregateZero { nonzero: true, .. })
        {
            let lower = match products.as_slice() {
                [a] if second.is_none() => Some(a.probability()),
                [a, b] if matches!(predicate, Or(..)) => Some(a.union(b)),
                [a, b] => Some((a.probability() + b.probability() - a.union(b)).clamp(0., 1.)),
                _ => None,
            };
            if let Some(p) = lower {
                lines.push(format!(
                    "  HAVING selectivity >= {:.4}% (model bound for nonempty groups)",
                    (p * 1_000_000.).floor() / 10_000.
                ));
            }
        }
        if let Some(p) = fraction {
            lines.push(format!("  HAVING selectivity {:.4}%", 100. * p));
        }
        let rows =
            if groups == Some(0.) || (basis == EstimateBasis::CountZero && fraction == Some(0.)) {
                Some(0.)
            } else {
                groups.zip(fraction).map(|(g, p)| g * p)
            };
        Some(StageEstimate::new(rows, basis))
    }
}
