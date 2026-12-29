use work_package_lab::{fixtures::REGISTRY, Problem::*, *};
fn item(path: &str, mime: &str, data: &[u8]) -> Item {
    Item {
        path: path.into(),
        media_type: mime.into(),
        size_bytes: data.len(),
        sha256: digest(data),
    }
}
fn one(kind: &str, path: &str, mime: &str, data: &[u8]) -> Manifest {
    Manifest {
        format: 1,
        package_id: "local.sample".into(),
        kind: kind.into(),
        kind_version: 1,
        entry: path.into(),
        requires: vec![REGISTRY
            .iter()
            .find(|h| h.kind == kind)
            .unwrap()
            .runtime
            .into()],
        permissions: vec![],
        files: vec![item(path, mime, data)],
    }
}
fn panel() -> Manifest {
    one("panel", "panel.html", "text/html", b"abc")
}
fn packet(header: &[u8], data: &[u8]) -> Vec<u8> {
    [&(header.len() as u32).to_be_bytes()[..], header, data].concat()
}
fn read(m: &Manifest, data: &[u8]) -> Result<Verified> {
    Verified::receive(&packet(&canonical_header(m).unwrap(), data)[..], REGISTRY)
}
fn rejects(m: &Manifest, data: &[u8], error: Problem) {
    assert_eq!(read(m, data).err(), Some(error));
}

#[test]
fn single_package_and_version_binding() {
    let mut catalog = Catalog::default();
    let first = read(&panel(), b"abc").unwrap();
    let other = read(&one("panel", "panel.html", "text/html", b"def"), b"def").unwrap();
    let palette = read(
        &one("palette", "accent.txt", "text/plain", b"#a0BCDE"),
        b"#a0BCDE",
    )
    .unwrap();
    assert_eq!(catalog.record("owner", "stable", "1", &first), Ok(true));
    assert_eq!(catalog.record("owner", "stable", "1", &first), Ok(false));
    assert_eq!(
        catalog.record("owner", "stable", "1", &other),
        Err(VersionOccupied)
    );
    assert_eq!(catalog.record("owner", "stable", "2", &other), Ok(true));
    assert_eq!(
        catalog.record("owner", "test", "1", &palette),
        Err(KindChanged)
    );
    assert_eq!(catalog.record("another", "stable", "1", &palette), Ok(true));
    assert_eq!(catalog.record("owner", "stable", "1", &first), Ok(false));
}
#[test]
fn canonical_shape_and_single_work() {
    let raw = String::from_utf8(canonical_header(&panel()).unwrap()).unwrap();
    for extra in [
        r#""entries":[],"#,
        r#""kind":"panel","#,
        r#""author":"owner","#,
        " ",
    ] {
        let input = packet(
            raw.replacen('{', &format!("{{{extra}"), 1).as_bytes(),
            b"abc",
        );
        assert_eq!(
            Verified::receive(&input[..], REGISTRY).err(),
            Some(InvalidManifest)
        );
    }
    let mut m = panel();
    m.kind = "unknown".into();
    rejects(&m, b"abc", UnsupportedKind);
    let mut m = panel();
    m.kind_version = 2;
    rejects(&m, b"abc", UnsupportedFormat);
    let mut m = panel();
    m.permissions.push("user".into());
    rejects(&m, b"abc", UnsupportedPermission);
    let mut m = panel();
    m.requires.clear();
    rejects(&m, b"abc", UnsupportedRequirement);
    let mut m = panel();
    m.files.push(item("second.html", "text/html", b"def"));
    rejects(&m, b"abcdef", InvalidWork);
}
#[test]
fn paths_limits_and_complete_bytes() {
    for (a, b) in [
        ("file", "file"),
        ("file", "file/a"),
        ("a", "A"),
        ("A", "a"),
        ("a", "b/../c"),
        ("a", "b\\c"),
        ("a", "nul.txt"),
        ("a", "z%2fx"),
        ("a", "manifest.json"),
        ("a", "manifest.json/file"),
        ("a", "aux.txt"),
    ] {
        let mut m = panel();
        m.entry = a.into();
        m.files = [a, b].map(|p| item(p, "text/html", b"a")).to_vec();
        rejects(&m, b"aa", InvalidInventory);
    }
    let mut m = panel();
    m.files[0].size_bytes = 8 * 1024 * 1024 + 1;
    rejects(&m, b"", InvalidInventory);
    let mut m = panel();
    m.entry = "a".into();
    m.files = (b'a'..=b'e')
        .map(|b| {
            let mut f = item(&(b as char).to_string(), "text/html", b"a");
            f.size_bytes = 8 * 1024 * 1024;
            f
        })
        .collect();
    rejects(&m, b"", InvalidInventory);
    for bytes in [&b"ab"[..], b"abcx", b"aXc"] {
        rejects(&panel(), bytes, ContentMismatch);
    }
    let mut sent = vec![];
    read(&panel(), b"abc").unwrap().send(&mut sent).unwrap();
    assert_eq!(sent, b"abc");
}
#[test]
fn two_asset_set_and_disabled_handler() {
    let mut icons = one("icons", "dark.png", "image/png", b"x");
    rejects(&icons, b"x", InvalidWork);
    icons.files.push(item("light.png", "image/png", b"y"));
    let bytes = packet(&canonical_header(&icons).unwrap(), b"xy");
    assert_eq!(
        Verified::receive(&bytes[..], &REGISTRY[..2]).err(),
        Some(UnsupportedKind)
    );
    assert!(Verified::receive(&bytes[..], REGISTRY).is_ok());
    rejects(&icons, b"xz", ContentMismatch);
}
#[test]
fn skin_cross_checks_nested_inventory_renderer_count_and_identity() {
    let js = item("entry.mjs", "text/javascript", b"ESM");
    for (id, count, hash_ok, ok) in [
        ("local.sample", 1, true, true),
        ("other", 1, true, false),
        ("local.sample", 2, true, false),
        ("local.sample", 1, false, false),
    ] {
        let mut inner = js.clone();
        if !hash_ok {
            inner.sha256 = digest(b"OLD");
        }
        let descriptor = serde_json::json!({"packageId":id,"renderers":vec![serde_json::json!({"id":"x"}); count],"entry":"entry.mjs","files":[inner]});
        let json = serde_json::to_vec(&descriptor).unwrap();
        let mut m = one("skin", "skin.json", "application/json", &json);
        m.files.insert(0, js.clone());
        let body = [b"ESM".as_slice(), &json].concat();
        assert_eq!(read(&m, &body).err(), (!ok).then_some(InvalidWork));
    }
}

#[test]
fn wire_example_and_length_boundaries() {
    let example = include_str!("../README.md")
        .split("```json\n")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap();
    let verified = Verified::receive(&packet(example.as_bytes(), b"abc")[..], REGISTRY).unwrap();
    assert_eq!(verified.id(), digest(example.as_bytes()));
    for size in [0u32, 262145, u32::MAX] {
        assert_eq!(
            Verified::receive(&size.to_be_bytes()[..], REGISTRY).err(),
            Some(InvalidManifest)
        );
    }
    let mut m = panel();
    m.entry = "missing".to_owned();
    rejects(&m, b"abc", InvalidInventory);
    let mut m = panel();
    m.files[0].sha256 = m.files[0].sha256.to_uppercase();
    rejects(&m, b"abc", InvalidInventory);
    let mut m = panel();
    m.format = 2;
    rejects(&m, b"abc", UnsupportedFormat);
    let limit = vec![b'A'; 1572864];
    let m = one("panel", "panel.html", "text/html", &limit);
    assert!(read(&m, &limit).is_ok());
    let over = vec![b'A'; 1572865];
    rejects(
        &one("panel", "panel.html", "text/html", &over),
        &over,
        InvalidWork,
    );
}

#[test]
fn malformed_and_boundary_vectors() {
    let m = panel();
    assert_eq!(
        Verified::receive(
            &packet(&serde_json::to_vec(&m).unwrap(), b"abc")[..],
            REGISTRY
        )
        .err(),
        Some(InvalidManifest)
    );
    for id in ["a_b", "a.-b", "-bad", "a.", ""] {
        let mut m = panel();
        m.package_id = id.to_owned();
        rejects(&m, b"abc", InvalidManifest);
    }
    let mut m = panel();
    m.package_id = "0-lab.2".into();
    assert!(read(&m, b"abc").is_ok());
    m.files.clear();
    rejects(&m, b"", InvalidInventory);
    let mut m = panel();
    m.files[0].size_bytes = 0;
    rejects(&m, b"", InvalidInventory);
    let mut m = panel();
    m.files.push(item("a", "text/html", b"a"));
    rejects(&m, b"abca", InvalidInventory);
    let mut m = panel();
    m.entry = "000".into();
    m.files = (0..129)
        .map(|v| item(&format!("{v:03}"), "text/plain", b"1"))
        .collect();
    rejects(&m, b"", InvalidInventory);
    for bytes in [b" ".as_slice(), b"\xff", b"a\0b"] {
        rejects(
            &one("panel", "panel.html", "text/html", bytes),
            bytes,
            InvalidWork,
        );
    }
    rejects(
        &one("palette", "accent.txt", "text/plain", b"#aaXXbb"),
        b"#aaXXbb",
        InvalidWork,
    );
    for (extra, mime) in [
        ("extra.js", "text/plain"),
        ("extra.mjs", "text/javascript"),
        ("extra.txt", "image/png"),
    ] {
        let inner = vec![
            item("entry.mjs", "text/javascript", b"x"),
            item(extra, mime, b"y"),
        ];
        let json=serde_json::to_vec(&serde_json::json!({"packageId":"local.sample","renderers":[{"id":"only"}],"entry":"entry.mjs","files":inner})).unwrap();
        let mut m = one("skin", "skin.json", "application/json", &json);
        m.files.splice(0..0, inner);
        rejects(&m, &[b"xy".as_slice(), &json].concat(), InvalidWork);
    }
}
