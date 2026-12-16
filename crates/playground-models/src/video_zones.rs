//! Native camera regions. A deleted ID is never reused, even for the same label.
use super::*;
use anyhow::bail;
use legacy_validation::choice;
type Fields = Map<String, Value>;
const MAX_VERTICES: usize = 16;
const SENSITIVITIES: &[&str] = &["low", "medium", "high"];
const ENABLED: &[&str] = &["enabled", "disabled"];

pub fn parameterized(c: &str) -> bool {
    matches!(
        c,
        "data.videoZoneAttributes"
            | "data.videoZoneCreationAttributes"
            | "state.videoZoneSetting"
            | "event.videoZoneDetection"
    )
}
pub fn defaults() -> Value {
    json!({"next":2,"items":[{"id":"zone-1","name":"Entry","purpose":"motion","vertices":[{"x":10,"y":10},{"x":90,"y":10},{"x":90,"y":90},{"x":10,"y":90}],"enabledState":"enabled","sensitivity":"medium"}]})
}

type Point = (f64, f64);
fn cross(a: Point, b: Point, c: Point) -> f64 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}
fn overlaps(a: f64, b: f64, c: f64, d: f64) -> bool {
    a.min(b) <= c.max(d) && c.min(d) <= a.max(b)
}
fn polygon(v: &Value) -> Result<()> {
    let vertices = v.as_array().ok_or_else(|| anyhow!("Expected polygon"))?;
    let n = vertices.len();
    ensure!((3..=MAX_VERTICES).contains(&n), "Invalid vertex count");
    let mut points = Vec::new();
    for point in vertices {
        let fields = point
            .as_object()
            .ok_or_else(|| anyhow!("Expected image point"))?;
        let p = (required_number(fields, "x")?, required_number(fields, "y")?);
        ensure!(
            fields.len() == 2
                && (0.0..=100.).contains(&p.0)
                && (0.0..=100.).contains(&p.1)
                && !points.contains(&p),
            "Invalid or repeated vertex"
        );
        points.push(p);
    }
    // Non-adjacent edges of a simple polygon never touch.
    let mut area = 0.;
    for i in 0..n {
        let (a, b) = (points[i], points[(i + 1) % n]);
        area += a.0 * b.1 - a.1 * b.0;
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (c, d) = (points[j], points[(j + 1) % n]);
            ensure!(
                !(overlaps(a.0, b.0, c.0, d.0)
                    && overlaps(a.1, b.1, c.1, d.1)
                    && cross(a, b, c) * cross(a, b, d) <= 0.
                    && cross(c, d, a) * cross(c, d, b) <= 0.),
                "Self-intersecting polygon"
            );
        }
    }
    ensure!(area.abs() > f64::EPSILON, "Empty polygon");
    Ok(())
}

fn rows(a: &Fields) -> Result<&Vec<Value>> {
    a.get("videoZones")
        .and_then(|z| z["items"].as_array())
        .ok_or_else(|| anyhow!("Missing zone catalog"))
}
fn identity(zone: &Value) -> Value {
    json!({"id":zone["id"],"name":zone["name"]})
}
pub fn catalog(a: &Fields) -> Result<Fields> {
    let items = rows(a)?;
    let next = a["videoZones"]["next"]
        .as_u64()
        .ok_or_else(|| anyhow!("Invalid zone sequence"))?;
    let mut ids = std::collections::HashSet::new();
    let mut names = std::collections::HashSet::new();
    for row in items {
        let id = row["id"]
            .as_str()
            .and_then(|s| s.strip_prefix("zone-"))
            .and_then(|s| s.parse::<u64>().ok());
        ensure!(
            id.is_some_and(|v| v > 0 && v < next)
                && ids.insert(id)
                && row["name"].as_str().is_some_and(|s| !s.trim().is_empty())
                && names.insert(&row["name"]),
            "Invalid or duplicate zone identity"
        );
        choice(&row["purpose"], &["motion", "privacy"])?;
        polygon(&row["vertices"])?;
        if row["purpose"] == "motion" {
            choice(&row["enabledState"], ENABLED)?;
            choice(&row["sensitivity"], SENSITIVITIES)?;
        } else {
            ensure!(
                row.get("enabledState").is_none() && row.get("sensitivity").is_none(),
                "Mask cannot detect motion"
            );
        }
    }
    object_map(
        json!({"zones":items.iter().map(identity).collect::<Vec<_>>(),"creatablePurposes":["motion","privacy"]}),
    )
}
fn index(a: &Fields, r: &Fields) -> Result<usize> {
    let id = required_string(r, "zone")?;
    rows(a)?
        .iter()
        .position(|z| z["id"] == id)
        .ok_or_else(|| anyhow!("Unknown video zone"))
}
fn attributes(motion: bool) -> Value {
    let mut data = json!({"purpose":"privacy","supportedStates":["vertices"],"supportedSettings":[],
        "supportedCommands":["update","remove"],"geometry":"polygon","maxVertices":MAX_VERTICES,
        "requiredSettings":[],"eventTypes":[]});
    if motion {
        data["purpose"] = json!("motion");
        data["supportedStates"] = json!(["vertices", "enabledState", "sensitivity"]);
        data["supportedSettings"] = json!(["enabledState", "sensitivity"]);
        data["reportableEnabledStates"] = json!(ENABLED);
        data["selectableEnabledStates"] = json!(ENABLED);
        data["reportableSensitivities"] = json!(SENSITIVITIES);
        data["selectableSensitivities"] = json!(SENSITIVITIES);
        data["eventTypes"] = json!(["triggered", "ended"]);
        data["endReasons"] = json!(["activityStopped", "timeout"]);
    }
    data
}
fn setting(row: &Value) -> Value {
    let mut data = json!({"vertices":row["vertices"]});
    if row["purpose"] == "motion" {
        data["enabledState"] = row["enabledState"].clone();
        data["sensitivity"] = row["sensitivity"].clone();
    }
    data
}
pub fn read(a: &Fields, c: &str, r: &Fields) -> Result<Fields> {
    if c == "data.videoZoneCreationAttributes" {
        choice(&value_attr(r, "purpose")?, &["motion", "privacy"])?;
        return object_map(json!({"geometry":"polygon","maxVertices":MAX_VERTICES}));
    }
    let row = &rows(a)?[index(a, r)?];
    object_map(match c {
        "data.videoZoneAttributes" => attributes(row["purpose"] == "motion"),
        "state.videoZoneSetting" => setting(row),
        _ => bail!("Detection is an event, not a readable state"),
    })
}
fn update(row: &mut Value, r: &Fields) -> Result<()> {
    ensure!(r.len() > 1, "Missing zone changes");
    for (key, v) in r {
        match key.as_str() {
            "zone" => continue,
            "vertices" => polygon(v)?,
            "enabledState" if row["purpose"] == "motion" => choice(v, ENABLED)?,
            "sensitivity" if row["purpose"] == "motion" => choice(v, SENSITIVITIES)?,
            _ => bail!("Unsupported zone field {key}"),
        }
        row[key] = v.clone();
    }
    Ok(())
}
fn items(a: &mut Fields) -> Result<&mut Vec<Value>> {
    a.get_mut("videoZones")
        .and_then(|v| v.get_mut("items"))
        .and_then(Value::as_array_mut)
        .ok_or_else(|| anyhow!("Missing zone catalog"))
}
pub fn command(a: &mut Fields, c: &str, r: &Fields) -> Result<CommandOutcome> {
    if c == "command.createVideoZone" {
        let name = required_string(r, "zoneName")?;
        let purpose = required_string(r, "purpose")?;
        let vertices = value_attr(r, "vertices")?;
        ensure!(r.len() == 3, "Unexpected zone fields");
        let catalog = a
            .get_mut("videoZones")
            .ok_or_else(|| anyhow!("No zone catalog"))?;
        let next = catalog["next"]
            .as_u64()
            .ok_or_else(|| anyhow!("Invalid zone sequence"))?;
        let mut row =
            json!({"id":format!("zone-{next}"),"name":name,"purpose":purpose,"vertices":vertices});
        if purpose == "motion" {
            row["enabledState"] = json!("enabled");
            row["sensitivity"] = json!("medium");
        }
        catalog["next"] = json!(next
            .checked_add(1)
            .ok_or_else(|| anyhow!("Zone sequence exhausted"))?);
        let response = json!({"zone":identity(&row)});
        items(a)?.push(row);
        return Ok(CommandOutcome {
            response,
            events: vec![],
        });
    }
    let pos = index(a, r)?;
    if c == "command.removeVideoZone" {
        ensure!(r.len() == 1, "Unexpected removal fields");
        items(a)?.remove(pos);
        return Ok(CommandOutcome::no_response());
    }
    if c == "command.updateVideoZone" {
        ensure!(
            r.len() == 2 && r.contains_key("vertices"),
            "Expected replacement vertices"
        );
    } else {
        ensure!(
            !r.contains_key("vertices")
                && !(r.get("enabledState").is_some_and(|v| v == "disabled")
                    && r.contains_key("sensitivity")),
            "Invalid detection setting"
        );
    }
    let row = &mut items(a)?[pos];
    update(row, r)?;
    Ok(CommandOutcome::with_event(
        "state.videoZoneSetting",
        setting(row),
    ))
}
pub fn observe(a: &mut Fields, c: &str, r: &Fields) -> Result<()> {
    let pos = index(a, r)?;
    let row = &mut items(a)?[pos];
    if c == "state.videoZoneSetting" {
        return update(row, r);
    }
    ensure!(
        row["purpose"] == "motion" && row["enabledState"] == "enabled",
        "Detection is not enabled for this region"
    );
    ensure!(
        r.keys()
            .all(|k| matches!(k.as_str(), "zone" | "eventType" | "endReason")),
        "Unexpected detection fields"
    );
    choice(&value_attr(r, "eventType")?, &["triggered", "ended"])?;
    if let Some(reason) = r.get("endReason") {
        ensure!(r["eventType"] == "ended", "Not an end event");
        choice(reason, &["activityStopped", "timeout"])?;
    }
    Ok(())
}
