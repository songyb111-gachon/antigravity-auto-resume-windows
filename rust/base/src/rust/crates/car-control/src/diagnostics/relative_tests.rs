use super::Redactor;

#[test]
fn reports_hide_whole_relative_names_and_keep_the_error() {
    let redact = Redactor {
        key: vec![0; 16],
        user: None,
    };
    for (line, expected) in [
        (
            "open 'Acme Users' Files/Report.docx Alice Smith.txt' failed",
            "open '<path>' failed",
        ),
        (
            "open 'Acme Clients/Project.txt' failed 3/5",
            "open '<path>' failed 3/5",
        ),
        (
            "open 'Acme Clients/Project.docx Alice Smith.txt' failed",
            "open '<path>' failed",
        ),
        (
            r#"open "Acme Clients\Project.docx Alice Smith.txt" failed"#,
            r#"open "<path>" failed"#,
        ),
        (
            "open 'Acme Clients/Users' Files.docx Alice Smith.txt' failed",
            "open '<path>' failed",
        ),
        (
            "open 'C%3A%5CAcme Clients%5CAlice Smith.txt' failed",
            "open '<path>' failed",
        ),
        (
            "open '/Acme Clients/Alice Smith.txt' failed",
            "open '<path>' failed",
        ),
        (
            "open 'Clients/Project.docx Alice Smith.txt' failed",
            "open '<path>' failed",
        ),
        (
            r#"open "Clients\Project.docx Alice Smith.txt" failed"#,
            r#"open "<path>" failed"#,
        ),
        (
            "open 'Clients/Project failed O'Neil.txt' HTTP 503",
            "open '<path>' HTTP 503",
        ),
        (
            r#"open "Clients/Project is locked.txt" failed"#,
            r#"open "<path>" failed"#,
        ),
        (
            "open Clients/Project.docx failed 3/5",
            "open <path> failed 3/5",
        ),
        (
            "open 'Clients/Project.txt' failed 3/5",
            "open '<path>' failed 3/5",
        ),
        (
            "open 'Clients/Project.docx Alice.txt' thread/queue/add refused",
            "open '<path>' thread/queue/add refused",
        ),
        (
            "open 'Clients/Users' Files.docx Alice.txt' failed",
            "open '<path>' failed",
        ),
        ("failed: Clients/Project Phoenix.txt", "failed: <path>"),
        (
            "open Clients/Project Phoenix.docx failed HTTP 503",
            "open <path> failed HTTP 503",
        ),
        (
            r"Clients\Project Phoenix final.txt: denied",
            "<path>: denied",
        ),
        ("Clients/Project Phoenix", "<path>"),
        ("Clients/Project O'Neil final.txt", "<path>"),
        ("Clients/Project (new) Phoenix.txt", "<path>"),
        (
            "Clients/Project Phoenix.txt. Retry later",
            "<path>. Retry later",
        ),
        ("Clients/Project Phoenix\ttry 3/5", "<path>\ttry 3/5"),
        ("Clients/Project Phoenix | try 3/5", "<path> | try 3/5"),
        (
            "Clients/Project Phoenix: denied\nnext",
            "<path>: denied\nnext",
        ),
        ("Clients/Project Phoenix is locked", "<path> is locked"),
        (
            "Clients/Project Phoenix thread/queue/add refused",
            "<path> thread/queue/add refused",
        ),
        ("Clients/Project Phoenix 3/5", "<path> 3/5"),
        (
            "Clients/Project Phoenix/Final draft.tar.gz, retry",
            "<path>, retry",
        ),
        ("'Clients/Project Phoenix' failed", "'<path>' failed"),
        (
            r#"{"error":"open Clients/Project Phoenix.txt failed"}"#,
            r#"{"error":"open <path> failed"}"#,
        ),
        ("open Clients/notes failed", "open <path> failed"),
        (
            "thread/queue/add refused (-32600), try 3/5",
            "thread/queue/add refused (-32600), try 3/5",
        ),
        (
            "passes its local checks (`codex queue` still offers --thread/--message).",
            "passes its local checks (`codex queue` still offers --thread/--message).",
        ),
        ("--thread/--message/Ana", "<path>"),
        ("--thread/--file", "<path>"),
        ("read/write failed", "read/write failed"),
        (
            "account/rateLimits/read: timed out",
            "account/rateLimits/read: timed out",
        ),
    ] {
        assert_eq!(redact.report_text(line), expected, "{line}");
    }
}

#[test]
fn truncated_operation_is_safe() {
    let r = Redactor {
        key: vec![0; 16],
        user: None,
    };
    let line = r#"{"error":"open Acme Clients/Report.txt failed"}"#;
    for end in 0..=line.len() {
        r.report_text(&line[..end]);
    }
}

#[test]
fn quoted_folder_punctuation() {
    let r = Redactor {
        key: vec![0; 16],
        user: None,
    };
    for symbol in ",;[]+=&'(){}#\x60".chars() {
        for slash in ['/', '\\'] {
            let line =
                format!(r#"open "Acme{symbol}Clients{slash}Project.docx Alice Smith.txt" failed"#);
            assert_eq!(r.report_text(&line), r#"open "<path>" failed"#, "{line}");
        }
    }
}

#[test]
fn json_inside_a_string_is_no_folder() {
    let r = Redactor {
        key: vec![0; 16],
        user: None,
    };
    for (line, expected) in [
        // What opens the inner JSON stays, and what it says is read as its own text.
        (
            r#"{"detail":"{\"mail\":\"alice\u0040example.org\"}"}"#,
            r#"{"detail":"{\"mail\":\"<email>\"}"}"#,
        ),
        (
            r#"{"detail":"refused [{\"code\":5}, \"later\"]"}"#,
            r#"{"detail":"refused [{\"code\":5}, \"later\"]"}"#,
        ),
        (
            r#"{"detail":"{\"at\":\"Acme (old)\\North\"}"}"#,
            r#"{"detail":"{\"at\":\"<path>\"}"}"#,
        ),
        (
            r#"{"detail":"{\"at\":\"Acme (old)/North\"}"}"#,
            r#"{"detail":"{\"at\":\"<path>\"}"}"#,
        ),
        // A folder that ends in its own separator is still one.
        (r#"open "Acme (old)\" failed"#, r#"open "<path>\" failed"#),
    ] {
        assert_eq!(r.report_text(line), expected, "{line}");
    }
}
