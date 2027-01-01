use super::*;
use std::{os::windows::process::CommandExt, process::Command};

fn tagged(tag: &str, name: &str) -> Vec<u8> {
    let prefix = if name.starts_with("skills/antigravity-auto-resume-advanced/") {
        "advanced/"
    } else if name.starts_with("skills/") {
        ""
    } else {
        "antigravity-plugin/"
    };
    let output = Command::new("git")
        .current_dir(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .nth(3)
                .unwrap(),
        )
        .args([
            "--no-optional-locks",
            "show",
            &format!("{tag}:{prefix}{name}"),
        ])
        .creation_flags(0x08000000)
        .output()
        .unwrap();
    assert!(output.status.success(), "{tag} {name}");
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
        .replace('\n', "\r\n")
        .into_bytes()
}

#[test]
fn every_stable_release_and_edition() {
    let rows: Value =
        serde_json::from_str(include_str!("../../../../fixtures/published/plugins.json")).unwrap();
    let catalog = payload::originals(
        Path::new(rows["home"].as_str().unwrap()),
        Path::new(rows["plugin"].as_str().unwrap()),
    )
    .unwrap();
    let mut count = 0;
    for (facts, known) in rows["plugins"].as_array().unwrap().iter().zip(catalog) {
        let tag = facts["tag"].as_str().unwrap();
        if tag.contains('-') {
            continue;
        }
        assert_eq!(facts["files"], serde_json::json!(known));
        let c = Case::new();
        let edition = if facts["edition"] == "advanced" {
            Advanced
        } else {
            Standard
        };
        let target = c.site.target();
        let mut files = payload::python(
            Path::new(&c.home.to_str().unwrap().to_uppercase()),
            &target,
            edition,
        )
        .unwrap();
        // The fixtures keep hashes. Only the three rendered documents depend
        // on the scratch paths. Fetch the fixed bytes from the same local tag.
        for (key, bytes) in &mut files {
            match key.as_str() {
                "hooks.json" | "sidecars/relay/sidecar.json" => (),
                "mcp_config.json" => {
                    if matches!(tag, "v0.1.0" | "v0.1.1") {
                        *bytes = String::from_utf8(bytes.clone())
                            .unwrap()
                            .replace("\"resume\":", "\"auto-resume\":")
                            .into_bytes();
                    }
                }
                "plugin.json" if edition == Advanced => {
                    let mut row = document(&tagged(tag, key)).unwrap();
                    row["displayName"] =
                        format!("{} Advanced", row["displayName"].as_str().unwrap()).into();
                    *bytes = (serde_json::to_string_pretty(&row).unwrap() + "\n")
                        .replace('\n', "\r\n")
                        .into_bytes();
                }
                _ => *bytes = tagged(tag, key),
            }
        }
        put(&target, &files);
        c.stage(edition);
        c.run(Check(Some(edition), false))
            .unwrap_or_else(|e| panic!("{tag} {edition:?} {e}"));
        c.run(Publish(edition, false, ID)).unwrap();
        assert!(target.join("scripts/on_stop.exe").exists());
        c.run(Restore(ID)).unwrap();
        assert_eq!(tree(&target), files);
        c.run(Remove).unwrap();
        assert!(!target.exists());
        count += 1;
    }
    assert_eq!(count, 8);
}
