//! What is never opened, against the published Python (`golden/export2_forbidden.py`).
use app_antigravity::forbidden::is_forbidden;
use serde_json::Value;

#[test]
fn golden_forbidden_paths() {
    let all: Vec<Value> =
        serde_json::from_str(include_str!("golden/forbidden.json")).expect("fixtures");
    let mut refused = 0;
    for c in &all {
        let ours = is_forbidden(c["path"].as_str().expect("a path"), c["above"] == true);
        assert_eq!(ours, c["forbidden"] == true, "{c}");
        refused += usize::from(ours);
    }
    println!("paths: {} cases, {refused} refused, 0 differ", all.len());
    assert!(refused >= 500 && all.len() - refused >= 500);
}

/// The reference's own list (`test_b11_forbidden_secret_paths_are_rejected`), and the four files that are read.
#[test]
fn sign_in_and_browser_stores_are_never_opened_and_conversations_are() {
    let home = r"C:\Users\ExampleUser\.gemini\antigravity";
    for name in [
        r"daemon\hub_01.json",
        "app_storage.json",
        "Cookies",
        "Local State",
        r"Network\Cookies",
        r"Local Storage\leveldb",
        r"Session Storage\000003.ldb",
        r"IndexedDB\data",
        "oauth_token.json",
    ] {
        assert!(is_forbidden(&format!(r"{home}\{name}"), false), "{name}");
    }
    let id = "12345678-1234-4234-8234-123456789abc";
    for name in [
        "conversation_summaries.db".to_owned(),
        format!(r"conversations\{id}.db"),
        format!(r"presence\{id}.lock"),
        format!(r"brain\{id}\.system_generated\logs\transcript_full.jsonl"),
    ] {
        for home in [home, r"D:\my tokens\Gauthier\.gemini\antigravity"] {
            assert!(!is_forbidden(&format!(r"{home}\{name}"), false), "{name}");
            assert!(!is_forbidden(&format!("{home}/{name}"), true), "{name}");
        }
    }
}

/// Windows opens these as the plain name; the reference judges the letters as they stand.
#[test]
fn differs_other_spellings_of_a_forbidden_name() {
    let home = r"C:\Users\ExampleUser\.gemini\antigravity";
    for name in [
        "Cookies.",
        "Cookies ",
        "Cookies::$DATA",
        r"Network.\data",
        r"daemon.\hub_01.json",
        r"daemon\hub_01.json::$DATA",
        r"brain\..\x.db",
        "x\0.db",
    ] {
        assert!(is_forbidden(&format!(r"{home}\{name}"), false), "{name}");
    }
    // Two dots inside a name are no step up.
    assert!(!is_forbidden(&format!(r"{home}\brain\a..b.db"), false));
    assert!(!is_forbidden(r"C:\", false) && !is_forbidden("", false));
}
