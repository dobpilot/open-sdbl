use crate::Failure;
use jiff::civil::Date;
use open_sdbl::{Keyword, Lexer, TokenKind, query::ParameterDate};
use open_sdbl_pgwire_client::request::{Explain, Input, Parameter, Scalar, valid_lists};
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

const MAX_DAYS: usize = 31;
const MAX_PLANS: usize = 48;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Partitioning {
    /// One compilable SDBL report or a prepared query_id. Use separate parameters for any fixed business period.
    pub(super) query: String,
    /// Fixed typed business inputs. Exclude both window parameters and any key probe bindings.
    #[serde(default)]
    #[schemars(length(max = 126))]
    parameters: Vec<Parameter>,
    /// First included calendar date, YYYY-MM-DD.
    start_date: String,
    /// First excluded calendar date, YYYY-MM-DD. Maximum range 31 days.
    end_exclusive: String,
    /// Name of the moving lower bound without &.
    start_parameter: String,
    /// Name of the moving upper bound without &.
    end_parameter: String,
    /// True for inclusive BETWEEN (last second), false for a strict upper bound (midnight).
    inclusive_end: bool,
    /// Distinct window widths from 1 to 31 days. Estimates every window, including the tail.
    #[serde(default = "weekly")]
    #[schemars(length(min = 1, max = 3))]
    window_days: Vec<usize>,
    /// Optional scalar key in an existing switchable equality filter.
    #[serde(default)]
    key_parameter: String,
    /// Boolean enabling the key filter only for probes (false for the full range and windows).
    #[serde(default)]
    key_enabled_parameter: String,
    /// Optional independent full-period probes in input order. Coverage is not assumed.
    #[serde(default)]
    #[schemars(with = "Vec<Scalar>", length(max = 8))]
    key_samples: Vec<Input>,
}

fn weekly() -> Vec<usize> {
    vec![7]
}

fn date(text: &str) -> Result<Date, Failure> {
    text.parse::<Date>()
        .ok()
        .filter(|date| date.year() > 0 && date.to_string() == text)
        .ok_or_else(|| Failure::new("invalid_partition_date"))
}

fn date_value(date: Date, last_second: bool) -> Input {
    let (hour, minute, second) = if last_second { (23, 59, 59) } else { (0, 0, 0) };
    Input::Date {
        year: date.year() as u16,
        month: date.month() as u8,
        day: date.day() as u8,
        hour,
        minute,
        second,
    }
}

fn valid(value: &Input) -> bool {
    match value {
        Input::Date {
            year,
            month,
            day,
            hour,
            minute,
            second,
        } => ParameterDate::new(*year, *month, *day, *hour, *minute, *second).is_ok(),
        Input::Number { scale, .. } => *scale <= 38,
        Input::Uuid { value } => value.parse::<open_sdbl::metadata::Guid>().is_ok(),
        Input::Reference { object, hex } => {
            !object.is_empty() && hex.len() == 32 && hex.bytes().all(|c| c.is_ascii_hexdigit())
        }
        Input::List { items } => items.iter().all(|i| valid(&i.clone().into())),
        _ => true,
    }
}

pub(super) struct Schedule {
    args: Partitioning,
    // Midnight boundaries including the final exclusive endpoint.
    dates: Vec<Date>,
    pub temporal: Vec<serde_json::Value>,
    pub risks: BTreeSet<&'static str>,
}

impl Partitioning {
    pub(super) fn schedule(self) -> Result<Schedule, Failure> {
        if self.query.len() > 64 * 1024 {
            return Err(Failure::new("report_too_large"));
        }
        let start = date(&self.start_date)?;
        let end = date(&self.end_exclusive)?;
        let mut dates = vec![start];
        let mut day = start;
        while day < end && dates.len() <= MAX_DAYS {
            day = day
                .tomorrow()
                .map_err(|_| Failure::new("invalid_partition_date"))?;
            dates.push(day);
        }
        let days = dates.len() - 1;
        if day != end
            || days == 0
            || !(1..=3).contains(&self.window_days.len())
            || self.window_days.iter().any(|d| !(1..=MAX_DAYS).contains(d))
            || self.window_days.iter().collect::<BTreeSet<_>>().len() != self.window_days.len()
        {
            return Err(Failure::new("invalid_partition_range"));
        }
        let probes = self.key_samples.len();
        if probes > 8
            || 1 + probes
                + self
                    .window_days
                    .iter()
                    .map(|d| days.div_ceil(*d))
                    .sum::<usize>()
                > MAX_PLANS
        {
            return Err(Failure::new("partition_plan_limit"));
        }
        let mut bindings = BTreeSet::new();
        let mut bind = |name: &str| {
            if name.is_empty() || name.starts_with('&') || !bindings.insert(name.to_lowercase()) {
                return Err(Failure::new("invalid_partition_bindings"));
            }
            Ok(())
        };
        bind(&self.start_parameter)?;
        bind(&self.end_parameter)?;
        if !valid_lists(&self.parameters) {
            return Err(Failure::new("invalid_parameter"));
        }
        for p in &self.parameters {
            bind(&p.name)?;
            if !valid(&p.value) {
                return Err(Failure::new("invalid_parameter"));
            }
        }
        if let Some(first) = self.key_samples.first() {
            bind(&self.key_parameter)?;
            bind(&self.key_enabled_parameter)?;
            for v in &self.key_samples {
                if matches!(v, Input::Null | Input::List { .. })
                    || !valid(v)
                    || std::mem::discriminant(first) != std::mem::discriminant(v)
                {
                    return Err(Failure::new("invalid_key_sample"));
                }
            }
        } else if !self.key_parameter.is_empty() || !self.key_enabled_parameter.is_empty() {
            return Err(Failure::new("invalid_partition_bindings"));
        }
        let mut risks = self.inspect(&bindings)?;
        let temporal = super::temporal::analyze(
            &self.query,
            &self.start_parameter,
            &self.end_parameter,
            &mut risks,
        );
        Ok(Schedule {
            args: self,
            dates,
            risks,
            temporal,
        })
    }

    fn inspect(&self, bindings: &BTreeSet<String>) -> Result<BTreeSet<&'static str>, Failure> {
        let mut risks = BTreeSet::new();
        let mut counts = BTreeMap::<String, usize>::new();
        let mut previous = "";
        let mut previous_kind = TokenKind::Comment;
        let end = self.end_parameter.to_lowercase();
        for token in Lexer::new(&self.query) {
            let t = token.map_err(|_| Failure::new("partition_requires_compilable_sdbl"))?;
            let risk = match t.kind {
                TokenKind::Comment => continue,
                TokenKind::Parameter => {
                    let name = t.lexeme[1..].to_lowercase();
                    if name == end
                        && (matches!((previous, self.inclusive_end), ("<", true) | ("<=", false))
                            || (!self.inclusive_end
                                && previous_kind == TokenKind::Keyword(Keyword::And)))
                    {
                        risks.insert("check_end_boundary");
                    }
                    *counts.entry(name).or_default() += 1;
                    None
                }
                TokenKind::Keyword(Keyword::Join) => Some("check_join_multiplicity"),
                TokenKind::Keyword(Keyword::Turnovers) => Some("check_virtual_table_boundaries"),
                TokenKind::Keyword(Keyword::Top) => Some("global_limit"),
                TokenKind::Keyword(Keyword::Union) => Some("check_union_branches"),
                TokenKind::Keyword(
                    Keyword::BalanceAndTurnovers
                    | Keyword::Avg
                    | Keyword::Balance
                    | Keyword::SliceLast
                    | Keyword::SliceFirst
                    | Keyword::Distinct,
                ) => Some("non_additive_results"),
                TokenKind::Keyword(
                    Keyword::Group
                    | Keyword::Sum
                    | Keyword::Count
                    | Keyword::Having
                    | Keyword::Totals,
                ) => Some("regroup_across_windows"),
                _ => None,
            };
            if let Some(risk) = risk {
                risks.insert(risk);
            }
            previous = t.lexeme;
            previous_kind = t.kind;
        }
        if bindings.len() > 128 || bindings.iter().ne(counts.keys()) {
            return Err(Failure::new("invalid_partition_bindings"));
        }
        if counts[&self.start_parameter.to_lowercase()] > 1 || counts[&end] > 1 {
            risks.insert("shared_window_parameters");
        }
        if !self.key_samples.is_empty() {
            risks.insert("key_coverage_unverified");
        }
        Ok(risks)
    }
}

impl Schedule {
    pub fn days(&self) -> usize {
        self.dates.len() - 1
    }
    pub fn widths(&self) -> &[usize] {
        &self.args.window_days
    }
    pub fn probes(&self) -> usize {
        self.args.key_samples.len()
    }

    pub fn explain(&self, start: usize, end: usize, key: Option<usize>) -> Explain {
        let args = &self.args;
        let mut parameters = args.parameters.clone();
        let mut set = |name: &str, value| {
            parameters.push(Parameter {
                name: name.into(),
                value,
            })
        };
        set(&args.start_parameter, date_value(self.dates[start], false));
        set(
            &args.end_parameter,
            date_value(
                self.dates[end - usize::from(args.inclusive_end)],
                args.inclusive_end,
            ),
        );
        if self.probes() > 0 {
            set(
                &args.key_enabled_parameter,
                Input::Boolean {
                    value: key.is_some(),
                },
            );
            set(
                &args.key_parameter,
                args.key_samples[key.unwrap_or(0)].clone(),
            );
        }
        Explain {
            query: args.query.clone(),
            parameters,
            native_plan: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn base() -> Value {
        json!({
            "query":"ВЫБРАТЬ Д.Период ИЗ Документ.Движения Д ГДЕ Д.Период МЕЖДУ &С И &До",
            "start_date":"2024-02-01","end_exclusive":"2024-03-02",
            "start_parameter":"С","end_parameter":"До","inclusive_end":true
        })
    }

    fn schedule(input: Value) -> Result<Schedule, Failure> {
        serde_json::from_value::<Partitioning>(input)
            .unwrap()
            .schedule()
    }

    #[test]
    fn date_samples_share_one_type_and_keep_local_times() {
        let mut input = base();
        input["query"] =
            json!("SELECT D FROM T WHERE D BETWEEN &С AND &До AND (NOT &UseKey OR D = &Key)");
        input["key_parameter"] = json!("Key");
        input["key_enabled_parameter"] = json!("UseKey");
        input["key_samples"] = json!([
            {"type":"date","value":"2024-02-29T18:35:12"},
            {"type":"date","year":2024,"month":2,"day":29,"hour":18,"minute":35,"second":12}
        ]);
        let s = schedule(input).unwrap();
        let sample = |i| json!(s.explain(0, 30, Some(i)).parameters.last().unwrap().value);
        assert_eq!(sample(0), sample(1));
        assert_eq!(sample(0)["hour"], 18);
    }

    #[test]
    fn november_batch() {
        let mut v = base();
        v["query"] = json!(
            "SELECT D INTO Temp FROM Movements WHERE D BETWEEN &С AND &До AND DayKey >= &Fixed AND Kind IN (&Kinds); SELECT D FROM Temp"
        );
        v["start_date"] = json!("2026-11-01");
        v["end_exclusive"] = json!("2026-12-01");
        v["window_days"] = json!([1, 7]);
        assert!(schedule(v.clone()).is_err());
        v["parameters"] = json!([{"name":"Fixed","value":{"type":"date","value":"2026-11-01"}},{"name":"Kinds","value":{"type":"list","items":[{"type":"number","unscaled":1},{"type":"number","unscaled":2}]}}]);
        let s = schedule(v).unwrap();
        let base = s.explain(0, 30, None);
        let mut plans = 1;
        for &width in s.widths() {
            for start in (0..s.days()).step_by(width) {
                let part = s.explain(start, (start + width).min(s.days()), None);
                assert_eq!(part.query, base.query);
                assert_eq!(json!(part.parameters[1]), json!(base.parameters[1]));
                assert_eq!(json!(part.parameters[0]), json!(base.parameters[0]));
                plans += 1;
            }
        }
        assert_eq!(plans, 36);
    }

    #[test]
    fn leap_day_and_partial_week() {
        let s = schedule(base()).unwrap();
        assert_eq!(s.days(), 30);
        assert_eq!(s.widths(), [7]);
        let last = s.explain(28, 30, None);
        assert!(matches!(
            last.parameters[0].value,
            Input::Date {
                month: 2,
                day: 29,
                hour: 0,
                ..
            }
        ));
        assert!(matches!(
            last.parameters[1].value,
            Input::Date {
                month: 3,
                day: 1,
                hour: 23,
                minute: 59,
                second: 59,
                ..
            }
        ));
        let mut v = base();
        v["inclusive_end"] = json!(false);
        v["query"] = json!("SELECT D FROM T WHERE D >= &С AND D < &До");
        let s = schedule(v).unwrap();
        let first = s.explain(0, 7, None);
        let second = s.explain(7, 14, None);
        assert_eq!(
            json!(first.parameters[1].value),
            json!(second.parameters[0].value)
        );
    }

    #[test]
    fn shared_dates_and_lexical_noise() {
        let mut v = base();
        v["query"] = json!(
            "SELECT A.D FROM A JOIN B ON A.K=B.K AND B.D BETWEEN &С AND &До WHERE A.D BETWEEN &с AND &до"
        );
        assert!(
            schedule(v.clone())
                .unwrap()
                .risks
                .contains("cross_window_match_loss")
        );
        v["query"] = json!("SELECT \"&С JOIN\" FROM T WHERE D BETWEEN &С AND &До // &До");
        assert!(schedule(v).unwrap().risks.is_empty());
    }

    #[test]
    fn reject_bad_or_excessive_plans() {
        for (k, v) in [
            ("start_date", json!("2023-02-29")),
            ("start_date", json!("2024-02-01T10:00")),
            ("end_exclusive", json!("2024-02-01")),
            ("end_exclusive", json!("2024-03-04")),
            ("window_days", json!([1, 2, 3])),
            ("window_days", json!([7, 7])),
            ("window_days", json!([0])),
            ("key_samples", json!([null])),
            ("end_parameter", json!("с")),
            ("start_parameter", json!("unused")),
            ("parameters", json!([{"name":"с","value":{"type":"null"}}])),
        ] {
            let mut input = base();
            input[k] = v;
            if let Ok(args) = serde_json::from_value::<Partitioning>(input) {
                assert!(args.schedule().is_err(), "{k}");
            }
        }
    }

    #[test]
    fn key_probe_keeps_business_inputs_and_does_not_change_query() {
        let mut v = base();
        v["query"] = json!(
            "SELECT K FROM T WHERE D BETWEEN &С AND &До AND F = &Fixed AND (NOT &UseKey OR K=&Key)"
        );
        v["parameters"] = json!([{"name":"Fixed","value":{"type":"string","value":"constant"}}]);
        v["key_parameter"] = json!("Key");
        v["key_enabled_parameter"] = json!("UseKey");
        v["key_samples"] = json!([{"type":"number","unscaled":4},{"type":"number","unscaled":9}]);
        let s = schedule(v).unwrap();
        let base = s.explain(0, 30, None);
        let probe = s.explain(0, 30, Some(1));
        assert_eq!(probe.query, base.query);
        assert_eq!(json!(base.parameters[..3]), json!(probe.parameters[..3]));
        assert_eq!(json!(base.parameters[3].value)["value"], false);
        assert_eq!(json!(probe.parameters[3].value)["value"], true);
        assert_eq!(json!(probe.parameters[4].value)["unscaled"], 9);
    }
}
