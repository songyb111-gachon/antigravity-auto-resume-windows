//! Issue #83. The inventory and junction are both stand-ins.
use car_codex::errors::Result;
use car_codex::pairing;
use car_codex::system::{System, object};
use car_machine::json::Value;

#[test]
fn the_two_options_never_confuse_the_host_with_desktop_or_the_extension() {
    let wide = Some("desktop");
    for (origin, source, table) in [
        ("Codex Desktop", "vscode", [wide; 4]),
        ("codex_work_desktop", "vscode", [wide; 4]),
        ("codex-tui", "cli", [None, Some("cli"), None, Some("cli")]),
        (
            "codex_vscode",
            "vscode",
            [None, Some("ide"), None, Some("ide")],
        ),
        (
            "vscode_agent_host",
            "vscode",
            [None, Some("agent_host"), None, Some("agent_host")],
        ),
        ("unseen", "vscode", [None, None, wide, wide]),
    ] {
        let first = object(vec![
            ("source", Value::from(source)),
            ("originator", Value::from(origin)),
        ]);
        for (mode, expected) in table.into_iter().enumerate() {
            let kinds = ["cli", "ide"]
                .into_iter()
                .filter(|_| mode & 1 != 0)
                .map(String::from)
                .collect();
            let widened = ["every_desktop"]
                .into_iter()
                .filter(|_| mode & 2 != 0)
                .map(String::from)
                .collect();
            let source = Value::from(source);
            assert_eq!(
                car_codex::eligibility::kind_of(&source, &first, &kinds, &widened).unwrap(),
                expected,
                "{origin}, mode {mode}"
            );
            assert_eq!(
                car_codex::eligibility::originator_taken(&source, &first, &kinds, &widened)
                    .unwrap(),
                expected.is_some()
            );
        }
    }
}

struct Host {
    path: String,
    junction: Option<(String, String)>,
}

impl System for Host {
    fn env(&self, name: &str) -> Option<String> {
        name.eq_ignore_ascii_case("APPDATA")
            .then(|| r"C:\Users\ExampleUser\AppData\Roaming".to_owned())
    }
    fn processes_named(&self, _names: &[&str], _families: &[&str]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn resource_users(&self, _paths: &[String]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn process_identity(&self, _pid: &Value) -> Result<Value> {
        Ok(pairing::row(
            7,
            5,
            &self.path.to_lowercase(),
            Some(42),
            None,
        ))
    }
    fn signer(&self, _path: &str) -> std::result::Result<String, Option<&'static str>> {
        Err(None)
    }
    fn own_pid(&self) -> i64 {
        4242
    }
    fn monotonic(&self) -> f64 {
        1000.0
    }
    fn resolve(&self, text: &str) -> Option<String> {
        self.junction
            .as_ref()
            .map(|(from, to)| match text.strip_prefix(from.as_str()) {
                Some(rest) => format!("{to}{rest}"),
                None => text.to_owned(),
            })
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _family: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
}

#[test]
fn only_the_cache_written_or_resolved_and_the_same_process() {
    for code in ["Code", "Code - Insiders"] {
        let root =
            format!(r"C:\Users\ExampleUser\AppData\Roaming\{code}\agent-host\sdk-cache\codex");
        let suffix = r"\0.167.0\win32-x64\node_modules\@openai\codex-win32-x64\vendor\x86_64-pc-windows-msvc\bin\codex.exe";
        let exe = format!("{root}{suffix}");
        for (path, allowed) in [
            (exe.clone(), true),
            (format!(r"D:\SDK{suffix}"), true),
            (exe.replace("agent-host", "agent-host-x"), false),
            (exe.replace("sdk-cache", "sdk-cache2"), false),
            (exe.replace("ExampleUser", "OtherUser"), false),
            (exe.replace("0.167.0", ".."), false),
            (exe.replace("codex.exe", "node.exe"), false),
        ] {
            let host = Host {
                path: path.clone(),
                junction: Some((root.clone(), r"D:\SDK".into())),
            };
            assert_eq!(
                pairing::agent_host_version(&host, &path).as_deref(),
                allowed.then_some("0.167.0")
            );
            let rows = [pairing::row(7, 5, &path, Some(42), None)];
            for created in [41, 42] {
                let user = object(vec![
                    ("pid", Value::from(7)),
                    ("created", Value::from(created)),
                ]);
                assert_eq!(
                    pairing::session_kind(&host, Some(&rows), &user, "other").unwrap(),
                    allowed && created == 42,
                    "{path}"
                );
            }
        }
    }
}

#[test]
fn a_host_origin_or_a_saved_workspace_profile_requires_vscode() {
    let path =
        std::env::temp_dir().join(format!("car-v0629-agentwin-{}.jsonl", std::process::id()));
    for (origin, profile, expected) in [
        ("vscode_agent_host", ":workspace", true),
        ("Codex Desktop", "vscode-workspace", true),
        ("codex_vscode", "vscode-workspace-read-only", true),
        ("codex-tui", "vscode-workspace-network", true),
        ("codex_vscode", ":workspace", false),
    ] {
        let raw = format!(
            r#"{{"type":"session_meta","payload":{{"originator":"{origin}"}}}}
{{"type":"turn_context","payload":{{"active_permission_profile":{{"id":"{profile}"}}}}}}
{{"type":"event_msg","payload":{{"message":"vscode-workspace"}}}}
"#
        );
        std::fs::write(&path, &raw).unwrap();
        let verdict = car_codex::rollout::requires_vscode(path.to_str().unwrap());
        let after = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(verdict, Some(expected), "{origin} {profile}");
        assert_eq!(after, raw);
    }
}

/// Of 104 conversation files on one PC, 36 held a line over MAX_ITEM_BYTES - a picture - and one was over a gigabyte.
/// None of that says anything of where a conversation can run, and none of it may keep an ordinary one back.
#[test]
fn a_picture_a_cut_line_or_a_long_conversation_keeps_nothing_back() {
    let meta = |origin: &str| {
        format!("{{\"type\":\"session_meta\",\"payload\":{{\"originator\":\"{origin}\"}}}}\n")
    };
    let context = |id: &str| {
        format!(
            "{{\"type\":\"turn_context\",\"payload\":{{\"active_permission_profile\":{{\"id\":\"{id}\"}}}}}}\n"
        )
    };
    let app = meta("Codex Desktop");
    let (plain, only) = (context(":workspace"), context("vscode-workspace"));
    let picture = format!(
        "{{\"type\":\"response_item\",\"payload\":{{\"image\":\"{}\"}}}}\n",
        "A".repeat(car_codex::values::MAX_ITEM_BYTES + 200_000)
    );
    // More than the part of the file that is read first.
    let long = format!(
        "{{\"type\":\"event_msg\",\"pad\":\"{}\"}}\n",
        "b".repeat(900_000)
    )
    .repeat(6);
    let cut = "{\"type\":\"turn_context\",\"payl";
    for (name, body, expected) in [
        ("picture", format!("{app}{plain}{picture}"), Some(false)),
        ("picture-only", format!("{app}{only}{picture}"), Some(true)),
        ("cut", format!("{app}{plain}{cut}"), Some(false)),
        ("cut-only", format!("{app}{only}{cut}"), Some(true)),
        (
            "damaged",
            format!("{app}{plain}no \"turn_context\" here\n"),
            Some(false),
        ),
        ("long", format!("{app}{plain}{long}"), Some(false)),
        ("long-only", format!("{app}{only}{long}"), Some(true)),
        (
            "long-host",
            format!("{}{long}", meta("vscode_agent_host")),
            Some(true),
        ),
        ("left", format!("{app}{only}{plain}"), Some(false)),
        ("entered", format!("{app}{plain}{only}"), Some(true)),
        ("no-turn", app.clone(), Some(false)),
        ("empty", String::new(), None),
        ("no-first-line", format!("{plain}{only}"), Some(true)),
    ] {
        let path = std::env::temp_dir().join(format!(
            "car-v0629-agentwin-{name}-{}.jsonl",
            std::process::id()
        ));
        std::fs::write(&path, body).unwrap();
        let verdict = car_codex::rollout::requires_vscode(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(verdict, expected, "{name}");
    }
    assert_eq!(
        car_codex::rollout::requires_vscode(r"C:\no-such-folder\rollout.jsonl"),
        None
    );
}
