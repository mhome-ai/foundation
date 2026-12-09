//! Essential-only rendering of declared timestamp paths and explicitly tagged runtime primitives.
//! Full DTOs never pass through this module; ordinary business values remain untouched.
use chrono::{DateTime, Utc};
use serde_json::Value;
use std::sync::LazyLock;
static PATHS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../manifest/presentation-times.v1.json"))
        .expect("timestamp manifest")
});
pub fn requires_timezone(target: &str) -> bool {
    PATHS.get(target).is_some()
}
/// Typed values can occur in provider-defined business objects on any Facade.
pub fn requires_timezone_for(target: &str, data: &Value) -> bool {
    requires_timezone(target) || contains_timestamp(data)
}
fn contains_timestamp(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(contains_timestamp),
        Value::Object(fields) => {
            fields.get("_type").and_then(Value::as_str) == Some("Timestamp")
                || fields.values().any(contains_timestamp)
        }
        _ => false,
    }
}
/// Use the Home IANA zone, falling back to UTC for missing or invalid configuration.
pub fn timezone(name: &str) -> chrono_tz::Tz {
    let area = name.split('/').next().unwrap_or("");
    if matches!(name, "UTC" | "GMT")
        || matches!(
            area,
            "Africa"
                | "America"
                | "Antarctica"
                | "Arctic"
                | "Asia"
                | "Atlantic"
                | "Australia"
                | "Europe"
                | "Indian"
                | "Pacific"
                | "Etc"
        )
    {
        name.parse().unwrap_or(chrono_tz::UTC)
    } else {
        chrono_tz::UTC
    }
}
pub fn format_millis(value: i64, home_timezone: &str) -> Option<String> {
    let zone = timezone(home_timezone);
    DateTime::<Utc>::from_timestamp_millis(value).map(|instant| {
        format!(
            "{} ({zone})",
            instant
                .with_timezone(&zone)
                .format(if value.rem_euclid(1000) == 0 {
                    "%Y-%m-%d %H:%M:%S %:z"
                } else {
                    "%Y-%m-%d %H:%M:%S%.3f %:z"
                })
        )
    })
}
pub fn localize(target: &str, data: &mut Value, home_timezone: &str) {
    if let Some(units) = PATHS.get(target).and_then(Value::as_object) {
        for (unit, paths) in units {
            if unit == "typedMs" {
                continue;
            }
            for path in paths.as_array().expect("timestamp paths") {
                visit(
                    data,
                    &path
                        .as_str()
                        .expect("timestamp path")
                        .split('.')
                        .collect::<Vec<_>>(),
                    if unit.ends_with("Sec") || unit == "sec" {
                        1000
                    } else {
                        1
                    },
                    unit.starts_with("unix"),
                    unit.starts_with("decimal"),
                    home_timezone,
                );
            }
        }
    }
    localize_typed(data, home_timezone);
}
fn visit(
    value: &mut Value,
    path: &[&str],
    multiplier: i64,
    allow_epoch: bool,
    decimal: bool,
    zone: &str,
) {
    let Some((key, remaining)) = path.split_first() else {
        if let Some(timestamp) = value
            .as_i64()
            .or_else(|| {
                decimal
                    .then(|| value.as_str()?.parse::<i64>().ok())
                    .flatten()
            })
            .filter(|v| allow_epoch || *v > 0)
            .and_then(|v| v.checked_mul(multiplier))
            .and_then(|v| format_millis(v, zone))
        {
            *value = Value::String(timestamp);
        }
        return;
    };
    if *key == "*" {
        match value {
            Value::Array(items) => {
                for item in items {
                    visit(item, remaining, multiplier, allow_epoch, decimal, zone);
                }
            }
            Value::Object(items) => {
                for item in items.values_mut() {
                    visit(item, remaining, multiplier, allow_epoch, decimal, zone);
                }
            }
            _ => {}
        }
    } else if let Some(item) = value.get_mut(*key) {
        visit(item, remaining, multiplier, allow_epoch, decimal, zone);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn fractional_milliseconds_are_preserved_including_before_epoch() {
        assert_eq!(
            format_millis(123, "UTC").unwrap(),
            "1970-01-01 00:00:00.123 +00:00 (UTC)"
        );
        assert_eq!(
            format_millis(-1, "Asia/Shanghai").unwrap(),
            "1970-01-01 07:59:59.999 +08:00 (Asia/Shanghai)"
        );
        assert_eq!(
            format_millis(0, "UTC").unwrap(),
            "1970-01-01 00:00:00 +00:00 (UTC)"
        );
    }
    #[test]
    fn explicit_paths_units_dst_and_payload_isolation() {
        let mut activity = json!({"activities":[{"timestamp":1730615400000_i64,"state":{"timestamp":1730615400000_i64}}]});
        localize(
            "/app/automation/activity/recent/list",
            &mut activity,
            "America/New_York",
        );
        assert_eq!(
            activity["activities"][0]["timestamp"],
            "2024-11-03 01:30:00 -05:00 (America/New_York)"
        );
        assert_eq!(
            activity["activities"][0]["state"]["timestamp"],
            1730615400000_i64
        );
        let mut widget = json!({"history":[{"timestamp":1730615400,"value":{"timestamp":1}},{"timestamp":null},{"timestamp":0}]});
        localize("/app/widget/history/list", &mut widget, "Asia/Shanghai");
        assert_eq!(
            widget["history"][0]["timestamp"],
            "2024-11-03 14:30:00 +08:00 (Asia/Shanghai)"
        );
        assert_eq!(widget["history"][0]["value"]["timestamp"], 1);
        assert!(widget["history"][1]["timestamp"].is_null());
        assert_eq!(widget["history"][2]["timestamp"], 0);
        assert_eq!(
            format_millis(1730615400000, "invalid"),
            format_millis(1730615400000, "UTC")
        );
    }
}

// Only tagged runtime primitives are rendered. Never infer a date from a field
// name, numeric magnitude, business string, or an arbitrary object with `value`.
pub fn localize_typed(value: &mut Value, zone: &str) {
    if matches!(
        value.get("_type").and_then(Value::as_str),
        Some("EntityRef" | "TwinRef")
    ) {
        return;
    }
    let rendered = match value.get("_type").and_then(Value::as_str) {
        Some("Timestamp") => value["value"]
            .as_i64()
            .and_then(|millis| format_millis(millis, zone)),
        Some(
            "Temperature" | "TemperatureDiff" | "Duration" | "Length" | "Weight" | "Speed"
            | "NumberUnit",
        ) => value
            .get("value")
            .filter(|v| v.is_number())
            .zip(value.get("unit").and_then(Value::as_str))
            .map(|(number, unit)| format!("{number}{unit}")),
        Some("Time" | "TimeGeneral" | "Date" | "DateGeneral") => value
            .get("value")
            .and_then(Value::as_str)
            .map(str::to_owned),
        _ => None,
    };
    if let Some(text) = rendered {
        *value = Value::String(text);
        return;
    }
    match value {
        Value::Array(items) => {
            for item in items {
                localize_typed(item, zone);
            }
        }
        Value::Object(fields) => {
            for (key, item) in fields.iter_mut() {
                if key != "inputBindings" {
                    localize_typed(item, zone);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod widget_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn widget_dates_keep_units_zone_and_business_type_without_converting_numbers() {
        let mut value = json!({"items":[{"resource":{"nextTimestamp":1730615400000_i64,
          "value":[{"_type":"Timestamp","value":1730615400000_i64},
                   {"_type":"Duration","value":30000,"unit":"ms"},1730615400000_i64]}}]});
        localize("/app/widget/value/get", &mut value, "America/New_York");
        let resource = &value["items"][0]["resource"];
        assert_eq!(
            resource["nextTimestamp"],
            "2024-11-03 01:30:00 -05:00 (America/New_York)"
        );
        assert_eq!(resource["value"][0], resource["nextTimestamp"]);
        assert_eq!(resource["value"][1], "30000ms");
        assert_eq!(resource["value"][2], 1730615400000_i64);
    }
}
