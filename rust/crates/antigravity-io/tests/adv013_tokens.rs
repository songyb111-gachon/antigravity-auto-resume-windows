mod app;
mod world;
use antigravity_io::reader::tokens::{Pass, watched_homes};
use app::*;
use app_antigravity::tokens::{FILE, PASS};
use std::{collections::BTreeMap, fs};

fn day(_: f64) -> Option<String> {
    Some("2026-01-01".into())
}

#[test]
fn an_incomplete_line_waits_and_a_replacement_starts_over() {
    let app = App::new("token-lines");
    let talk = Talk::stopped(1);
    app.write(&talk);
    let desktop = app.desktop();
    let newest = || desktop.token_transcripts(None, 0.).unwrap().files.remove(0);
    let path = app.transcript(&talk.id);
    fs::write(
        &path,
        b"{\"created_at\":1,\"input_tokens\":3}\n{\"created_at\":2",
    )
    .unwrap();
    let mut known = BTreeMap::new();
    let mut pass = Pass::default();
    let first = pass.read(&newest(), &known, &day).unwrap();
    assert!(first.capped);
    assert_eq!(first.days["2026-01-01"][0], 3);
    known.insert(first.cursor.file.key.clone(), first.cursor);
    app.append(&talk.id, b",\"input_tokens\":4}\n");
    let next = pass.read(&newest(), &known, &day).unwrap();
    assert_eq!(next.days["2026-01-01"][0], 4);
    known.insert(next.cursor.file.key.clone(), next.cursor);
    let stale = newest();
    assert!(stale.file.unchanged(known.get(&stale.file.key)));
    fs::rename(&path, path.with_extension("old")).unwrap();
    fs::write(
        &path,
        b"{\"created_at\":1,\"input_tokens\":9}\n{\"created_at\":2,\"input_tokens\":8}\n",
    )
    .unwrap();
    assert!(pass.read(&stale, &known, &day).is_err());
    assert_eq!(
        pass.read(&newest(), &known, &day).unwrap().days["2026-01-01"][0],
        17
    );
}

#[test]
fn pass_and_file_bounds() {
    let app = App::new("token-budget");
    let desktop = app.desktop();
    for i in 1..=3 {
        let t = Talk::stopped(i);
        app.write(&t);
        fs::write(app.transcript(&t.id), vec![b'x'; FILE as usize + 1]).unwrap();
    }
    let mut pass = Pass::default();
    let files = desktop.token_transcripts(None, 0.).unwrap().files;
    assert_eq!(pass.remaining(), PASS);
    for (t, expected) in files.iter().zip([FILE, FILE, 0]) {
        let read = pass.read(t, &BTreeMap::new(), &day).unwrap();
        assert_eq!(read.consumed, expected);
        assert!(read.capped);
    }
    assert_eq!(pass.remaining(), 0);
}

#[test]
fn desktop_shadows_the_cli_copy_and_children_count_under_the_root() {
    let app = App::new("token-homes");
    let home = app.home();
    let cli = home.parent().unwrap().join("antigravity-cli");
    fs::create_dir_all(&cli).unwrap();
    let cases: serde_json::Value = serde_json::from_str(include_str!(
        "../../app-antigravity/tests/golden/adv013_tokens.json"
    ))
    .unwrap();
    for c in cases["homes"].as_array().unwrap() {
        if c[1] == false {
            assert_eq!(watched_homes(&home, c[0] == true).unwrap().len(), c[2]);
        }
    }
    let root = Talk::stopped(1);
    let mut child = Talk::stopped(2);
    child.over = serde_json::json!({"parent_conversation_id":root.id.as_str(),"nesting_depth":1});
    app.write(&root);
    app.write(&child);
    let mut rows = Vec::new();
    for talk in [&root, &Talk::stopped(3)] {
        let path = cli.join(app.transcript(&talk.id).strip_prefix(&home).unwrap());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"{}\n").unwrap();
        let app_antigravity::listing::Read::Row(r) =
            app_antigravity::listing::Row::read(talk.columns(), Default::default(), true)
        else {
            panic!()
        };
        rows.push(r);
    }
    let refs: Vec<_> = rows.iter().map(|r| r.as_ref()).collect();
    let all = app.desktop().token_transcripts(Some(&refs), 0.).unwrap();
    assert!(all.whole);
    assert_eq!(all.files.len(), 3);
    assert_eq!(
        all.files
            .iter()
            .filter(|t| t.file.thread == root.id.as_str() && t.file.twin.is_some())
            .count(),
        2
    );
}
