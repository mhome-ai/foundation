//! Outcomes of explicitly independent resource reads; never applied to writes.
use crate::{FacadeProblem, FacadeResponse};
use serde_json::{json, Value};

pub(super) fn outcome(target: &str, data: &Value) -> Option<FacadeResponse> {
    let collection = match target {
        "/app/device/list" => "devices",
        "/app/dashboard/card/list"
        | "/app/dashboard/canvas/content/get"
        | "/app/dashboard/canvas/layout/get" => "cards",
        "/app/presentation/automation/overview/get" | "/app/presentation/device/view/get" => {
            "widgets"
        }
        "/app/dialog/detail"
        | "/app/notification/detail"
        | "/app/dialog/list"
        | "/app/space/invitation/list"
        | "/app/device/detail/get"
        | "/app/reference/resolve"
        | "/app/automation/detail/get"
        | "/app/dashboard/card/detail/get"
        | "/app/device/activity/recent/list"
        | "/app/device/state/get"
        | "/app/entity/state/get"
        | "/app/group/detail/get"
        | "/app/entity/detail/get"
        | "/app/presentation/entity/meta/get"
        | "/app/integration/detail/batch"
        | "/app/integration/capability/detail/get"
        | "/app/widget/detail/get"
        | "/app/widget/value/get"
        | "/app/presentation/widget/list"
        | "/app/presentation/widget/defaults/get"
        | "/app/presentation/reference/item/list" => "items",
        "/app/entity/list" => "entities",
        _ => return None,
    };
    let rows = data.get(collection).and_then(Value::as_array);
    let rows = match rows {
        Some(rows) => rows.as_slice(),
        None if target == "/app/dashboard/canvas/content/get" => &[],
        None => return None,
    };
    let mut warnings: Vec<FacadeProblem> = rows
        .iter()
        .flat_map(|row| {
            if matches!(target, "/app/entity/list" | "/app/entity/detail/get") {
                return row
                    .get("problem")
                    .and_then(|p| serde_json::from_value(p.clone()).ok())
                    .into_iter()
                    .collect::<Vec<FacadeProblem>>();
            }
            let mut problems = Vec::new();
            for object in [
                Some(row),
                row.get("device"),
                row.get("entity"),
                row.get("card"),
            ]
            .into_iter()
            .flatten()
            {
                problems.extend(object.get("problem"));
                for widget in object
                    .get("widgets")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    problems.extend(widget.get("problem"));
                }
            }
            problems
                .into_iter()
                .filter_map(|problem| serde_json::from_value(problem.clone()).ok())
                .collect::<Vec<FacadeProblem>>()
        })
        .collect();
    if let Some(problem) = data
        .get("problem")
        .and_then(|value| serde_json::from_value(value.clone()).ok())
    {
        warnings.insert(0, problem);
    }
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
    let dashboard = dashboard_warnings(target, data);
    let resolution_failure = !dashboard.is_empty();
    warnings.extend(dashboard);
    if warnings.is_empty() {
        return Some(FacadeResponse::success(data.clone()));
    }
    if target != "/app/entity/list"
        && !resolution_failure
        && !rows.is_empty()
        && rows.iter().all(|row| row["reason"] == "unavailable")
    {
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

pub(super) fn dashboard_warnings(target: &str, data: &Value) -> Vec<FacadeProblem> {
    let mut warnings = Vec::new();
    if target == "/app/dashboard/canvas/collection/command" {
        for member in data["members"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["outcome"] == "failed")
        {
            warnings.push(FacadeProblem {
                code: "MEMBER_COMMAND_FAILED".into(),
                message: member["reason"].as_str().unwrap_or("Member command failed").into(),
                details: Some(json!({"cardId":member["cardId"],"viewId":member["viewId"],"entityId":member["entityId"]})),
            });
        }
    } else if target == "/app/dashboard/canvas/layout/get" {
        for (card_id, problem) in data["cardProblems"].as_object().into_iter().flatten() {
            if let Ok(mut problem) = serde_json::from_value::<FacadeProblem>(problem.clone()) {
                if let Value::Object(details) = problem.details.get_or_insert_with(|| json!({})) {
                    details.insert("cardId".into(), json!(card_id));
                }
                warnings.push(problem);
            }
        }
    } else if target == "/app/dashboard/canvas/content/get" {
        for (field, key) in [
            ("resolvedCollections", "collectionId"),
            ("comboStatus", "comboId"),
        ] {
            for (id, entry) in data[field].as_object().into_iter().flatten() {
                if field == "resolvedCollections" {
                    for member in entry["members"].as_array().into_iter().flatten() {
                        for source in std::iter::once(member)
                            .chain(member["widgets"].as_array().into_iter().flatten())
                        {
                            if let Ok(mut problem) =
                                serde_json::from_value::<FacadeProblem>(source["problem"].clone())
                            {
                                if let Value::Object(details) =
                                    problem.details.get_or_insert_with(|| json!({}))
                                {
                                    details.insert("collectionId".into(), json!(id));
                                    for (key, value) in [
                                        ("cardId", &member["cardId"]),
                                        ("widgetId", &source["widgetId"]),
                                    ] {
                                        if value.is_string() {
                                            details.insert(key.into(), value.clone());
                                        }
                                    }
                                }
                                warnings.push(problem);
                            }
                        }
                    }
                }
                if let Ok(mut problem) =
                    serde_json::from_value::<FacadeProblem>(entry["problem"].clone())
                {
                    if let Value::Object(details) = problem.details.get_or_insert_with(|| json!({}))
                    {
                        details.insert(key.into(), json!(id));
                    }
                    warnings.push(problem);
                }
            }
        }
    }
    warnings
}

#[test]
fn capability_detail_keeps_receipts_and_document_problems_in_both_projections() {
    use crate::{response, ResponseDetail};
    let path = "/app/integration/capability/detail/get";
    let id = "example.device.state.light";
    let missing =
        json!({"requestedId": "example.device.state.other", "found":false, "reason":"not_found"});
    let problem = json!({"code":"CAPABILITY_DOCUMENTATION_UNAVAILABLE","message":"Guide unavailable","details":{"requestedId":id}});
    let found = json!({"requestedId":id,"found":true,"problem":problem});
    let unavailable = json!({"requestedId":id,"found":false,"reason":"unavailable",
        "problem":{"code":"RESOURCE_UNAVAILABLE","message":"Owner unavailable","details":{"requestedId":id}}});
    for (status, data) in [
        ("success", json!({"capabilities":[],"items":[missing]})),
        (
            "partial",
            json!({"capabilities":[{"capabilityId":id}],"items":[found,missing]}),
        ),
        ("error", json!({"capabilities":[],"items":[unavailable]})),
    ] {
        let outcome = response::outcome(path, data.clone());
        for detail in [ResponseDetail::Full, ResponseDetail::Essential] {
            let wire = json!(response::render(path, outcome.clone(), detail).unwrap());
            assert_eq!(wire["status"], status);
            if status == "partial" {
                assert_eq!(wire["warnings"], json!([problem]));
            }
            let body = if detail == ResponseDetail::Essential {
                serde_yaml::from_str::<Value>(wire["data"].as_str().unwrap()).unwrap()
            } else if status == "error" {
                wire
            } else {
                wire["data"].clone()
            };
            if status == "error" {
                assert_eq!(body["error"]["details"]["items"], data["items"]);
            } else {
                assert_eq!(body, data);
            }
        }
    }
}
