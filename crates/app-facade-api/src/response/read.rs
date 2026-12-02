//! Outcomes of explicitly independent resource reads; never applied to writes.
use crate::{FacadeProblem, FacadeResponse};
use serde_json::{json, Value};

pub(super) fn outcome(target: &str, data: &Value) -> Option<FacadeResponse> {
    let collection = match target {
        "/app/device/list" => "devices",
        "/app/device/detail/get"
        | "/app/automation/detail/get"
        | "/app/device/state/get"
        | "/app/entity/state/get"
        | "/app/group/detail/get"
        | "/app/entity/detail/get"
        | "/app/presentation/entity/meta/get"
        | "/app/integration/detail/batch"
        | "/app/widget/detail/get"
        | "/app/widget/value/get"
        | "/app/presentation/widget/list"
        | "/app/presentation/widget/defaults/get"
        | "/app/presentation/reference/item/list" => "items",
        "/app/entity/list" => "entities",
        _ => return None,
    };
    let rows = data.get(collection)?.as_array()?;
    let mut warnings: Vec<FacadeProblem> = rows
        .iter()
        .filter_map(|row| {
            row.get("problem")
                .or_else(|| row.get("device").and_then(|device| device.get("problem")))
                .or_else(|| row.get("entity").and_then(|entity| entity.get("problem")))
                .and_then(|problem| serde_json::from_value(problem.clone()).ok())
        })
        .collect();
    if target == crate::group::DETAIL {
        warnings.extend(
            rows.iter()
                .filter(|row| row.get("problem").is_none())
                .filter_map(|row| row.get("group"))
                .filter(|group| !group.get("capabilities").is_some_and(Value::is_array))
                .map(|group| FacadeProblem {
                    code: "GROUP_MEMBERS_UNAVAILABLE".into(),
                    message: "Group definition is available; member capabilities could not be read"
                        .into(),
                    details: Some(json!({"groupId":group["groupId"]})),
                }),
        );
    }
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
