//! The second process: how it is started, what it is asked, and how it answers. One line of JSON each way.

use std::io::{BufRead, BufReader, Write};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::{Value as Json, json};

use super::Hidden;
use super::client::{Client, Found, Heard};
use crate::spawn::{Child, Spawn, Stream, SystemStarter};
use crate::ui::access::{Act, Step};

/// The variable that makes a test program the reader instead.
const READER: &str = include!("../../../../../car-brand/src/product.in").env_car_access_reader;

/// A second process that reads this one's windows: this same program, at the test `reader` alone (`serve`).
pub struct Reader {
    child: Child,
    answers: Receiver<Json>,
}

impl Reader {
    /// `test` is the full name of the test that calls [`serve`].
    pub fn start(test: &str) -> Reader {
        let program = std::env::current_exe().expect("this program");
        let argv = [
            &*program.to_string_lossy(),
            test,
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ];
        let environment = std::env::vars_os().chain([(READER.into(), "1".into())]);
        let spawn = Spawn::new(argv)
            .with_env(environment.collect())
            .with_streams(Stream::Piped, Stream::Piped, Stream::Inherit);
        let mut child = SystemStarter.start_listed(&spawn).expect("the reader");
        let out = BufReader::new(child.stdout.take().expect("its answers"));
        let (tell, answers) = mpsc::channel();
        car_machine::stack::spawn_deep(move || {
            let _ = car_machine::caught::catch(|| {
                for line in out.lines().map_while(Result::ok) {
                    // The test program's own lines are not answers.
                    if let Some(answer) = line.split_once('@').map(|(_, answer)| answer) {
                        let _ = tell.send(serde_json::from_str(answer).unwrap_or(Json::Null));
                    }
                }
            });
        });
        Reader { child, answers }
    }

    /// Asks the reader, and answers its calls to `window` until it has said what it found.
    pub fn ask(&mut self, window: &Hidden, what: Json) -> Json {
        let to = self.child.stdin.as_mut().expect("its questions");
        writeln!(to, "{what}").expect("a reader that lives");
        let mut answer = None;
        let came = window.pump(Duration::from_secs(60), || {
            answer = self.answers.try_recv().ok();
            answer.is_some()
        });
        assert!(came, "the reader did not answer {what}");
        answer.unwrap_or_default()
    }

    /// The same of windows on another thread than this one's.
    fn question(&mut self, what: Json) -> Json {
        let to = self.child.stdin.as_mut().expect("its questions");
        writeln!(to, "{what}").expect("a reader that lives");
        let came = self.answers.recv_timeout(Duration::from_secs(180));
        came.unwrap_or_else(|_| panic!("the reader did not answer {what}"))
    }
    /// Everything of ours in `window`: its line in the tree, and where it stands on the screen (left, top, width, height).
    pub fn all(&mut self, window: isize) -> Vec<(String, [i64; 4])> {
        let all = self.question(json!({"all": window}));
        let all = all.as_array().into_iter().flatten();
        let at = |found: &Json| std::array::from_fn(|n| found[1][n].as_i64().expect("a number"));
        all.map(|found| (found[0].as_str().unwrap_or_default().to_owned(), at(found)))
            .collect()
    }
    /// Holds on to every element of `window`; how many it holds now.
    pub fn keep(&mut self, window: isize) -> u64 {
        self.question(json!({"keep": window}))
            .as_u64()
            .expect("a count")
    }
    /// Lets go of all of them: how many answered that they are gone, and of how many.
    pub fn let_go(&mut self) -> (u64, u64) {
        let answer = self.question(json!({"gone": "drop"}));
        let count = |name: &str| answer[name].as_u64().expect("a count");
        (count("gone"), count("all"))
    }
    /// [`Reader::act`] in a window of another thread.
    pub fn uses(&mut self, window: isize, name: &str, verb: &str) -> String {
        self.used(json!({"act": verb, "with": null, "name": name, "window": window}))
    }
    /// `text` written into a field.
    pub fn writes(&mut self, window: isize, name: &str, text: &str) -> String {
        self.used(json!({"act": "write", "with": text, "name": name, "window": window}))
    }
    fn used(&mut self, what: Json) -> String {
        self.question(what)
            .as_str()
            .unwrap_or("no answer")
            .to_owned()
    }

    pub fn tree(&mut self, window: &Hidden) -> String {
        let answer = self.ask(window, json!({"tree": window.handle()}));
        answer.as_str().unwrap_or_default().to_owned()
    }

    /// Uses the element called `name`: "" when it could, else what Windows said of it.
    pub fn act(&mut self, window: &Hidden, name: &str, verb: &str, with: Json) -> String {
        let answer = self.ask(
            window,
            json!({"act": verb, "with": with, "name": name, "window": window.handle()}),
        );
        answer.as_str().unwrap_or("no answer").to_owned()
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // It ends when there is nothing more to read; this one is this program's own child.
        drop(self.child.stdin.take());
        if !matches!(
            self.child.wait_timeout(Duration::from_secs(10)),
            Ok(Some(_))
        ) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn act_of(verb: &str, with: &Json) -> Act {
    match verb {
        "press" => Act::Press,
        "toggle" => Act::Toggle,
        "choose" => Act::Choose,
        "open" => Act::Open,
        "close" => Act::Close,
        "show" => Act::Show,
        "write" => Act::Write(with.as_str().unwrap_or_default().to_owned()),
        "set" => Act::Set(with.as_f64().unwrap_or_default()),
        "scroll" => Act::ScrollTo(with.as_f64().unwrap_or_default()),
        "page" => Act::ScrollBy(Step::PageOn),
        other => panic!("no such use: {other}"),
    }
}

/// The reader's side: false when this process is not one, and the test that calls it is over. Focus is not among what
/// it can ask for: Windows would bring the window to the front of the person's screen first.
pub fn serve() -> bool {
    if std::env::var_os(READER).is_none() {
        return false;
    }
    let client = Client::new();
    let mut kept: Vec<Found> = Vec::new();
    let mut heard = Heard::default();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let asked: Json = serde_json::from_str(&line).expect("a question");
        let window = |name: &str| asked[name].as_i64().map(|each| each as isize);
        let answer = if let Some(window) = window("tree") {
            json!(client.tree(window))
        } else if let Some(window) = window("keep") {
            let from = client.window(window).ok();
            let all = from.iter().flat_map(|from| client.walk(from));
            kept.extend(all.map(|(_, each)| each));
            json!(kept.len())
        } else if asked["gone"].is_string() {
            // Those of `name` alone, or all: how many answer that they are gone, and of how many.
            let name = asked["gone"].as_str().unwrap_or_default();
            let gone = kept.iter().filter(|each| each.is_gone()).count();
            let alive: Vec<String> = kept
                .iter()
                .filter(|each| !each.is_gone())
                .map(Found::name)
                .collect();
            let all = kept.len();
            if name == "drop" {
                kept.clear();
            }
            json!({"gone": gone, "all": all, "alive": alive})
        } else if let Some(window) = window("listen") {
            heard = client.listen(window);
            json!(true)
        } else if let Some(most) = asked["heard"].as_u64() {
            // What came by the time nothing more has for a while, `most` ms at the longest.
            let end = Instant::now() + Duration::from_millis(most);
            let mut lines = Vec::new();
            let mut quiet = 0;
            while quiet < 15 && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
                let more = heard.take();
                quiet = if more.is_empty() && !lines.is_empty() {
                    quiet + 1
                } else {
                    0
                };
                lines.extend(more);
            }
            json!(lines)
        } else if let Some(window) = window("window") {
            let name = asked["name"].as_str().unwrap_or_default();
            let act = act_of(asked["act"].as_str().unwrap_or_default(), &asked["with"]);
            match client.used(window, name, &act) {
                None => json!("not found"),
                Some(Ok(())) => json!(""),
                Some(Err(0)) => json!("no such pattern"),
                Some(Err(code)) => json!(format!("{:08X}", code as u32)),
            }
        } else if let Some(window) = window("at") {
            let from = client.window(window).ok();
            let all: Vec<Json> = from
                .iter()
                .flat_map(|from| client.walk(from))
                .map(|(_, each)| json!([each.name(), each.at()]))
                .collect();
            json!(all)
        } else if let Some(window) = window("all") {
            let from = client.window(window).ok();
            let all: Vec<Json> = from
                .iter()
                .flat_map(|from| client.walk(from).into_iter().skip(1))
                .map(|(_, each)| json!([each.said(), each.at()]))
                .collect();
            json!(all)
        } else {
            panic!("no such question: {asked}")
        };
        println!("@{answer}");
    }
    true
}
