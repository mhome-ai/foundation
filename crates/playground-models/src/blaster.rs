//! One infrared receiver. A simulated capture commits only the pending command.
use super::*;
use anyhow::bail;
type Fields = Map<String, Value>;
pub const CAPABILITIES: &[&str] = &[
    "data.irRfBlasterCommands",
    "data.irRfBlasterAttributes",
    "state.irRfBlasterLearning",
    "command.learnIrRfBlasterCommand",
    "command.sendIrRfBlasterCommand",
    "command.removeIrRfBlasterCommand",
];
const MAX_REPEAT: u64 = 5;
pub fn defaults() -> Result<Fields> {
    object_map(
        json!({"online":true,"commands":[{"name":"Power","group":"TV"}],"learning":{"status":"idle"},"pending":null,"lastEmission":null}),
    )
}
fn valid_name(v: &Value) -> bool {
    v.as_str().is_some_and(|name| !name.trim().is_empty())
}
fn valid_command(row: &Value) -> bool {
    row.as_object()
        .is_some_and(|r| r.keys().all(|k| matches!(k.as_str(), "name" | "group")))
        && valid_name(&row["name"])
        && row.get("group").is_none_or(valid_name)
}
fn saved(a: &Fields) -> Result<&Vec<Value>> {
    let rows = a
        .get("commands")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("Expected stored commands"))?;
    let mut names = std::collections::HashSet::new();
    ensure!(
        rows.iter()
            .all(|r| valid_command(r) && names.insert(&r["name"])),
        "Invalid or duplicate stored command"
    );
    Ok(rows)
}
pub fn read(a: &Fields, c: &str) -> Result<Fields> {
    object_map(match c {
        "data.irRfBlasterCommands" => json!({"commands":saved(a)?}),
        "data.irRfBlasterAttributes" => {
            json!({"supportedSignals":["infrared"],"supportsLearning":true,"maxRepeat":MAX_REPEAT})
        }
        "state.irRfBlasterLearning" => {
            let l = value_attr(a, "learning")?;
            let pending = value_attr(a, "pending")?;
            let name = &l["targetCommand"];
            ensure!(
                l.as_object().is_some_and(|r| r
                    .keys()
                    .all(|k| matches!(k.as_str(), "status" | "targetCommand" | "prompt")))
                    && l.get("prompt").is_none_or(valid_name),
                "Invalid learning fields"
            );
            if l["status"] == "waiting" {
                ensure!(
                    valid_command(&pending)
                        && pending["name"] == *name
                        && !saved(a)?.iter().any(|v| v["name"] == *name),
                    "Invalid learning target"
                );
            } else {
                ensure!(pending.is_null(), "Orphaned learning target");
                match l["status"].as_str() {
                    Some("idle") => ensure!(
                        l.get("targetCommand").is_none(),
                        "Idle receiver has no target"
                    ),
                    Some("failed") => ensure!(
                        l.get("targetCommand").is_none_or(valid_name),
                        "Invalid target"
                    ),
                    Some("captured") => ensure!(
                        saved(a)?.iter().any(|v| v["name"] == *name),
                        "Missing captured command"
                    ),
                    _ => bail!("Invalid learning status"),
                }
            }
            l
        }
        _ => bail!("Unsupported blaster read"),
    })
}
pub fn discovery(a: &Fields, c: &str, alias: &str) -> Result<Fields> {
    match c {
        "command.learnIrRfBlasterCommand" | "command.sendIrRfBlasterCommand" if alias == "$f2" => {
            read(a, "data.irRfBlasterAttributes")
        }
        "command.learnIrRfBlasterCommand"
        | "command.sendIrRfBlasterCommand"
        | "command.removeIrRfBlasterCommand" => read(a, "data.irRfBlasterCommands"),
        _ => Ok(Fields::new()),
    }
}
pub fn command(a: &mut Fields, c: &str, r: &Fields) -> Result<CommandOutcome> {
    let learning = "state.irRfBlasterLearning";
    match c {
        "command.learnIrRfBlasterCommand" => {
            let idle = a["pending"].is_null();
            match required_string(r, "action")?.as_str() {
                "start" => {
                    ensure!(idle, "A capture is already pending");
                    ensure!(
                        r.keys().all(|k| matches!(
                            k.as_str(),
                            "action" | "command" | "group" | "signal"
                        )) && r.get("signal").is_none_or(|v| v == "infrared"),
                        "Unsupported learning input"
                    );
                    let name = required_string(r, "command")?;
                    let mut target = json!({"name":name});
                    if let Some(group) = r.get("group") {
                        target["group"] = group.clone();
                    }
                    a.insert("pending".into(), target);
                    a.insert(
                        "learning".into(),
                        json!({"status":"waiting","targetCommand":name}),
                    );
                }
                "cancel" => {
                    ensure!(!idle && r.len() == 1, "Cancel requires an active session");
                    a.insert("pending".into(), Value::Null);
                    a.insert("learning".into(), json!({"status":"idle"}));
                }
                _ => bail!("Invalid learning action"),
            }
            Ok(CommandOutcome::with_event(
                learning,
                json!(read(a, learning)?),
            ))
        }
        "command.sendIrRfBlasterCommand" | "command.removeIrRfBlasterCommand" => {
            let name = required_string(r, "command")?;
            let mut commands = saved(a)?.clone();
            let index = commands
                .iter()
                .position(|v| v["name"] == name)
                .ok_or_else(|| anyhow!("Unknown stored command"))?;
            if c == "command.sendIrRfBlasterCommand" {
                ensure!(
                    r.keys().all(|k| matches!(k.as_str(), "command" | "repeat")),
                    "Invalid emission fields"
                );
                let repeat = if r.contains_key("repeat") {
                    required_number(r, "repeat")?
                } else {
                    1.
                };
                ensure!(
                    (1.0..=MAX_REPEAT as f64).contains(&repeat) && repeat.fract() == 0.,
                    "Invalid repeat count"
                );
                a.insert(
                    "lastEmission".into(),
                    json!({"command":name,"repeat":repeat as u64}),
                );
            } else {
                ensure!(r.len() == 1, "Unexpected removal arguments");
                commands.remove(index);
                a.insert("commands".into(), json!(commands));
                if a["learning"]["targetCommand"] == name {
                    a.insert("learning".into(), json!({"status":"idle"}));
                }
            }
            Ok(CommandOutcome::no_response())
        }
        _ => bail!("Unsupported blaster command"),
    }
}
pub fn observe(a: &mut Fields, r: &Fields) -> Result<()> {
    let mut next = r.clone();
    let status = required_string(r, "status")?;
    if matches!(status.as_str(), "captured" | "failed" | "waiting") {
        let pending = value_attr(a, "pending")?;
        ensure!(
            valid_command(&pending) && r.get("targetCommand").is_none_or(|v| *v == pending["name"]),
            "No matching pending capture"
        );
        next.insert("targetCommand".into(), pending["name"].clone());
        if status == "captured" {
            let mut rows = saved(a)?.clone();
            rows.push(pending);
            a.insert("commands".into(), json!(rows));
        }
    }
    if status != "waiting" {
        a.insert("pending".into(), Value::Null);
    }
    a.insert("learning".into(), json!(next));
    Ok(())
}
