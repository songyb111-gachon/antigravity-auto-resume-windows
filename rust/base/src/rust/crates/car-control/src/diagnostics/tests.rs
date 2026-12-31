//! The diagnostics' own tests, beside the file they hold.

use super::Redactor;

fn log_line(line: &str) -> String {
    Redactor {
        key: vec![0; 16],
        user: Some("ExampleUser\u{130}".into()),
    }
    .text(line)
}

#[test]
fn username_with_dotted_capital_i() {
    assert_eq!(log_line("account=exampleuseri"), "account=<user>");
}

#[test]
fn quoted_path_with_spaces() {
    let line = log_line(r#"cannot open "D:\Example Files\Private\notes.txt""#);
    assert!(
        line.contains("<path>") && !line.contains("Private"),
        "{line}"
    );
}

#[test]
fn apostrophe_in_mailbox() {
    let line = log_line("address=private'box@example.com");
    assert_eq!(line, "address=<email>");
}

#[test]
fn relative_paths_use_either_separator() {
    assert_eq!(log_line("Clients/Acme/plan.txt"), "<path>");
    assert_eq!(log_line("원본/개인/기록.jsonl: denied"), "<path>: denied");
    for path in [
        r"Clients\Acme\plan.txt",
        "Clients/Acme/plan.txt",
        r"Clients/Acme\plan.txt",
        "Clients/notes",
    ] {
        assert_eq!(
            log_line(&format!("open {path} failed")),
            "open <path> failed",
            "{path}"
        );
    }
}

#[test]
fn whole_paths_and_names() {
    let redact = Redactor {
        key: vec![0; 16],
        user: Some("Example Person".into()),
    };
    for (line, expected) in [
        (
            r"C:\Users\Example Person\Documents\Secret Plan\notes.txt",
            "<path>",
        ),
        (
            r"open c:/Users/EXAMPLE person/Private File.txt",
            "open <path>",
        ),
        (
            r"C:\a b\c.txt: Access is denied. (os error 5)",
            "<path>: Access is denied. (os error 5)",
        ),
        (r"\\?\C:\Example Folder\first draft.txt", "<path>"),
        (
            r"\\?\UNC\ExampleHost\Team Files\Plan A.txt: failed",
            "<path>: failed",
        ),
        (r"\\ExampleHost\Team Files\Plan A.txt", "<path>"),
        (r"//ExampleHost/Team Files/Plan A.txt", "<path>"),
        (
            r#"from "C:\a b\x" to '\\ExampleHost\share name\y' failed"#,
            r#"from "<path>" to '<path>' failed"#,
        ),
        (
            r#"open "C:\Example O'Neil\final copy.txt": denied"#,
            r#"open "<path>": denied"#,
        ),
        (
            r"C:\a b\one.txt D:/c d/two.txt: failed",
            "<path> <path>: failed",
        ),
        (
            r#"{"a":"C:\\Users\\Example Person\\my file","b":"\\\\host\\a b\\c"}"#,
            r#"{"a":"<path>","b":"<path>"}"#,
        ),
        (
            "open C:\\a b\\last file\r\nEXAMPLE PERSON\nnext",
            "open <path>\r\n<user>\nnext",
        ),
        ("Example Person", "<user>"),
        ("a@example.org+box@example.net", "<email><email>"),
        (
            "account=exAMPle perSON and Example PERSON",
            "account=<user> and <user>",
        ),
        (
            r"Example person opened C:\Users\Example Person\my file",
            "<user> opened <path>",
        ),
        (r"C:\Users\example'box@example.com\my notes.txt", "<path>"),
        (
            r"'D:\Team's Files\Example O'Neil\notes.txt' failed",
            "'<path>' failed",
        ),
        (r#"open "D:\unfinished path\last file"#, r#"open "<path>"#),
        (r"read C:\Team Files\my notes.txt and more", "read <path>"),
        (
            "private'box@example.com and a+b@example.org",
            "<email> and <email>",
        ),
    ] {
        assert_eq!(redact.text(line), expected, "{line}");
    }
}

#[test]
fn apostrophe_before_a_space_in_a_quoted_path() {
    for (line, expected) in [
        (r"open 'D:\Users' Files\Secret\notes.txt'", "open '<path>'"),
        (r"open 'D:\Parents' Photos'", "open '<path>'"),
        (
            r"open 'D:\Parents' Photos\x.txt': denied",
            "open '<path>': denied",
        ),
        (
            r"open 'D:\\Users' Files\\Team's\\notes.txt' failed",
            "open '<path>' failed",
        ),
        (
            r"open 'd:/Users' Files/Secret/n.txt' failed",
            "open '<path>' failed",
        ),
        (r"'D:\Users' Files's\Secret'", "'<path>'"),
        (r"from 'C:\a b' to C:\c d", "from '<path>' to <path>"),
        (r"'C:\a b' and name 'foo' ok", "'<path>' and name 'foo' ok"),
        (r"('C:\a b','C:\c d')", "('<path>','<path>')"),
        (
            r"'C:\a b' failed, it isn't there",
            "'<path>' failed, it isn't there",
        ),
        ("'C:\\Users' a\nnext 'x'", "'<path>' a\nnext 'x'"),
    ] {
        assert_eq!(log_line(line), expected, "{line}");
    }
}

#[test]
fn username_overlapping_a_path_lead() {
    // The last letter of a name followed by a colon and a backslash also
    // looks like a drive. Replacing that drive first would expose the prefix.
    let redact = Redactor {
        key: vec![0; 16],
        user: Some("Example Person".into()),
    };
    assert_eq!(
        redact.text(r"EXAMPLE PERSON:\folder name\notes.txt"),
        "<user>"
    );
}

#[test]
fn aliases_survive_next_to_paths() {
    let redact = Redactor {
        key: vec![0; 16],
        user: Some("thread".into()),
    };
    let id = "0a1b2c3d-0001-7000-8000-000000000001";
    let key = "abcdef123456";
    assert_eq!(
        redact.text(&format!(r#""D:\Example Folder" {id} {key}"#)),
        format!(
            r#""<path>" {} {}"#,
            redact.alias_text(id, "thread"),
            redact.alias_text(key, "record")
        )
    );
}

#[test]
fn random_paths_leave_no_component() {
    let names = [
        "Secret Plan",
        "Example Person",
        "Team Files",
        "Draft Copy",
        "Example Notes",
    ];
    let roots = [
        r"C:\",
        r"\\?\D:\",
        r"\\ExampleHost\",
        "d:/",
        "//ExampleHost/",
    ];
    let mut seed = 0x0629_u32;
    let mut pick = |count| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed as usize >> 8) % count
    };
    for _ in 0..512 {
        let root = roots[pick(roots.len())];
        let separator = if root.ends_with('/') { "/" } else { "\\" };
        let components: Vec<_> = (0..2 + pick(6)).map(|_| names[pick(names.len())]).collect();
        let path = format!("{root}{}.txt", components.join(separator));
        let line = match pick(4) {
            0 => format!("open {path}"),
            1 => format!("'{path}' failed"),
            2 => format!("\"{}\"", path.replace('\\', "\\\\")),
            _ => format!("{path}: access denied"),
        };
        let text = log_line(&line);
        assert!(
            names
                .iter()
                .flat_map(|name| name.split_whitespace())
                .all(|part| !text.contains(part)),
            "{line} became {text}"
        );
    }
}
