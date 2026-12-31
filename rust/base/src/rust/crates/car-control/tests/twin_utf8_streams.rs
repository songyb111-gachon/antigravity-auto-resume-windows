//! Rust twin of the two checks seat amend dropped on the Rust core (tests/tag_amendments.json class W-d; DECISIONS.md
//! "Two maintainer answers", 2026-12-01): tests/test_single_rules.py Utf8Tests
//! `test_the_mcp_server_states_it_on_both_streams_and_tolerates_only_a_missing_method` and tests/test_bridge_encoding.py
//! `test_the_window_and_the_panel_agree_on_the_encoding`. Python's front ends `reconfigure` their streams to UTF-8 (output
//! with "\n" line ends; the MCP server's input keeping its own newline handling, the bridge's taking "\n"), which the tag
//! tests watch on stand-in stream objects. The Rust core has no text streams to reconfigure: its two servers read and
//! write bytes. The behaviour held is what the reconfiguring is for: what each writes is UTF-8 whatever the console's code
//! page, every line ends "\n" alone, the MCP server reads a "\r\n" or a lone "\r" line as its line (universal newlines,
//! as the reference's input keeps them), and the bridge reads UTF-8 input. Not held and not faked (seat heldfix, a
//! RETIRED candidate): the tag's refusal checks - an output with no `reconfigure` leaves the input alone, a ValueError
//! or OSError from it raises - as no Rust stream can lack the method or refuse it, and the Rust core sets no console
//! code page whose failure could stand in for them.

mod twin_common;

use car_control::bridge;
use car_control::mcp::Server;

fn lines(output: &[u8]) -> Vec<String> {
    let text = String::from_utf8(output.to_vec()).expect("what a server writes is UTF-8");
    assert!(!text.contains('\r'), "a line ends \n alone: {text:?}");
    assert!(text.ends_with('\n'));
    text.lines().map(str::to_owned).collect()
}

#[test]
fn the_mcp_server_writes_utf8_lines_and_reads_a_crlf_line_as_its_line() {
    let made = twin_common::made("utf8-mcp");
    let input = "{\"jsonrpc\": \"2.0\", \"id\": \"한국어-é-日本\", \"method\": \"ping\"}\r\n\
                 {\"jsonrpc\": \"2.0\", \"id\": 2, \"method\": \"ping\"}\r\
                 {\"jsonrpc\": \"2.0\", \"id\": 3, \"method\": \"ping\"}\n";
    let mut output = Vec::new();
    let code = Server::new(&made.control).serve(&mut input.as_bytes(), &mut output);
    assert_eq!(code, 0);
    let answered = lines(&output);
    // The input keeps Python's own newline handling (`reconfigure(encoding="utf-8")`: universal newlines), so "\r\n",
    // a lone "\r" and "\n" each end a line.
    assert_eq!(answered.len(), 3, "{answered:?}");
    assert!(
        answered[0].contains("\"id\": \"한국어-é-日本\""),
        "{answered:?}"
    );
    assert!(answered[1].contains("\"id\": 2"), "{answered:?}");
    assert!(answered[2].contains("\"id\": 3"), "{answered:?}");
}

#[test]
fn the_bridge_reads_and_writes_utf8_lines() {
    let made = twin_common::made("utf8-bridge");
    let words = "다시 이어서 해 주세요 — é 日本";
    let input = format!(
        "{{\"id\": 1, \"command\": \"update\", \"argument\": {{\"custom_message\": \"{words}\"}}}}\n\
         {{\"id\": 2, \"command\": \"settings\"}}\n"
    );
    let mut output = Vec::new();
    let code = bridge::serve(&made.control, &mut input.as_bytes(), &mut output);
    assert_eq!(code, 0);
    let answered = lines(&output);
    assert_eq!(answered.len(), 2, "{answered:?}");
    assert!(answered[0].contains("\"ok\": true"), "{answered:?}");
    assert!(answered[1].contains(words), "{answered:?}");
}
