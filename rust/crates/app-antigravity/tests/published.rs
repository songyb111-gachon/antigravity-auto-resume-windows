//! Consistency of the published 0.1.0 to 0.1.4 fixtures with what `app-antigravity` already reads:
//! relay documents, plugin files, home keys, and markers.
use app_antigravity::{
    delivery::{find_markers, is_marker},
    readiness::plugin::{Edition, PluginCopy, PluginFolder, bound_home, plugin_copy},
    relay::{
        Meaning, Outcome,
        document::{
            BeatFile, Identity, RESULT_FORMAT, RelayStatus, Request, read_object, relay_status,
        },
        name::{self, FileKind, Folder, HomeKind, Reservation},
        seen::Kept,
    },
    task,
};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

const TAGS: [&str; 5] = ["v0.1.0", "v0.1.1", "v0.1.2", "v0.1.3", "v0.1.4"];
/// The releases with an advanced edition: their sample is that edition.
const WITH_ADVANCED: [&str; 3] = ["v0.1.2", "v0.1.3", "v0.1.4"];
const MAX_FIXTURE_BYTES: u64 = 1_000_000;

fn fixture_root(tag: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
        .join("published")
        .join(tag)
}

fn read_bytes(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

fn read_json(path: &Path) -> Value {
    let raw = read_bytes(path);
    serde_json::from_slice(&raw)
        .unwrap_or_else(|e| panic!("failed to parse JSON {}: {e}", path.display()))
}

fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display())) {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            walk_files(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

#[test]
fn published_fixtures_have_no_wal_and_stay_under_one_megabyte() {
    for tag in TAGS {
        let root = fixture_root(tag);
        let mut files = Vec::new();
        walk_files(&root, &mut files);
        assert!(!files.is_empty(), "{tag} has no files");
        let mut total = 0u64;
        for file in &files {
            let name = file
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            assert!(
                !name.ends_with("-wal") && !name.ends_with("-shm") && !name.ends_with("-journal"),
                "unexpected SQLite sidecar in {tag}: {}",
                file.display()
            );
            total += fs::metadata(file).expect("metadata").len();
        }
        assert!(
            total < MAX_FIXTURE_BYTES,
            "{tag} fixture is {total} bytes, past {MAX_FIXTURE_BYTES}"
        );
        for required in [
            "facts.json",
            "home-logs/.owned-by-antigravity-auto-resume",
            "home-config/once-words.json",
            ".owned-by-antigravity-auto-resume",
            "home-config/state.sql",
            "home-config/settings.json",
            "home-config/.owned-by-antigravity-auto-resume",
        ] {
            assert!(root.join(required).is_file(), "{tag} missing {required}");
        }
        if WITH_ADVANCED.contains(&tag) {
            for required in [
                "home-config/advanced/advanced.sql",
                "home-config/advanced/.owned-by-antigravity-auto-resume",
            ] {
                assert!(root.join(required).is_file(), "{tag} missing {required}");
            }
        }
    }
}

#[test]
fn published_home_keys_and_project_keys_match_app_antigravity() {
    for tag in TAGS {
        let facts = read_json(&fixture_root(tag).join("facts.json"));
        let paths = &facts["example_paths"];
        let desktop_lower = paths["desktop"]
            .as_str()
            .expect("desktop path")
            .to_ascii_lowercase();
        let cli_lower = paths["cli"]
            .as_str()
            .expect("cli path")
            .to_ascii_lowercase();
        let workspace = paths["workspace"].as_str().expect("workspace path");

        let keys = &facts["home_keys"];
        assert_eq!(
            name::home_key(HomeKind::Relay, &desktop_lower),
            keys["desktop_relay"]["value"].as_str().unwrap(),
            "{tag} desktop relay home key"
        );
        assert_eq!(
            name::home_key(HomeKind::Record, &desktop_lower),
            keys["desktop_record"]["value"].as_str().unwrap(),
            "{tag} desktop record home key"
        );
        assert_eq!(
            name::home_key(HomeKind::Cli, &cli_lower),
            keys["cli_record"]["value"].as_str().unwrap(),
            "{tag} cli home key"
        );
        assert_eq!(
            task::project_key(None, Some(workspace)).as_deref(),
            keys["project_key"]["value"].as_str(),
            "{tag} project key"
        );
        // The second-home record in the store carries agy's key; standard desktop records carry the desktop key.
        let cli_key = keys["cli_record"]["value"].as_str().unwrap();
        let desktop_key = keys["desktop_record"]["value"].as_str().unwrap();
        let records = facts["store"]["records"]["items"]
            .as_array()
            .expect("records");
        assert!(
            records
                .iter()
                .any(|r| r["home_key"].as_str() == Some(cli_key)),
            "{tag} has no record for agy's home key"
        );
        assert!(
            records
                .iter()
                .any(|r| r["home_key"].as_str() == Some(desktop_key)),
            "{tag} has no record for desktop's home key"
        );
    }
}

#[test]
fn published_markers_and_attempt_files_match_app_antigravity() {
    for tag in TAGS {
        let root = fixture_root(tag);
        let facts = read_json(&root.join("facts.json"));
        let records = facts["store"]["records"]["items"]
            .as_array()
            .expect("records");
        assert_eq!(
            records.len(),
            if WITH_ADVANCED.contains(&tag) { 36 } else { 35 }
        );
        let states: std::collections::BTreeSet<_> = records
            .iter()
            .map(|r| r["state"].as_str().unwrap())
            .collect();
        assert_eq!(states.len(), 26, "{tag} writable states");
        for row in records {
            let marker = row["marker"].as_str().expect("marker");
            let key = row["interruption_id"].as_str().unwrap();
            assert_eq!(marker, format!("[antigravity-auto-resume:{}]", &key[..16]));
            assert!(is_marker(marker), "{tag} invalid marker {marker}");
            assert_eq!(find_markers(marker), Some(vec![marker.to_owned()]));
        }
        let attempt = &facts["relay"]["attempt_marker"];
        let key = attempt["interruption_id"]
            .as_str()
            .expect("interruption_id");
        let submitted = attempt["submitted_at"].as_f64().expect("submitted_at");
        let expected_file = attempt["file"].as_str().expect("attempt file");
        let reservation = Reservation::new(key, submitted).expect("reservation");
        assert_eq!(
            reservation.marker_file(),
            expected_file,
            "{tag} reservation"
        );
        assert_eq!(
            name::attempt_file(key, submitted).as_deref(),
            Some(expected_file),
            "{tag} attempt_file"
        );
        assert!(
            root.join("relay")
                .join("claims")
                .join(expected_file)
                .is_file(),
            "{tag} missing attempt marker file {expected_file}"
        );
    }
}

#[test]
fn published_relay_documents_parse_and_agree_with_facts() {
    for tag in TAGS {
        let root = fixture_root(tag);
        let facts = read_json(&root.join("facts.json"));
        let now = facts["now"].as_f64().expect("now");
        let version = facts["version"].as_str().expect("version");
        let relay_key = facts["home_keys"]["desktop_relay"]["value"]
            .as_str()
            .unwrap();

        // Heartbeat
        let beat_raw = read_bytes(&root.join("relay/heartbeat.json"));
        let status = relay_status(BeatFile::Read(&beat_raw), now);
        let RelayStatus::On(beat) = status else {
            panic!("{tag} expected live heartbeat, got {status:?}");
        };
        assert_eq!(
            beat.version.as_deref(),
            Some(version),
            "{tag} heartbeat version"
        );
        assert_eq!(
            Identity::read(&facts["relay"]["status"]["identity"]),
            Some(beat.identity),
            "{tag} heartbeat identity"
        );
        let later = WITH_ADVANCED.contains(&tag);
        assert_eq!(beat.takes_records, later, "{tag} takes_records");
        assert_eq!(beat.takes_model, later, "{tag} takes_model");

        // Pending requests in relay/requests/
        let req_dir = root.join("relay/requests");
        let mut req_ids = Vec::new();
        let mut saw_model = false;
        for entry in fs::read_dir(&req_dir).expect("requests dir") {
            let path = entry.expect("entry").path();
            let fname = path.file_name().unwrap().to_str().unwrap().to_owned();
            assert_eq!(
                name::file_kind(Folder::Requests, &fname),
                Some(FileKind::Request)
            );
            let id = fname.strip_suffix(".json").unwrap();
            let raw = read_bytes(&path);
            let req = Request::read(Some(&raw), id, now)
                .unwrap_or_else(|e| panic!("{tag} Request::read failed for {fname}: {e:?}"));
            assert_eq!(req.id(), id);
            assert_eq!(req.relay(), beat.identity);
            let markers = find_markers(req.text()).expect("markers");
            assert_eq!(markers.len(), 1, "{tag} request {id} must carry one marker");
            let doc = req.document();
            assert_eq!(doc["target_home_key"].as_str(), Some(relay_key));
            assert_eq!(
                Some(&doc),
                read_object(&raw).as_ref(),
                "{tag} request round-trip {id}"
            );
            if req.model().is_some() {
                assert_eq!(req.model(), Some("claude-sonnet-4-5"));
                saw_model = true;
            }
            let rows = facts["store"]["records"]["items"].as_array().unwrap();
            let row = rows
                .iter()
                .find(|row| row["marker"] == markers[0])
                .expect("known marker");
            assert_eq!(row["thread_id"], doc["conversation_id"]);
            assert_eq!(row["state"], "submitting");
            assert_eq!(row["submitted_at"], row["last_claim_at"]);
            assert!(row["submitted_at"].is_number());
            assert!(req.record_claim().is_none());
            req_ids.push(id.to_owned());
        }
        req_ids.sort();
        let mut expected_reqs: Vec<String> = facts["relay"]["pending_request_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        expected_reqs.sort();
        assert_eq!(req_ids, expected_reqs, "{tag} pending request ids");
        assert_eq!(saw_model, later, "{tag} model request presence");

        // Handled results in relay/results/ and claim markers in relay/claims/
        let handled = &facts["relay"]["handled_request_ids"];
        for (kind, expected_outcome, expected_meaning) in [
            ("sent", Outcome::Sent, Meaning::Accepted),
            ("expired", Outcome::Expired, Meaning::NotStarted),
        ] {
            let id = handled[kind].as_str().unwrap();
            let res_file = format!("{id}.json");
            assert_eq!(
                name::file_kind(Folder::Results, &res_file),
                Some(FileKind::Result)
            );
            let res = read_object(&read_bytes(&root.join("relay/results").join(&res_file)))
                .expect("result object");
            assert_eq!(res["format"].as_str(), Some(RESULT_FORMAT));
            assert_eq!(res["request_id"].as_str(), Some(id));
            assert_eq!(Identity::read(&res["relay_identity"]), Some(beat.identity));
            assert_eq!(res["target_home_key"].as_str(), Some(relay_key));
            let parsed = Outcome::from_receipt(res["outcome"].as_str().unwrap()).expect("outcome");
            assert_eq!(parsed, expected_outcome, "{tag} {kind} outcome");
            assert_eq!(parsed.meaning(), expected_meaning, "{tag} {kind} meaning");
            assert_eq!(name::file_kind(Folder::Claims, id), Some(FileKind::Marker));
            assert!(
                root.join("relay/claims").join(id).is_file(),
                "{tag} claim marker {id}"
            );
        }

        // home-config/relay-seen.json
        let seen_raw = read_bytes(&root.join("home-config/relay-seen.json"));
        let kept = Kept::read(&seen_raw).expect("relay-seen");
        assert_eq!(kept.code_version.as_deref(), Some(version));
        assert_eq!(kept.last_seen_version.as_deref(), Some(version));
        assert_eq!(kept.updated_from, None);
        assert!(!kept.unseen_after_update);
        assert_eq!(
            kept.document(),
            facts["config_files"]["relay_seen"]["value"]
        );
    }
}

#[test]
fn published_plugin_files_parse_with_app_antigravity() {
    for tag in TAGS {
        let root = fixture_root(tag);
        let facts = read_json(&root.join("facts.json"));
        let plugin_dir = root.join("plugin/antigravity-auto-resume");
        let plugin_json = read_bytes(&plugin_dir.join("plugin.json"));
        let sidecar_json = read_bytes(&plugin_dir.join("sidecars/relay/sidecar.json"));

        let home = bound_home(&sidecar_json).expect("bound_home");
        assert_eq!(home, facts["example_paths"]["home"].as_str().unwrap());
        assert_eq!(home, facts["relay"]["plugin_bound_home"].as_str().unwrap());

        let expected = if WITH_ADVANCED.contains(&tag) {
            Edition::Advanced
        } else {
            Edition::Standard
        };
        assert_eq!(
            plugin_copy(
                PluginFolder::There {
                    plugin_json: Some(&plugin_json),
                    sidecar_json: Some(&sidecar_json),
                    same_home: Some(true),
                },
                expected,
            ),
            PluginCopy::Present {
                edition: expected,
                matches: true
            },
            "{tag} plugin_copy match"
        );
        assert_eq!(
            plugin_copy(
                PluginFolder::There {
                    plugin_json: Some(&plugin_json),
                    sidecar_json: Some(&sidecar_json),
                    same_home: Some(false),
                },
                expected,
            ),
            PluginCopy::OtherInstallation(expected),
            "{tag} plugin_copy other installation"
        );
    }
}
