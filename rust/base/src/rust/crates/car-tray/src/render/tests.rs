use super::*;
use std::{collections::HashMap, fs};

fn compare(path: &str, a: &Value, b: &Value) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            assert_eq!(x.len(), y.len(), "{path} keys");
            for (key, v) in y {
                let s = key.as_str().unwrap();
                compare(&format!("{path}.{s}"), get(a, s), v)
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{path} length");
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                compare(&format!("{path}[{i}]"), v, w)
            }
        }
        _ if number(a).is_some() && number(b).is_some() => assert!(
            (number(a).unwrap() - number(b).unwrap()).abs() < 1e-10,
            "{path} {a:?} {b:?}"
        ),
        _ => assert_eq!(a, b, "{path}"),
    }
}
#[test]
fn surface_flags_find_both_rows_in_the_recorded_korean_table() {
    let row = include_str!("../../tests/popup.jsonl")
        .lines()
        .map(decode)
        .find(|v| text(v, "name") == "ko@1.5")
        .unwrap();
    let m = Recorded {
        table: get(&row, "table"),
        missing: Cell::new(false),
    };
    assert_eq!(m.size("title", "Codex Auto Resume", 408, false), (190, 30));
    assert_eq!(
        m.size(
            "body",
            "Codex 사용량 한도에 도달했습니다. 08:42에 이\n작업을 자동으로 재개합니다.",
            420,
            true
        ),
        (415, 52)
    );
    assert_eq!(m.metrics("name"), (18., 9.));
    assert!(!m.missing.get());
}
#[test]
fn recorded_jobs_use_their_tables_and_reject_missing_answers() {
    let mut tables = HashMap::new();
    let mut jobs = Jobs {
        tables: Value::Null,
        session: Default::default(),
    };
    let mut count = 0;
    let mut checked_missing = false;
    let mut errors = vec![];
    for row in include_str!("../../tests/popup.jsonl").lines().map(decode) {
        if !text(&row, "name").is_empty() {
            tables.insert(
                text(&row, "name").to_owned(),
                json(get(&row, "table")).unwrap(),
            );
            continue;
        }
        let key = text(&row, "id");
        let source = if text(&row, "surface") == "paint" {
            get(&row, "of")
        } else {
            &row
        };
        let table = tables.get(text(source, "table")).unwrap_or(&Json::Null);
        let mut task = json(&row).unwrap();
        task.as_object_mut().unwrap().remove("expected");
        if !checked_missing && text(&row, "surface") == "popup" {
            checked_missing = true;
            jobs.recorded(&Json::Null);
            assert!(jobs.plan(&task, &host::Table::default()).is_err())
        }
        jobs.recorded(table);
        match jobs.plan(&task, &host::Table::read(table)) {
            Ok(answer) => compare(key, &value(&answer), get(&row, "expected")),
            Err(e) => errors.push(format!("{key} {e}")),
        }
        count += 1;
    }
    assert!(checked_missing);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(count, 263)
}
#[test]
fn serve_roundtrip_creates_only_handles_and_rejects_unknown_calls() {
    let folder = std::env::temp_dir().join(format!("car-v0629-w3a-serve-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    let path = folder.join("job.json");
    let out = folder.join("out.json");
    let job = object([
        ("format", host::FORMAT.into()),
        ("serve", true.into()),
        ("frames", folder.to_string_lossy().as_ref().into()),
    ]);
    fs::write(&path, encode(&job).unwrap()).unwrap();
    let input = br#"{"id":1,"call":"open_renderer","args":{"theme":"light","design":"soft"}}
{"id":2,"call":"close","args":{"handle":1}}
{"id":3,"call":"pixels","args":{"renderer":1}}
{"id":4,"call":"unknown","args":{}}
"#;
    let mut reply = vec![];
    let mut jobs = Jobs {
        tables: Value::Null,
        session: Default::default(),
    };
    let status = host::run(&path, &out, &mut jobs, &input[..], &mut reply);
    let result = decode(&fs::read_to_string(&out).unwrap());
    fs::remove_file(path).unwrap();
    fs::remove_file(out).unwrap();
    fs::remove_dir(folder).unwrap();
    assert_eq!(status, 0);
    assert_eq!(n(get(&result, "served")), 4);
    let lines: Vec<_> = std::str::from_utf8(&reply)
        .unwrap()
        .lines()
        .map(decode)
        .collect();
    assert_eq!(n(get(get(&lines[0], "ok"), "renderer")), 1);
    assert_eq!(get(&lines[1], "ok"), &Value::Null);
    for l in &lines[2..] {
        assert!(!text(l, "error").is_empty())
    }
}

#[test]
fn file_job_resolves_the_table_inside_paint_and_reports_a_bad_sibling() {
    let rows = || include_str!("../../tests/popup.jsonl").lines().map(decode);
    let task = rows()
        .find(|v| text(v, "id") == "paint/popup/picture/en/1.5")
        .unwrap();
    let key = text(get(&task, "of"), "table");
    let table = rows().find(|v| text(v, "name") == key).unwrap();
    let mut case = json(&task).unwrap();
    case.as_object_mut().unwrap().remove("expected");
    let mut job = json(&object([("format", host::FORMAT.into())])).unwrap();
    job["tables"][key] = json(get(&table, "table")).unwrap();
    job["cases"] = Json::Array(vec![case.clone()]);
    let folder = std::env::temp_dir().join(format!("car-v0629-w3a-job-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    let path = folder.join("job.json");
    let out = folder.join("out.json");
    let mut jobs = Jobs {
        tables: Value::Null,
        session: Default::default(),
    };
    for expected in [0, 1, 2] {
        if expected == 1 {
            case["of"]["table"] = Json::Null;
            job["cases"].as_array_mut().unwrap().push(case.clone());
        }
        if expected == 2 {
            job["format"] = Json::Null
        }
        fs::write(&path, job.to_string()).unwrap();
        let code = host::run(&path, &out, &mut jobs, io::empty(), io::sink());
        assert_eq!(code, expected);
        let answer = decode(&fs::read_to_string(&out).unwrap());
        if expected == 2 {
            assert!(!text(&answer, "error").is_empty());
            continue;
        }
        let cases = list(get(&answer, "cases"));
        assert_eq!(cases.len(), 1 + expected as usize);
        compare("file", get(&cases[0], "plan"), get(&task, "expected"));
        if expected == 1 {
            assert!(!text(&cases[1], "error").is_empty())
        }
    }
    fs::remove_file(path).unwrap();
    fs::remove_file(out).unwrap();
    fs::remove_dir(folder).unwrap();
}
