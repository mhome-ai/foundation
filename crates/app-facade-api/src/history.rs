//! Read-only history windows. Storage and retention policies remain source-owned.

use chrono::DateTime;
use serde::{Deserialize, Serialize};

pub const BEHAVIOR_LIST: &str = "/app/behavior/history/list";

/// Explicit RFC3339 instants with UTC offsets; omitted bounds are unbounded.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryRangeInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_at: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HistoryRange {
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
}

impl HistoryRangeInput {
    pub fn resolve(&self) -> Result<HistoryRange, String> {
        let parse = |name: &str, value: &Option<String>| {
            value
                .as_ref()
                .map(|value| {
                    if value.split_once('.').is_some_and(|(_, fraction)| {
                        fraction.chars().take_while(char::is_ascii_digit).count() > 9
                    }) {
                        return Err(format!("{name} supports at most nanosecond precision"));
                    }
                    let time = DateTime::parse_from_rfc3339(value).map_err(|_| {
                        format!("{name} must be an RFC3339 timestamp with a UTC offset")
                    })?;
                    if time.timestamp() < 0 || time.timestamp_subsec_nanos() >= 1_000_000_000 {
                        return Err(format!(
                            "{name} must be a supported instant at or after the Unix epoch"
                        ));
                    }
                    Ok(time)
                })
                .transpose()
        };
        let start = parse("startAt", &self.start_at)?;
        let end = parse("endAt", &self.end_at)?;
        if start.zip(end).is_some_and(|(start, end)| start >= end) {
            return Err("startAt must be before endAt".into());
        }
        let ceil = |time: chrono::DateTime<chrono::FixedOffset>| {
            time.timestamp_millis()
                + i64::from(!time.timestamp_subsec_nanos().is_multiple_of(1_000_000))
        };
        Ok(HistoryRange {
            start_ms: start.map(ceil),
            end_ms: end.map(ceil),
        })
    }

    pub fn required(&self) -> Result<HistoryRange, String> {
        let range = self.resolve()?;
        if range.start_ms.is_none() || range.end_ms.is_none() {
            return Err("startAt and endAt are required".into());
        }
        Ok(range)
    }
}

impl HistoryRange {
    /// Inclusive start and exclusive end, without reducing timestamp precision.
    pub fn contains_ms(self, timestamp: i64) -> bool {
        self.start_ms.is_none_or(|start| timestamp >= start)
            && self.end_ms.is_none_or(|end| timestamp < end)
    }

    pub fn contains_sec(self, timestamp: i64) -> bool {
        timestamp
            .checked_mul(1000)
            .is_some_and(|ms| self.contains_ms(ms))
    }

    /// Lower/upper bounds for second-precision time keys; both round upward.
    pub fn second_bounds(self) -> (Option<i64>, Option<i64>) {
        let ceil = |ms: i64| ms / 1000 + i64::from(ms % 1000 != 0);
        (self.start_ms.map(ceil), self.end_ms.map(ceil))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_range_conformance() {
        let cases: serde_json::Value =
            serde_json::from_str(include_str!("../fixtures/history-ranges.json")).unwrap();
        for case in cases.as_array().unwrap() {
            let input: HistoryRangeInput = serde_json::from_value(case["input"].clone()).unwrap();
            let result = input.resolve();
            if case["error"] == true {
                assert!(result.is_err(), "{}", case["name"]);
            } else {
                let range = result.unwrap();
                assert_eq!(
                    serde_json::json!(range.start_ms),
                    case["start"],
                    "{}",
                    case["name"]
                );
                assert_eq!(
                    serde_json::json!(range.end_ms),
                    case["end"],
                    "{}",
                    case["name"]
                );
            }
        }
    }

    #[test]
    fn explicit_offsets_and_fractional_seconds_preserve_half_open_bounds() {
        let input = HistoryRangeInput {
            start_at: Some("2026-11-30T08:00:00.500+08:00".into()),
            end_at: Some("2026-11-30T00:00:02.001Z".into()),
        };
        let range = input.required().unwrap();
        let start = range.start_ms.unwrap();
        assert!(range.contains_ms(start));
        assert!(!range.contains_ms(start - 1));
        assert!(!range.contains_ms(range.end_ms.unwrap()));
        let (lo, hi) = range.second_bounds();
        assert!(!range.contains_sec(lo.unwrap() - 1));
        assert!(range.contains_sec(lo.unwrap()));
        assert!(range.contains_sec(hi.unwrap() - 1));
        assert!(!range.contains_sec(hi.unwrap()));
    }

    #[test]
    fn ranges_are_optional_but_behavior_queries_require_both_bounds() {
        assert!(HistoryRangeInput::default()
            .resolve()
            .unwrap()
            .contains_ms(0));
        assert!(HistoryRangeInput::default().required().is_err());
        for (start, end) in [
            ("2026-11-30T08:00:00", "2026-11-30T10:00:00Z"),
            ("bad", "2026-11-30T10:00:00Z"),
            ("1969-01-01T00:00:00Z", "2026-11-30T10:00:00Z"),
            ("2026-11-30T10:00:00Z", "2026-11-30T10:00:00Z"),
            ("2026-11-30T11:00:00Z", "2026-11-30T10:00:00Z"),
        ] {
            assert!(HistoryRangeInput {
                start_at: Some(start.into()),
                end_at: Some(end.into())
            }
            .resolve()
            .is_err());
        }
    }
}
