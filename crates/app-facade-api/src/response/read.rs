//! Outcomes of explicitly independent resource reads; never applied to writes.
use crate::{FacadeProblem, FacadeResponse};
use serde_json::{json, Value};

pub(super) fn outcome(target: &str, data: &Value) -> Option<FacadeResponse> {
    let collection = match target {
        "/app/device/list" => "devices",
        "/app/device/detail/get"
        | "/app/automation/detail/get"
        | "/app/device/state/get"
        | "/app/entity/state/get" => "items",
        _ => return None,
    };
    let rows = data.get(collection)?.as_array()?;
    let warnings: Vec<FacadeProblem> = rows
        .iter()
        .filter_map(|row| {
            row.get("problem")
                .or_else(|| row.get("device").and_then(|device| device.get("problem")))
                .and_then(|problem| serde_json::from_value(problem.clone()).ok())
        })
        .collect();
    if warnings.is_empty() {
        return Some(FacadeResponse::success(data.clone()));
    }
    if !rows.is_empty() && rows.iter().all(|row| row["reason"] == "unavailable") {
        return Some(
            FacadeResponse::error(
                "RESOURCE_UNAVAILABLE",
                "None of the requested resources could be read",
            )
            .with_details(json!({"items":rows})),
        );
    }
    Some(
        warnings
            .into_iter()
            .fold(FacadeResponse::partial(data.clone()), |result, warning| {
                result.with_warning(warning)
            }),
    )
}
