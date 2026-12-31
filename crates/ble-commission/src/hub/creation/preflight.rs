//! Account-scoped Host selection. Only transport adapters read Host facts.
//! These are instructions for the next interaction, not persisted Host states.
use super::super::RuntimeSpacePolicy;
use super::{json, text, Client, Value, READ_TIMEOUT, WRONG};
use std::collections::BTreeMap;

fn step(action: &str, reason: &str) -> Value {
    json!({"action":action, "reason":reason})
}

fn access(row: &Value, user: &str) -> Option<Value> {
    let auth = &row["authorization"];
    if row["identityUnverified"] == true || row["infoError"] == "identityMismatch" {
        return Some(step("verifyIdentity", "identityUnverified"));
    }
    if row["reachable"] != true || auth["hostId"] != row["hostId"] {
        return Some(step("retry", "hostUnavailable"));
    }
    if !auth["claim"]["space"].is_null() {
        return Some(step("bound", "spaceBound"));
    }
    if row["claimPending"] == true {
        return Some(match auth["mode"].as_str() {
            Some("admin") if auth["claim"].is_null() => step("claim", "confirmationPending"),
            Some("admin") => match auth["claim"]["userIds"].as_array() {
                Some(ids) if ids.iter().any(|id| id == user) => {
                    step("claim", "confirmationPending")
                }
                Some(_) => step("requestAccess", "confirmationPending"),
                None => step("retry", "accessUnknown"),
            },
            _ => step("retry", "accessUnknown"),
        });
    }
    match auth["mode"].as_str() {
        Some("admin") if row["claimable"] == true && auth["claim"].is_null() => {
            Some(step("claim", "unclaimed"))
        }
        Some("admin") if row["infoError"] == "unauthorized" => {
            Some(step("requestAccess", "adminRequired"))
        }
        Some("admin") if row["claimable"] != true && auth["claim"]["kind"] == "admin" => match auth
            ["claim"]["userIds"]
            .as_array()
        {
            Some(ids) if !ids.iter().any(|id| id == user) => {
                Some(step("requestAccess", "adminRequired"))
            }
            Some(_) if row["info"]["hostId"] == row["hostId"] && row["infoError"].is_null() => None,
            _ => Some(step("retry", "accessUnknown")),
        },
        Some("spaceDep" | "spaceSelf") if row["claimable"] == true && auth["claim"].is_null() => {
            Some(match row["canHostHub"].as_bool() {
                Some(false) => step("unsupported", "hubUnsupported"),
                None => step("retry", "capabilityUnknown"),
                Some(true) if auth["mode"] == "spaceSelf" => step("pair", "spaceHost"),
                Some(true)
                    if text(auth, "hostKeyId").is_ok() && text(auth, "generation").is_ok() =>
                {
                    json!({"action":"appliance","reason":"linkedDevice","hostKeyId":auth["hostKeyId"],"generation":auth["generation"]})
                }
                _ => step("retry", "identityUnknown"),
            })
        }
        _ => Some(step("retry", "accessUnknown")),
    }
}

fn runtime(details: &Value, candidate: bool) -> Value {
    let unknown = || step("retry", "inspectionIncomplete");
    let Some(ops) = details["operations"].as_array() else {
        return unknown();
    };
    for op in ops {
        match op["state"].as_str() {
            Some("failed" | "succeeded") => continue,
            Some("queued" | "running") => (),
            _ => return unknown(),
        }
        // Installation and restart share the Host install lock. Show the
        // original operation even when another component owns it.
        if op["hostId"] != details["hostId"]
            || text(op, "operationId").is_err()
            || !matches!(op["kind"].as_str(), Some("install" | "restart"))
            || !op["components"].is_array()
        {
            return unknown();
        }
        return json!({"action":"viewOperation","reason":"hostBusy","operationId":op["operationId"],
            "operationKind":op["kind"],"components":op["components"]});
    }
    let Some(components) = details["components"].as_array() else {
        return unknown();
    };
    let mut cores = components.iter().filter(|c| c["id"] == "core");
    let Some(core) = cores.next() else {
        return unknown();
    };
    if cores.next().is_some() {
        return unknown();
    }
    match core["deviceSupported"].as_bool() {
        Some(false) => return step("unsupported", "hubUnsupported"),
        None => return unknown(),
        _ => (),
    }
    if !details["runtimeError"].is_null() {
        return step("retry", "runtimeUnreadable");
    }
    let Some(installed) = core["installed"].as_bool() else {
        return unknown();
    };
    if !installed || core["structurallyValid"] == false {
        if details["installationSupported"] == false {
            return step("unsupported", "installationUnsupported");
        }
        if core["catalogLoading"] == true {
            return step("wait", "catalogLoading");
        }
        if !core["catalogError"].is_null() {
            return step("retry", "catalogUnavailable");
        }
        if core["selectable"] == false {
            return step("unsupported", "installationUnsupported");
        }
        if details["installationSupported"] != true || core["selectable"] != true {
            return unknown();
        }
        return if installed {
            step("repair", "damaged")
        } else {
            step("install", "missing")
        };
    }
    if core["structurallyValid"] != true || !core["controlError"].is_null() {
        return unknown();
    }
    if core["enabled"] == false {
        return match core["toggleSupported"].as_bool() {
            Some(true) => step("enable", "disabled"),
            Some(false) => step("unsupported", "enableUnsupported"),
            None => unknown(),
        };
    }
    if core["enabled"] != true
        || text(core, "serviceId").is_err()
        || !details["servicesError"].is_null()
    {
        return unknown();
    }
    let Some(services) = details["services"].as_array() else {
        return unknown();
    };
    let mut matches = services
        .iter()
        .filter(|s| s["serviceId"] == core["serviceId"]);
    let service = matches.next();
    if matches.next().is_some() {
        return unknown();
    }
    match service.and_then(|s| s["status"].as_str()) {
        Some("blocked") => step("retry", "serviceBlocked"),
        Some("running") if candidate => step("create", "ready"),
        Some("running") => step("retry", "hubNotDiscovered"),
        Some("failed" | "error" | "stopped" | "degraded") => {
            match core["restartSupported"].as_bool() {
                Some(true) => step("restart", "notRunning"),
                Some(false) => step("unsupported", "restartUnsupported"),
                None => unknown(),
            }
        }
        Some("activating" | "starting" | "restarting" | "installing" | "retrying" | "stopping") => {
            step("retry", "starting")
        }
        _ => unknown(),
    }
}

impl Client<'_> {
    pub(super) async fn host_steps(&self, selected: Option<&str>) -> Result<Vec<Value>, String> {
        let platform = &self.engine.platform;
        let (observed, candidates) = tokio::join!(
            platform.creation_observation(&self.context, false, selected),
            platform.candidates(&self.context, "")
        );
        self.current().await?;
        let observed = observed?;
        if let (Some(_), Err(error)) = (selected, &candidates) {
            return Err(error.clone());
        }
        let mut hosts = BTreeMap::<&str, Vec<&Value>>::new();
        for row in observed["hosts"].as_array().ok_or(WRONG)? {
            if let Ok(id) = text(row, "hostId") {
                if selected.is_none_or(|s| s == id) && row["route"] != "core" {
                    hosts.entry(id).or_default().push(row);
                }
            }
        }
        if let Ok(list) = &candidates {
            for c in list {
                if selected.is_none_or(|s| s == c.host_id) {
                    hosts.entry(&c.host_id).or_default();
                }
            }
        }
        let mut results = Vec::new();
        let mut checks = tokio::task::JoinSet::new();
        for (id, rows) in hosts {
            let row = rows.first().copied().unwrap_or(&Value::Null);
            let mut matching = candidates.iter().flatten().filter(|c| c.host_id == id);
            let candidate = matching.next();
            let name = text(row, "hostName")
                .ok()
                .or_else(|| candidate.map(|c| c.host_name.as_str()))
                .unwrap_or(id);
            let mut next = match rows.len() {
                0 => step("retry", "hostUnavailable"),
                1 => {
                    if let Some(step) = access(row, &self.user) {
                        step
                    } else if candidates.is_err() {
                        step("retry", "discoveryFailed")
                    } else if matching.next().is_some() {
                        step("retry", "ambiguousHub")
                    } else {
                        let platform = platform.clone();
                        let host = id.to_owned();
                        let context = self.context.clone();
                        let index = results.len();
                        let include_inspection = selected.is_some();
                        let ready = candidate.is_some_and(|c| {
                            matches!(c.runtime_space_policy, RuntimeSpacePolicy::Multi {})
                        });
                        checks.spawn(async move {
                            let result = tokio::time::timeout(
                                READ_TIMEOUT,
                                platform.creation_inspect(&context, &host),
                            )
                            .await;
                            let next = match result {
                                Ok(Ok(details)) if details["hostId"] == host => {
                                    let mut action = runtime(&details, ready);
                                    if include_inspection {
                                        action["inspection"] = details;
                                    }
                                    action
                                }
                                _ => step("retry", "inspectionFailed"),
                            };
                            (index, next)
                        });
                        json!({})
                    }
                }
                _ => step("retry", "ambiguousHost"),
            };
            next["hostId"] = json!(id);
            next["name"] = json!(name);
            next["kind"] = row["authorization"]["mode"].clone();
            results.push(next);
        }
        while let Some(result) = checks.join_next().await {
            let (index, next) = result.map_err(|_| WRONG)?;
            results[index]
                .as_object_mut()
                .unwrap()
                .extend(next.as_object().unwrap().clone());
        }
        self.current().await?;
        if results.is_empty() && candidates.is_err() {
            return Err("Hub discovery unavailable".into());
        }
        Ok(results)
    }

    pub(super) async fn preflight(&self, selected: Option<&str>) -> Result<Value, String> {
        if selected.is_some_and(|id| id.trim().is_empty()) {
            return Err(WRONG.into());
        }
        let (pending, hosts) = tokio::join!(self.pending(), self.host_steps(selected));
        let Ok(mut pending) = pending else {
            // Keep useful discovery visible but explicitly block every write.
            let mut result = json!({"action":"Preflight","pendingError":"pendingUnavailable"});
            if let Ok(mut hosts) = hosts {
                for host in &mut hosts {
                    host["action"] = json!("retry");
                    host["reason"] = json!("pendingUnavailable");
                }
                result["hosts"] = json!(hosts);
            }
            return Ok(result);
        };
        let pending = pending["pending"].as_array_mut().ok_or(WRONG)?;
        pending.retain(|p| selected.is_none_or(|id| p["hostId"] == id));
        let mut result = json!({"action":"Preflight","pending":pending});
        match hosts {
            Ok(mut hosts) => {
                for host in &mut hosts {
                    let ids: Vec<_> = pending
                        .iter()
                        .filter(|p| p["hostId"] == host["hostId"])
                        .map(|p| &p["requestId"])
                        .collect();
                    if !ids.is_empty() {
                        host["preparation"] = host["action"].take();
                        host["action"] = json!("resume");
                        host["requestIds"] = json!(ids);
                    }
                }
                result["hosts"] = json!(hosts)
            }
            Err(_) => result["discoveryError"] = json!("discoveryFailed"),
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_controls_are_independent_of_installation_and_catalog() {
        let mut d = json!({"hostId":"h","installationSupported":false,"operations":[],
          "components":[{"id":"core","deviceSupported":true,"serviceId":"meowcore","installed":true,"enabled":true,"structurallyValid":true,"restartSupported":true,"toggleSupported":true,"catalogError":"offline"}],
          "services":[{"serviceId":"meowcore","status":"stopped"}]});
        assert_eq!(runtime(&d, true)["action"], "restart");
        d["services"][0]["status"] = json!("blocked");
        assert_eq!(runtime(&d, true)["reason"], "serviceBlocked");
        d["services"][0]["status"] = json!("stopped");
        d["components"][0]["restartSupported"] = json!(false);
        assert_eq!(runtime(&d, true)["action"], "unsupported");
        d["components"][0]["enabled"] = json!(false);
        assert_eq!(runtime(&d, true)["action"], "enable");
        d["components"][0]["structurallyValid"] = json!(false);
        d["installationSupported"] = json!(true);
        d["components"][0]["selectable"] = json!(true);
        assert_eq!(runtime(&d, true)["reason"], "catalogUnavailable");
        d["components"][0]["catalogLoading"] = json!(true);
        assert_eq!(runtime(&d, true)["reason"], "catalogLoading");
        d["components"][0]["catalogLoading"] = json!(false);
        d["components"][0]["catalogError"] = Value::Null;
        assert_eq!(runtime(&d, true)["action"], "repair");
        d["components"][0]["installed"] = json!(false);
        assert_eq!(runtime(&d, true)["action"], "install");
        d["runtimeError"] = json!("read failed");
        assert_eq!(runtime(&d, true)["action"], "retry");
        d["operations"] = json!([{"hostId":"h","operationId":"op","kind":"install","components":["core"],"state":"running"}]);
        let view = runtime(&d, true);
        assert_eq!(view["action"], "viewOperation");
        assert_eq!(view["operationId"], "op");
    }

    #[test]
    fn pending_claim_is_retried_by_the_claimant_only() {
        let h = json!({"hostId":"h","reachable":true,"authorization":{"hostId":"h","mode":"admin","claim":{"userIds":["owner"]}},"claimPending":true});
        assert_eq!(access(&h, "owner").unwrap()["action"], "claim");
        assert_eq!(access(&h, "other").unwrap()["action"], "requestAccess");
    }

    #[test]
    fn ownership_and_product_declarations_precede_runtime() {
        let mut h = json!({"hostId":"h","reachable":true,"authorization":{"hostId":"h","mode":"admin","claim":null},"claimable":true});
        assert_eq!(access(&h, "me").unwrap()["action"], "claim");
        h["authorization"]["mode"] = json!("spaceSelf");
        assert_eq!(access(&h, "me").unwrap()["action"], "retry");
        h["canHostHub"] = json!(false);
        assert_eq!(access(&h, "me").unwrap()["action"], "unsupported");
        h["canHostHub"] = json!(true);
        assert_eq!(access(&h, "me").unwrap()["action"], "pair");
        h["authorization"]["mode"] = json!("spaceDep");
        h["authorization"]["hostKeyId"] = json!("k");
        h["authorization"]["generation"] = json!("g");
        assert_eq!(access(&h, "me").unwrap()["action"], "appliance");
        h["authorization"]["claim"] = json!({"space":{"spaceId":"other"}});
        assert_eq!(access(&h, "me").unwrap()["action"], "bound");
        h["identityUnverified"] = json!(true);
        assert_eq!(access(&h, "me").unwrap()["action"], "verifyIdentity");
    }
}
