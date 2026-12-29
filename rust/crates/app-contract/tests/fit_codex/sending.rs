//! Codex's two ways to send as acts, and the runner's part made small: fill the places, quote for Windows.
use super::common::{filled, timed};
use super::shapes::*;
use app_contract::evidence::*;
use app_contract::ids::*;
use app_contract::spec::*;
use app_contract::traits::*;

pub fn marker() -> Proof {
    Proof::Marker(Marker::read(P, MARKER).expect("marker"))
}

pub fn client() -> Proof {
    Proof::Client(ClientId::read(P, CLIENT).expect("id"))
}

fn request<'a>(
    check: &'a Check,
    stop: &'a Occurrence,
    route: &'a RouteSpec,
    proof: &'a Proof,
) -> PrepareRequest<'a> {
    let now = at(STOP + 100.0);
    PrepareRequest {
        check,
        cause: Cause::Stop(stop),
        route,
        proof,
        reserved_at: now,
        not_before: now,
        now,
    }
}

/// `send_argv` (transport/mod.rs:620) with the environment and the folder of `:776-782`. `home` is the folder of the
/// conversation's root, which the part knows and the boundary does not.
pub fn queue(check: &Check, stop: &Occurrence, home: &str) -> Result<Prepared, PrepareFault> {
    let fixed = |text: &str| Piece::Fixed(text.to_owned());
    let variable = |name: &str, value: &str| Variable {
        name: name.to_owned(),
        value: value.to_owned(),
    };
    let act = Act::Start(Start {
        program: "codex.exe".to_owned(),
        arguments: vec![
            vec![fixed("queue")],
            vec![fixed("--thread")],
            vec![fixed(check.conversation.id().as_str())],
            vec![fixed("--message="), Piece::Words],
        ],
        environment: vec![variable("OTEL_SDK_DISABLED", "true")],
        folder: home.to_owned(),
        home: Some(variable("CODEX_HOME", home)),
    });
    let route = timed(QUEUE);
    Prepared::new(&request(check, stop, &route, &marker()), act, None, None)
}

/// `turn/start` on the helper the part opened (advanced/rust/crates/car-adv/src/codex/headless.rs:682). `text` is what stands
/// where the input goes.
pub fn one_shot(
    check: &Check,
    stop: &Occurrence,
    route: &RouteSpec,
    proof: &Proof,
) -> Result<Prepared, PrepareFault> {
    let fixed = |text: String| Piece::Fixed(text);
    let mut pieces = vec![fixed(format!(
        r#"{{"method":"turn/start","params":{{"threadId":"{}","input":["#,
        check.conversation.id()
    ))];
    if route.words {
        pieces.push(fixed(r#"{"type":"text","text":""#.to_owned()));
        pieces.push(Piece::Words);
        pieces.push(fixed(r#""}"#.to_owned()));
    }
    pieces.push(fixed("]".to_owned()));
    if matches!(proof, Proof::Client(_)) {
        pieces.push(fixed(r#","clientUserMessageId":""#.to_owned()));
        pieces.push(Piece::Client);
        pieces.push(fixed("\"".to_owned()));
    }
    pieces.push(fixed("}}".to_owned()));
    let act = Act::Write(Write {
        to: Place::Helper(1),
        body: Text {
            pieces,
            encoding: Encoding::JsonString,
        },
    });
    let route = timed(route.clone());
    Prepared::new(&request(check, stop, &route, proof), act, None, None)
}

/// The document a write puts on the wire.
pub fn body(prepared: &Prepared, words: &str) -> String {
    let Act::Write(write) = prepared.act() else {
        panic!("{prepared:?}");
    };
    filled(&write.body, words, MARKER, CLIENT)
}

/// The command line a runner makes of a start, each argument quoted for Windows.
pub fn command_line(prepared: &Prepared, words: &str) -> String {
    let Act::Start(start) = prepared.act() else {
        panic!("{prepared:?}");
    };
    let arguments = start.arguments.iter();
    let quoted = arguments.map(|pieces| {
        let argument = Text {
            pieces: pieces.clone(),
            encoding: Encoding::Plain,
        };
        quote(&filled(&argument, words, MARKER, CLIENT))
    });
    quoted.collect::<Vec<_>>().join(" ")
}

/// `CommandLineToArgvW` read backwards: backslashes count only before a quotation mark.
fn quote(argument: &str) -> String {
    let (mut line, mut slashes) = ("\"".to_owned(), 0);
    for c in argument.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                line.push_str(&"\\".repeat(slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        line.push(c);
    }
    line.push_str(&"\\".repeat(slashes));
    line.push('"');
    line
}

/// How a Windows program reads its command line (quotes and backslashes, as `CommandLineToArgvW` does).
pub fn arguments(line: &str) -> Vec<String> {
    let (mut all, mut one, mut quoted, mut any, mut slashes) =
        (Vec::new(), String::new(), false, false, 0);
    for c in line.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                one.push_str(&"\\".repeat(slashes / 2));
                if slashes % 2 == 1 {
                    one.push('"');
                } else {
                    quoted = !quoted;
                }
                (slashes, any) = (0, true);
            }
            _ => {
                one.push_str(&"\\".repeat(slashes));
                slashes = 0;
                if c.is_whitespace() && !quoted {
                    if any || !one.is_empty() {
                        all.push(std::mem::take(&mut one));
                    }
                    any = false;
                } else {
                    one.push(c);
                }
            }
        }
    }
    one.push_str(&"\\".repeat(slashes));
    if any || !one.is_empty() {
        all.push(one);
    }
    all
}
