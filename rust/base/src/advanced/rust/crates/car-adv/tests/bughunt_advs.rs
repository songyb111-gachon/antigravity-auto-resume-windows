//! Reproductions for BUGHUNT-ADVSURF.md. No real services or credentials.

use car_adv_control::control::courier as card;
use car_adv_courier::courier::main::{PUSH, Runtime};
use car_adv_courier::courier::remote::{Failed, Layer};
use car_adv_courier::courier::telegram::{LISTED, Poller, Words};
use car_adv_courier::courier::{address, channels};
use car_adv_courier::courier::{http, keep, outbox};
use car_adv_machine::jsonx::object;
use car_adv_machine::vocabulary::{ArmingState, OffReason};
use car_adv_platform::credentials::Secrets;
use car_adv_policy::arming::States;
use car_adv_policy::registry;
use car_adv_policy::registry::Registry;
use car_adv_policy::statement::Catalogs;
use car_adv_store::state::AdvancedState;
use car_config::Paths;
use car_machine::json::Value;
use car_machine::localclock::{LocalClock, Tm};
use car_platform::credman::{Backend, CredError};
use car_platform::localclock::Crt;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const NOW: u64 = 1_800_000_000;

#[derive(Debug)]
struct Scratch;
impl car_config::Links for Scratch {
    fn is_symlink(&self, path: &Path) -> bool {
        car_platform::links::is_symlink(path)
    }
}
impl car_adv_store::state::seam::Tokens for Scratch {
    fn hex(&self, count: usize) -> String {
        "ab".repeat(count)
    }
}

struct Home(AdvancedState, std::path::PathBuf);
impl Home {
    fn new(case: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("car-v0629-hunt-advs-{case}-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        Self::at(folder)
    }
    /// The same home as another process has it: closed by whoever opens it, its folder left.
    fn beside(folder: &Path) -> std::mem::ManuallyDrop<Self> {
        std::mem::ManuallyDrop::new(Self::at(folder.to_path_buf()))
    }
    fn at(folder: std::path::PathBuf) -> Self {
        let root = folder.to_str().unwrap();
        let paths = Paths::new(
            Some(root),
            root,
            &|_| None,
            car_config::Os::here(false, Arc::new(Scratch)),
        )
        .unwrap();
        Self(
            AdvancedState::new(
                paths,
                Arc::new(registry::shipped(false).unwrap()),
                Box::new(|| NOW as f64),
                Arc::new(Scratch),
            ),
            folder,
        )
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        self.0.close();
        std::fs::remove_dir_all(&self.1).unwrap();
    }
}
impl Runtime for Home {
    fn state(&self) -> &AdvancedState {
        &self.0
    }
    fn registry(&self) -> &Registry {
        &self.0.registry
    }
    fn paths(&self) -> &Paths {
        &self.0.paths
    }
    fn clock(&self) -> f64 {
        NOW as f64
    }
    fn states(&self) -> Result<States, ()> {
        let mut push = ArmingState::Armed;
        if let Some(Value::Object(row)) = self.0.arming().map_err(|_| ())?.get(PUSH)
            && row.get("state") == Some(&"off".into())
        {
            push = ArmingState::Off;
        }
        Ok(States(vec![
            (PUSH.into(), push),
            ("telegram_remote".into(), ArmingState::Armed),
            ("status_feed".into(), ArmingState::Armed),
        ]))
    }
    fn unreadable(&self) -> bool {
        false
    }
    fn trip(&self, _: &str, _: OffReason) -> Result<bool, ()> {
        unreachable!()
    }
}

#[derive(Default)]
struct Vault {
    values: Mutex<HashMap<String, String>>,
    fail_token: AtomicBool,
    /// Changes still taken before one is refused (0: the next one), and whether every later one is refused too.
    refuse: Mutex<Option<(usize, bool)>>,
    fail_read: AtomicBool,
    /// Changes still made before the process ends (a panic): None, it goes on.
    dies: Mutex<Option<usize>>,
    /// Run once, right after the entry of this name was written.
    after: Mutex<Option<(&'static str, Then)>>,
}
type Then = Box<dyn FnOnce() + Send>;
impl Vault {
    fn change(&self) -> Result<(), CredError> {
        let mut dies = self.dies.lock().unwrap();
        if let Some(left) = dies.take() {
            if left == 0 {
                drop(dies);
                panic!("the process ended");
            }
            *dies = Some(left - 1);
        }
        drop(dies);
        let mut refuse = self.refuse.lock().unwrap();
        *refuse = match *refuse {
            Some((0, true)) => return Err(CredError("unavailable")),
            Some((0, false)) => {
                *refuse = None;
                return Err(CredError("unavailable"));
            }
            Some((left, on)) => Some((left - 1, on)),
            None => None,
        };
        Ok(())
    }
    fn get(&self, name: &str) -> Option<String> {
        let target = format!("CodexAutoResume/advanced/{PUSH}/{name}");
        self.values.lock().unwrap().get(&target).cloned()
    }
}
impl Backend for Vault {
    fn read(&self, target: &str) -> Result<Option<String>, CredError> {
        if self.fail_read.load(Ordering::Relaxed) {
            return Err(CredError("unavailable"));
        }
        Ok(self.values.lock().unwrap().get(target).cloned())
    }
    fn write(&self, target: &str, secret: &str) -> Result<(), CredError> {
        if target.ends_with("/webhook_token") && self.fail_token.load(Ordering::Relaxed) {
            return Err(CredError("unavailable"));
        }
        self.change()?;
        self.values
            .lock()
            .unwrap()
            .insert(target.into(), secret.into());
        let mut after = self.after.lock().unwrap();
        let then = after.take_if(|(name, _)| target.ends_with(*name));
        drop(after);
        if let Some((_, then)) = then {
            then();
        }
        Ok(())
    }
    fn delete(&self, target: &str) -> Result<bool, CredError> {
        self.change()?;
        Ok(self.values.lock().unwrap().remove(target).is_some())
    }
}

struct Service<F>(F);
impl<F: Fn(&http::Request) -> http::Answer + Send + Sync> http::Opener for Service<F> {
    fn open(&self, request: &http::Request, _: usize) -> Result<http::Answer, http::Fault> {
        Ok((self.0)(request))
    }
}
fn accepted(body: &str) -> http::Answer {
    http::Answer {
        status: Some(200),
        body: Ok(body.as_bytes().to_vec()),
        expired: false,
    }
}
fn save(home: &Home, secrets: &Secrets<'_>, args: Value) -> bool {
    let seams = card::Seams {
        code: &|| unreachable!(),
        start: &|_| unreachable!(),
        run: &|_, _| unreachable!(),
    };
    let Value::Object(result) = &card::save(home, &args, secrets, &seams) else {
        unreachable!()
    };
    result.get("done") == Some(&Value::Bool(true))
}
fn webhook(url: &str, token: &str) -> Value {
    object([
        ("channel", "webhook".into()),
        ("url", url.into()),
        ("token", token.into()),
    ])
}
fn drain(home: &Home, secrets: &Secrets<'_>, service: &dyn http::Opener) -> i64 {
    pass(home, secrets, service).unwrap()
}
fn pass(
    home: &Home,
    secrets: &Secrets<'_>,
    service: &dyn http::Opener,
) -> Result<i64, channels::Raised> {
    let catalogs = Catalogs::new(&home.1, Box::new(|| "en".into()));
    let seams = channels::Seams {
        opener: service,
        smtp: &|| unreachable!(),
        words: channels::Words {
            catalogs: &catalogs,
            locale: Some("en"),
            local: &Crt,
        },
    };
    channels::drain(home, secrets, &seams, Some(home.clock()))
}
fn enable_webhook(home: &Home) {
    let generation = home.0.meta().unwrap().get("generation").unwrap().clone();
    home.0
        .set_option(
            &PUSH.into(),
            &"webhook".into(),
            &1_i64.into(),
            &generation,
            &"dashboard".into(),
            &Value::Null,
        )
        .unwrap();
}
fn enqueue(home: &Home, at: f64) -> i64 {
    outbox::enqueue(
        &home.0,
        &["webhook".into()],
        &"recovered".into(),
        &Value::Null,
        &Value::Null,
        at,
    )
    .unwrap()
}

const BOT: &str = "1:abcdefghijklmnopqrst";
const OTHER: &str = "2:abcdefghijklmnopqrst";
fn bot(token: &str) -> Value {
    object([("channel", "telegram".into()), ("token", token.into())])
}

fn update(id: u64, chat: u64, date: u64, text: &str) -> http::Answer {
    accepted(&format!(
        r#"{{"ok":true,"result":[{{"update_id":{id},"message":{{"chat":{{"id":{chat}}},"date":{date},"text":"{text}"}}}}]}}"#
    ))
}

fn pair_with(
    home: &Home,
    secrets: &Secrets<'_>,
    service: &dyn http::Opener,
    now: &AtomicU64,
) -> i32 {
    keep::begin_pairing(&home.0, &"123456".into(), home.clock()).unwrap();
    let reads = AtomicU64::new(0);
    channels::pair(
        home,
        secrets,
        service,
        &|| {
            if reads.fetch_add(1, Ordering::Relaxed) > 40 {
                return NOW as f64 + keep::PAIR_SECONDS;
            }
            now.load(Ordering::Relaxed) as f64
        },
        &|_| unreachable!(),
    )
    .unwrap()
}

#[derive(Default)]
struct Tasks {
    bad_time: bool,
    paused: AtomicBool,
    cancelled: Mutex<Vec<Value>>,
}
impl Layer for Tasks {
    fn pending_rows(&self) -> Result<Vec<Value>, Failed> {
        Ok((1..=LISTED + 1)
            .map(|i| {
                object([
                    ("interruption_id", format!("fixture-{i}").into()),
                    ("state", "waiting_retry".into()),
                    (
                        "next_retry_at",
                        Value::Float(if self.bad_time {
                            1e20
                        } else {
                            NOW as f64 + 60.0
                        }),
                    ),
                ])
            })
            .collect())
    }
    fn status_document(&self, _: f64) -> Result<Value, Failed> {
        unreachable!()
    }
    fn set_enabled(&self, enabled: bool) -> Result<Value, Failed> {
        self.paused.store(!enabled, Ordering::Relaxed);
        Ok(object([("enabled", Value::Bool(enabled))]))
    }
    fn cancel_interruption(&self, id: &Value, _: &str) -> Result<Value, Failed> {
        self.cancelled.lock().unwrap().push(id.clone());
        Ok(object([("changed", Value::Bool(true))]))
    }
    fn release_hold(&self, _: &Value, _: &Value, _: &str) -> Result<Value, Failed> {
        unreachable!()
    }
    fn watcher_running(&self) -> Option<bool> {
        Some(true)
    }
}

fn resident(
    home: Arc<Home>,
    vault: Arc<Vault>,
    tasks: Arc<Tasks>,
    service: impl http::Opener + 'static,
) -> Poller {
    let secrets = Secrets::new(home.registry(), vault.clone());
    assert!(save(&home, &secrets, bot(BOT)));
    secrets
        .write(PUSH, &"telegram_chat".into(), &"42".into())
        .unwrap();
    let words = Words {
        catalogs: Arc::new(Catalogs::new(&home.1, Box::new(|| "en".into()))),
        locale: Some("en".into()),
        current: Arc::new(|| "en".into()),
        local: Arc::new(Crt),
    };
    Poller {
        runtime: home,
        backend: vault,
        opener: Arc::new(service),
        layer: tasks,
        clock: Arc::new(|| NOW as f64),
        words,
        listed: None,
        offered: None,
        ignored_at: None,
        name: None,
        alone: false,
        cut: 0,
    }
}

/// March 2026, UTC-5 until 07:00 UTC on the 8th, then UTC-4.
struct Spring;
impl LocalClock for Spring {
    fn localtime(&self, seconds: f64) -> car_machine::pyval::Py<Tm> {
        let utc = seconds as i64;
        let offset = if utc < 1_772_953_200 { 5 } else { 4 };
        let march = utc - offset * 3600 - 1_772_323_200;
        Ok(Tm {
            year: 2026,
            mon: 3,
            mday: 1 + march / 86400,
            hour: march / 3600 % 24,
            min: march / 60 % 60,
            sec: march % 60,
            wday: (6 + march / 86400) % 7,
        })
    }
    fn mktime(
        &self,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
    ) -> car_machine::pyval::Py<f64> {
        unreachable!()
    }
}

#[test]
fn long_recipient_folds_like_email_message() {
    let to = format!("{}@example.org", "a".repeat(64));
    address::checked_mailbox(&Value::from(to.as_str())).unwrap();
    let message =
        channels::mime::flatten("Codex Auto Resume: test", "sender@example.org", &to, "Test");
    let text = String::from_utf8(message).unwrap();
    assert!(text.contains(&format!("\r\nTo:\r\n {to}\r\n")), "{text}");
}

#[test]
fn failed_replacement_never_sends_old_token_to_new_url() {
    let home = Home::new("replace");
    let vault = Arc::new(Vault::default());
    let secrets = Secrets::new(home.registry(), vault.clone());
    enable_webhook(&home);
    assert!(save(
        &home,
        &secrets,
        webhook("https://first.example/a", "first")
    ));
    vault.fail_token.store(true, Ordering::Relaxed);
    assert!(!save(
        &home,
        &secrets,
        webhook("https://second.example/b", "second")
    ));
    assert_eq!(enqueue(&home, home.clock()), 1);
    let service = Service(|r: &http::Request| {
        assert!(
            !(r.url == "https://second.example/b"
                && r.headers.iter().any(|(_, v)| v == "Bearer first")),
            "mixed destinations"
        );
        accepted("")
    });
    drain(&home, &secrets, &service);
}

#[test]
fn delayed_drain_observes_the_hourly_send_limit() {
    let home = Home::new("hour");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    enable_webhook(&home);
    assert!(save(
        &home,
        &secrets,
        webhook("https://first.example/a", "first")
    ));
    for _ in 0..30 {
        assert_eq!(enqueue(&home, home.clock() - 3601.0), 1);
    }
    assert_eq!(enqueue(&home, home.clock() - 3601.0), 0);
    home.0.close();
    assert_eq!(enqueue(&home, home.clock()), 1);
    let sent = drain(&home, &secrets, &Service(|_: &http::Request| accepted("")));
    assert!(sent <= outbox::HOURLY, "sent {sent} in a single pass");
}

#[test]
fn code_sent_after_expiry_does_not_pair() {
    let home = Home::new("late");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    assert!(save(&home, &secrets, bot(BOT)));
    let clock = AtomicU64::new(NOW + keep::PAIR_SECONDS as u64 - 1);
    let service = Service(|_: &http::Request| {
        let late = NOW + keep::PAIR_SECONDS as u64 + 1;
        clock.store(late, Ordering::Relaxed);
        update(10, 42, late, "123456")
    });
    let exit = pair_with(&home, &secrets, &service, &clock);
    assert_eq!(
        keep::read(&secrets, "telegram_chat").unwrap(),
        None,
        "exit {exit}"
    );
}

#[test]
fn new_bot_does_not_skip_updates_before_the_previous_bots_offset() {
    let home = Home::new("offset");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    let now = AtomicU64::new(NOW);
    assert!(save(&home, &secrets, bot(BOT)));
    let first = Service(|_: &http::Request| update(980, 42, NOW, "123456"));
    assert_eq!(pair_with(&home, &secrets, &first, &now), 0);
    assert!(save(&home, &secrets, bot(OTHER)));
    let second = Service(|r: &http::Request| {
        assert!(r.url.contains(OTHER));
        let offset = r
            .url
            .split_once("&offset=")
            .unwrap()
            .1
            .parse::<u64>()
            .unwrap();
        if offset <= 70 {
            return update(70, 43, NOW, "123456");
        }
        now.fetch_add(25, Ordering::Relaxed);
        accepted(r#"{"ok":true,"result":[]}"#)
    });
    assert_eq!(
        pair_with(&home, &secrets, &second, &now),
        0,
        "second pairing"
    );
}

#[test]
fn replacing_a_code_invalidates_an_outstanding_pair_request() {
    let home = Home::new("code");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    assert!(save(&home, &secrets, bot(BOT)));
    let now = AtomicU64::new(NOW);
    let service = Service(|_: &http::Request| {
        let result = card::begin_pair(&home, &secrets, &|| "654321".into(), &|_| true);
        assert!(matches!(&result, Value::Object(m) if m.get("code")==Some(&"654321".into())));
        now.store(NOW + 1, Ordering::Relaxed);
        update(10, 42, NOW + 1, "123456")
    });
    let exit = pair_with(&home, &secrets, &service, &now);
    assert_eq!(
        keep::read(&secrets, "telegram_chat").unwrap(),
        None,
        "exit {exit}"
    );
}

#[test]
fn forget_during_poll_stops_the_former_chat_from_pausing() {
    let home = Arc::new(Home::new("forget"));
    let vault = Arc::new(Vault::default());
    let tasks = Arc::new(Tasks::default());
    let (held, backend) = (home.clone(), vault.clone());
    let service = Service(move |r: &http::Request| {
        if r.url.contains("/getUpdates") {
            let secrets = Secrets::new(held.registry(), backend.clone());
            let result = card::forget(&*held, &"telegram".into(), &secrets);
            assert!(matches!(&result, Value::Object(m) if m.get("done")==Some(&Value::Bool(true))));
            assert!(!keep::saved(&secrets, "telegram"));
            return update(10, 42, NOW, "/pause");
        }
        accepted("")
    });
    let mut poller = resident(home, vault, tasks.clone(), service);
    poller.once(None).unwrap();
    assert!(!tasks.paused.load(Ordering::Relaxed));
}

/// A stranger's long messages, each quoting another, come to more than one reply holds, two by two or alone. Each cut
/// reply cost ten seconds: forty of them held a /pause sent behind them past the five minutes it is obeyed in.
#[test]
fn a_run_of_a_strangers_long_messages_does_not_hold_the_paired_chats_command() {
    for units in [4096, 6000] {
        let long = r"\u00e9".repeat(units);
        let of = move |id: i64| {
            let (chat, text) = if id == 41 {
                (42, "/pause")
            } else {
                (7, &*long)
            };
            format!(
                r#"{{"update_id":{id},"message":{{"chat":{{"id":{chat}}},"date":{NOW},"text":"{text}","reply_to_message":{{"text":"{text}"}}}}}}"#
            )
        };
        let asked = |url: &str, name: &str| -> i64 {
            let rest = url.split_once(&format!("{name}=")).unwrap().1;
            rest.split('&').next().unwrap().parse().unwrap()
        };
        let service = Service(move |r: &http::Request| {
            if !r.url.contains("/getUpdates") {
                return accepted("");
            }
            let first = asked(&r.url, "offset").max(1);
            let last = (first + asked(&r.url, "limit")).min(42);
            let found: Vec<String> = (first..last).map(&of).collect();
            let whole = format!(r#"{{"ok":true,"result":[{}]}}"#, found.join(","));
            accepted(&whole[..whole.len().min(http::MAX_REPLY)])
        });
        let tasks = Arc::new(Tasks::default());
        let home = Arc::new(Home::new(&format!("strangers-{units}")));
        let mut poller = resident(home, Arc::default(), tasks.clone(), service);
        let mut waited = 0.0;
        while !tasks.paused.load(Ordering::Relaxed) {
            waited += poller.once(None).unwrap();
            assert!(waited <= 20.0, "{units}: {waited} seconds and not read yet");
        }
        assert_eq!(poller.once(None).unwrap(), 0.0, "nothing is left to read");
        assert_eq!(poller.cut, 0);
    }
}

#[test]
fn cancel_only_a_task_the_chat_was_shown() {
    let home = Arc::new(Home::new("listed"));
    let tasks = Arc::new(Tasks::default());
    let service = Service(|r: &http::Request| {
        if r.url.contains("/getUpdates") {
            return update(10, 42, NOW, "/list");
        }
        let body = std::str::from_utf8(r.body.as_ref().unwrap()).unwrap();
        assert!(body.contains("task 20") && !body.contains("task 21"));
        accepted("")
    });
    let mut poller = resident(home, Arc::new(Vault::default()), tasks.clone(), service);
    poller.once(None).unwrap();
    assert!(poller.listed.is_some());
    let answer = poller.answer(&"/cancel task 21".into());
    assert!(tasks.cancelled.lock().unwrap().is_empty(), "{answer}");
}

#[test]
fn changing_bots_refreshes_the_name_used_for_addressed_commands() {
    let home = Arc::new(Home::new("name"));
    let vault = Arc::new(Vault::default());
    let service = Service(|r: &http::Request| {
        assert!(r.url.ends_with("/getMe"));
        if r.url.contains(BOT) {
            accepted(r#"{"ok":true,"result":{"username":"FirstBot"}}"#)
        } else {
            accepted(r#"{"ok":true,"result":{"username":"SecondBot"}}"#)
        }
    });
    let mut poller = resident(
        home.clone(),
        vault.clone(),
        Arc::new(Tasks::default()),
        service,
    );
    let command = Value::from("/pause@FirstBot");
    assert!(!poller.elsewhere(BOT, &command));
    let secrets = Secrets::new(home.registry(), vault);
    assert!(save(&home, &secrets, bot(OTHER)));
    assert!(poller.elsewhere(OTHER, &command));
}

#[test]
fn seven_local_days_across_spring_forward() {
    let now = 1_773_030_600.0;
    let tm = Spring.localtime(now).unwrap();
    assert_eq!((tm.mday, tm.hour, tm.min), (9, 0, 30));
    assert_eq!(
        car_adv_control::control::analytics::first_day(&Spring, now, 7).unwrap(),
        "2026-03-03"
    );
}

#[test]
fn damaged_journal_time_rounds_like_python() {
    let rounded = car_adv_store::watchlog::minute(&Value::Float(1e20));
    assert_eq!(
        car_machine::pytext::py_str(&rounded),
        "100000000000000005120"
    );
}

#[test]
fn pairing_an_unnamed_chat_does_not_keep_the_previous_title() {
    let home = Home::new("title");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    assert!(save(&home, &secrets, bot(BOT)));
    let now = AtomicU64::new(NOW);
    let first = Service(|_: &http::Request| {
        accepted(
            r#"{"ok":true,"result":[{"update_id":10,"message":{"chat":{"id":42,"title":"Example Group"},"text":"123456"}}]}"#,
        )
    });
    assert_eq!(pair_with(&home, &secrets, &first, &now), 0);
    assert_eq!(
        keep::chat_name(&secrets).unwrap().as_deref(),
        Some("Example Group")
    );
    let second = Service(|_: &http::Request| update(11, 43, NOW, "123456"));
    assert_eq!(pair_with(&home, &secrets, &second, &now), 0);
    assert_eq!(
        keep::read(&secrets, "telegram_chat").unwrap().as_deref(),
        Some("43")
    );
    assert_eq!(keep::chat_name(&secrets).unwrap(), None);
}

#[test]
fn a_different_paired_chat_needs_its_own_list_before_cancel() {
    let home = Arc::new(Home::new("snapshot"));
    let vault = Arc::new(Vault::default());
    let tasks = Arc::new(Tasks::default());
    let listed = AtomicBool::new(false);
    let service = Service(move |r: &http::Request| {
        if !r.url.contains("/getUpdates") {
            return accepted("");
        }
        if listed.swap(true, Ordering::Relaxed) {
            update(12, 43, NOW, "/cancel task 1")
        } else {
            update(10, 42, NOW, "/list")
        }
    });
    let mut poller = resident(home.clone(), vault.clone(), tasks.clone(), service);
    poller.once(None).unwrap();
    assert!(poller.listed.is_some());
    let secrets = Secrets::new(home.registry(), vault);
    let pair = Service(|_: &http::Request| update(11, 43, NOW, "123456"));
    assert_eq!(pair_with(&home, &secrets, &pair, &AtomicU64::new(NOW)), 0);
    poller.once(None).unwrap();
    assert!(tasks.cancelled.lock().unwrap().is_empty());
}

#[test]
fn a_success_status_followed_by_a_cut_body_does_not_duplicate_a_post() {
    let home = Home::new("cut");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    enable_webhook(&home);
    assert!(save(
        &home,
        &secrets,
        webhook("https://first.example/a", "first")
    ));
    assert_eq!(enqueue(&home, home.clock() - 60.0), 1);
    let posts = AtomicU64::new(0);
    let service = Service(|r: &http::Request| {
        assert_eq!(r.method, "POST");
        if posts.fetch_add(1, Ordering::Relaxed) == 0 {
            http::Answer {
                status: Some(200),
                body: Err(http::Fault::Timeout),
                expired: false,
            }
        } else {
            accepted("")
        }
    });
    drain(&home, &secrets, &service);
    home.0.close();
    drain(&home, &secrets, &service);
    assert_eq!(posts.load(Ordering::Relaxed), 1);
}

#[test]
fn failed_outbox_writes_cannot_send_a_fourth_copy() {
    let home = Home::new("unwritten");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    enable_webhook(&home);
    assert!(save(
        &home,
        &secrets,
        webhook("https://first.example/a", "first")
    ));
    assert_eq!(enqueue(&home, home.clock() - 300.0), 1);
    // Model a store that can still read the waiting row but cannot record the result.
    rusqlite::Connection::open(&home.0.path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER no_settlement BEFORE UPDATE OF tries ON outbox
         BEGIN SELECT RAISE(ABORT, 'settlement unavailable'); END;",
        )
        .unwrap();
    let posts = AtomicU64::new(0);
    let service = Service(|_: &http::Request| {
        posts.fetch_add(1, Ordering::Relaxed);
        accepted("")
    });
    for _ in 0..4 {
        let _ = pass(&home, &secrets, &service);
        home.0.close();
    }
    assert!(
        posts.load(Ordering::Relaxed) <= outbox::TRIES as u64,
        "accepted {} copies",
        posts.load(Ordering::Relaxed)
    );
}

#[test]
fn failed_pair_launch_keeps_existing_remote_commands_working() {
    let home = Arc::new(Home::new("start"));
    let vault = Arc::new(Vault::default());
    let tasks = Arc::new(Tasks::default());
    let service = Service(|r: &http::Request| {
        if r.url.contains("/getUpdates") {
            return update(10, 42, NOW, "/pause");
        }
        accepted("")
    });
    let mut poller = resident(home.clone(), vault.clone(), tasks.clone(), service);
    let secrets = Secrets::new(home.registry(), vault);
    let result = card::begin_pair(&*home, &secrets, &|| "123456".into(), &|_| false);
    assert!(matches!(&result, Value::Object(m) if m.get("done")==Some(&Value::Bool(false))));
    let wait = poller.once(None).unwrap();
    assert!(
        tasks.paused.load(Ordering::Relaxed),
        "idle for {wait} seconds"
    );
}

#[test]
fn refused_list_does_not_authorize_a_cancel() {
    let home = Arc::new(Home::new("unreadable-time"));
    let tasks = Arc::new(Tasks {
        bad_time: true,
        ..Tasks::default()
    });
    let service = Service(|r: &http::Request| {
        if r.url.contains("/getUpdates") {
            return update(10, 42, NOW, "/list");
        }
        let body = std::str::from_utf8(r.body.as_ref().unwrap()).unwrap();
        assert!(body.contains("That could not be done."), "{body}");
        accepted("")
    });
    let mut poller = resident(home, Arc::new(Vault::default()), tasks.clone(), service);
    poller.once(None).unwrap();
    let answer = poller.answer(&"/cancel task 1".into());
    assert!(tasks.cancelled.lock().unwrap().is_empty(), "{answer}");
}

#[test]
fn refusals_crossing_midnight_trip_the_channel_on_the_twentieth() {
    let mut home = Home::new("midnight");
    let midnight = NOW - NOW % 86400 + 86400;
    let clock = Arc::new(AtomicU64::new(midnight - 1));
    let read = clock.clone();
    home.0.clock = Box::new(move || read.load(Ordering::Relaxed) as f64);
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    enable_webhook(&home);
    assert!(save(
        &home,
        &secrets,
        webhook("https://first.example/a", "first")
    ));
    for _ in 0..=outbox::TRIPWIRE {
        assert_eq!(enqueue(&home, (midnight - 1) as f64), 1);
    }
    let posts = AtomicU64::new(0);
    let service = Service(|_: &http::Request| {
        clock.store(midnight + 1, Ordering::Relaxed);
        posts.fetch_add(1, Ordering::Relaxed);
        http::Answer {
            status: Some(403),
            ..accepted("")
        }
    });
    let catalogs = Catalogs::new(&home.1, Box::new(|| "en".into()));
    let seams = channels::Seams {
        opener: &service,
        smtp: &|| unreachable!(),
        words: channels::Words {
            catalogs: &catalogs,
            locale: Some("en"),
            local: &Crt,
        },
    };
    channels::drain(&home, &secrets, &seams, Some((midnight - 1) as f64)).unwrap();
    let count = outbox::refusals_today(&home.0, &"webhook".into(), (midnight + 1) as f64).unwrap();
    assert_eq!(count, posts.load(Ordering::Relaxed) as i64);
    assert_eq!(count, outbox::TRIPWIRE);
}

#[test]
fn turning_push_off_stops_subsequent_posts_in_the_same_pass() {
    use car_adv_store::state::arming::Move;
    let home = Home::new("off");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    let change = |state: &str, reason: Value| {
        let options = Move {
            actor: "dashboard".into(),
            reason,
            ..Move::default()
        };
        assert!(
            home.0
                .move_capability(&PUSH.into(), &state.into(), &options)
                .unwrap()
                .0
        );
    };
    change("armed", Value::Null);
    enable_webhook(&home);
    assert!(save(
        &home,
        &secrets,
        webhook("https://first.example/a", "first")
    ));
    for _ in 0..2 {
        assert_eq!(enqueue(&home, home.clock()), 1);
    }
    let posts = AtomicU64::new(0);
    let service = Service(|_: &http::Request| {
        if posts.fetch_add(1, Ordering::Relaxed) == 0 {
            change("off", "disarmed".into());
            assert_eq!(home.states().unwrap().get(PUSH), Some(ArmingState::Off));
        }
        accepted("")
    });
    drain(&home, &secrets, &service);
    assert_eq!(posts.load(Ordering::Relaxed), 1);
}

// ------------------------------------------------------------------------------------ beside the findings
/// ADVS-2: whichever step of a save is refused, once or from there on, no address stands beside the other's token - and
/// refused once, what was kept before is kept whole.
#[test]
fn a_save_refused_at_any_step_never_mixes_two_services() {
    let home = Home::new("steps");
    let pairs = [
        ("https://first.example/a", "first"),
        ("https://second.example/b", "second"),
    ];
    for on in [false, true] {
        for step in 0..8 {
            for with in [true, false] {
                let vault = Arc::new(Vault::default());
                let secrets = Secrets::new(home.registry(), vault.clone());
                assert!(save(&home, &secrets, webhook(pairs[0].0, pairs[0].1)));
                *vault.refuse.lock().unwrap() = Some((step, on));
                let token = if with { pairs[1].1 } else { "" };
                let done = save(&home, &secrets, webhook(pairs[1].0, token));
                *vault.refuse.lock().unwrap() = None;
                let (url, kept) = (vault.get("webhook_url"), vault.get("webhook_token"));
                let said = format!("step {step} on {on} with {with}: {url:?} {kept:?}");
                if done {
                    assert_eq!(url.as_deref(), Some(pairs[1].0), "{said}");
                    assert_eq!(kept.as_deref(), with.then_some("second"), "{said}");
                } else if on {
                    assert!(
                        !(url.as_deref() == Some(pairs[1].0) && kept.as_deref() == Some("first")
                            || url.as_deref() == Some(pairs[0].0)
                                && kept.as_deref() == Some("second")),
                        "{said}"
                    );
                } else {
                    assert_eq!(url.as_deref(), Some(pairs[0].0), "{said}");
                    assert_eq!(kept.as_deref(), Some("first"), "{said}");
                }
            }
        }
    }
}

/// ADVS-2 for a bot: a new token never stands beside the old bot's chat, its name or its place in the messages, and a
/// save refused once leaves the old bot as it was, its place kept.
#[test]
fn a_bot_refused_at_any_step_never_stands_with_the_other_bots_chat() {
    let home = Home::new("bots");
    for on in [false, true] {
        for step in 0..8 {
            let vault = Arc::new(Vault::default());
            let secrets = Secrets::new(home.registry(), vault.clone());
            assert!(save(&home, &secrets, bot(BOT)));
            let first = Service(|_: &http::Request| update(980, 42, NOW, "123456"));
            assert_eq!(pair_with(&home, &secrets, &first, &AtomicU64::new(NOW)), 0);
            *vault.refuse.lock().unwrap() = Some((step, on));
            let done = save(&home, &secrets, bot(OTHER));
            *vault.refuse.lock().unwrap() = None;
            let row = keep::pairing(&home.0).unwrap().unwrap();
            let place = row.get("update_offset").cloned();
            let (token, chat) = (vault.get("telegram_token"), vault.get("telegram_chat"));
            let said = format!("step {step} on {on}: {token:?} {chat:?} {place:?}");
            if token.as_deref() == Some(OTHER) {
                assert_eq!(chat, None, "{said}");
            }
            if done {
                assert_eq!(token.as_deref(), Some(OTHER), "{said}");
                assert_eq!(place, Some(Value::Null), "{said}");
            } else {
                assert_eq!(place, Some(981_i64.into()), "{said}");
                if !on {
                    assert_eq!(token.as_deref(), Some(BOT), "{said}");
                    assert_eq!(chat.as_deref(), Some("42"), "{said}");
                }
            }
        }
    }
}

/// ADVS-2 read from the courier's side: a pair saved between the read of the address and the read of the token.
#[test]
fn a_pair_saved_while_the_old_one_is_read_is_never_mixed() {
    struct Moving(Vault, AtomicU64, u64);
    impl Backend for Moving {
        fn read(&self, target: &str) -> Result<Option<String>, CredError> {
            let found = self.0.read(target);
            if self.1.fetch_add(1, Ordering::Relaxed) + 1 == self.2 {
                let mut values = self.0.values.lock().unwrap();
                for (name, value) in values.iter_mut() {
                    *value = if name.ends_with("_url") {
                        "https://second.example/b".into()
                    } else {
                        "second".into()
                    };
                }
            }
            found
        }
        fn write(&self, target: &str, secret: &str) -> Result<(), CredError> {
            self.0.write(target, secret)
        }
        fn delete(&self, target: &str) -> Result<bool, CredError> {
            self.0.delete(target)
        }
    }
    let home = Home::new("moving");
    enable_webhook(&home);
    for at in 1..4 {
        let vault = Arc::new(Moving(Vault::default(), AtomicU64::new(100), at));
        let secrets = Secrets::new(home.registry(), vault.clone());
        assert!(save(
            &home,
            &secrets,
            webhook("https://first.example/a", "first")
        ));
        vault.1.store(0, Ordering::Relaxed);
        assert_eq!(enqueue(&home, home.clock()), 1);
        let service = Service(|r: &http::Request| {
            let bearer = r.headers.iter().find(|(name, _)| name == "Authorization");
            let expected = if r.url.contains("first") {
                "Bearer first"
            } else {
                "Bearer second"
            };
            assert_eq!(bearer.unwrap().1, expected, "read {at}");
            accepted("")
        });
        assert_eq!(drain(&home, &secrets, &service), 1);
    }
}

fn updates(entries: &[(u64, u64, &str)]) -> http::Answer {
    let entries: Vec<String> = entries
        .iter()
        .map(|(id, chat, text)| {
            format!(
                r#"{{"update_id":{id},"message":{{"chat":{{"id":{chat}}},"date":{NOW},"text":"{text}"}}}}"#
            )
        })
        .collect();
    accepted(&format!(
        r#"{{"ok":true,"result":[{}]}}"#,
        entries.join(",")
    ))
}
fn chat(secrets: &Secrets<'_>) -> Option<String> {
    keep::read(secrets, "telegram_chat").unwrap()
}
fn code_kept(home: &Home) -> Option<Value> {
    let row = keep::pairing(&home.0).unwrap()?;
    row.get("code_digest")
        .cloned()
        .filter(|code| *code != Value::Null)
}

/// ADVS-4: a code counts up to its last second; after it nothing in a reply does, not even five wrong ones (which would
/// turn the remote control off: `trip` is unreachable here).
#[test]
fn a_code_counts_until_it_expires_and_nothing_after() {
    let home = Home::new("last-second");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    assert!(save(&home, &secrets, bot(BOT)));
    let end = NOW + keep::PAIR_SECONDS as u64;
    let clock = AtomicU64::new(NOW);
    let service = Service(|_: &http::Request| {
        clock.store(end, Ordering::Relaxed);
        updates(&[
            (1, 9, "000001"),
            (2, 9, "000002"),
            (3, 9, "000003"),
            (4, 9, "000004"),
            (5, 9, "000005"),
            (6, 42, "123456"),
        ])
    });
    assert_eq!(pair_with(&home, &secrets, &service, &clock), 9);
    assert_eq!((chat(&secrets), code_kept(&home)), (None, None));
    clock.store(NOW, Ordering::Relaxed);
    let service = Service(|_: &http::Request| {
        clock.store(end - 1, Ordering::Relaxed);
        updates(&[(7, 42, "123456")])
    });
    assert_eq!(pair_with(&home, &secrets, &service, &clock), 0);
    assert_eq!(chat(&secrets).as_deref(), Some("42"));
}

/// ADVS-6: the courier that listened for the first code goes on for the one that took its place - a second courier
/// finds the first one's mutex held and ends at once, so no other would.
#[test]
fn the_code_that_took_the_first_ones_place_pairs() {
    let home = Home::new("second-code");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    assert!(save(&home, &secrets, bot(BOT)));
    let now = AtomicU64::new(NOW);
    let reads = AtomicU64::new(0);
    let service = Service(|_: &http::Request| {
        if reads.fetch_add(1, Ordering::Relaxed) == 0 {
            card::begin_pair(&home, &secrets, &|| "654321".into(), &|_| true);
            return accepted(r#"{"ok":true,"result":[]}"#);
        }
        updates(&[(10, 41, "123456"), (11, 42, "654321")])
    });
    assert_eq!(pair_with(&home, &secrets, &service, &now), 0);
    assert_eq!(chat(&secrets).as_deref(), Some("42"));
}

/// ADVS-5 and 6, one step earlier: another bot saved while the first one's reply is waited for is not paired by it.
#[test]
fn a_bot_saved_during_a_pairing_is_not_paired_by_the_old_bots_reply() {
    let home = Home::new("bot-during");
    let vault = Arc::new(Vault::default());
    let secrets = Secrets::new(home.registry(), vault.clone());
    assert!(save(&home, &secrets, bot(BOT)));
    let service = Service(|r: &http::Request| {
        assert!(r.url.contains(BOT));
        assert!(save(&home, &secrets, bot(OTHER)));
        update(980, 42, NOW, "123456")
    });
    let exit = pair_with(&home, &secrets, &service, &AtomicU64::new(NOW));
    assert_ne!(exit, 0);
    assert_eq!((chat(&secrets), code_kept(&home)), (None, None));
    let row = keep::pairing(&home.0).unwrap().unwrap();
    assert_eq!(row.get("update_offset"), Some(&Value::Null));
    // forgotten meanwhile, no chat is left behind either
    assert!(save(&home, &secrets, bot(BOT)));
    let service = Service(|_: &http::Request| {
        card::forget(&home, &"telegram".into(), &secrets);
        update(981, 42, NOW, "123456")
    });
    assert_ne!(
        pair_with(&home, &secrets, &service, &AtomicU64::new(NOW)),
        0
    );
    assert_eq!(chat(&secrets), None);
}

/// ADVS-12 with the name refused: the chat is paired, and no name says it is another.
#[test]
fn a_chat_whose_name_cannot_be_kept_is_paired_without_one() {
    let home = Home::new("name-refused");
    let vault = Arc::new(Vault::default());
    let secrets = Secrets::new(home.registry(), vault.clone());
    assert!(save(&home, &secrets, bot(BOT)));
    let titled = |id: u64, chat: u64, title: &str| {
        accepted(&format!(
            r#"{{"ok":true,"result":[{{"update_id":{id},"message":{{"chat":{{"id":{chat},"title":"{title}"}},"text":"123456"}}}}]}}"#
        ))
    };
    let now = AtomicU64::new(NOW);
    let first = Service(|_: &http::Request| titled(10, 42, "Example Group"));
    assert_eq!(pair_with(&home, &secrets, &first, &now), 0);
    let second = Service(|_: &http::Request| {
        // the old chat over itself, it and its name out and the new chat in; the new name refused
        *vault.refuse.lock().unwrap() = Some((4, true));
        titled(11, 43, "Second Group")
    });
    assert_eq!(pair_with(&home, &secrets, &second, &now), 0);
    assert_eq!(chat(&secrets).as_deref(), Some("43"));
    assert_eq!(keep::chat_name(&secrets).unwrap(), None);
}

/// ADVS-7 one step later, and ADVS-5 from the resident's side: a bot replaced, or a pairing begun, while the resident's
/// read is held open - what it brought is not obeyed, and its place in the messages is not written over the new one's.
#[test]
fn a_read_held_open_across_a_change_moves_nothing() {
    for change in ["bot", "pair"] {
        let home = Arc::new(Home::new(&format!("across-{change}")));
        let vault = Arc::new(Vault::default());
        let tasks = Arc::new(Tasks::default());
        let (held, backend) = (home.clone(), vault.clone());
        let service = Service(move |r: &http::Request| {
            assert!(r.url.contains("/getUpdates"));
            let secrets = Secrets::new(held.registry(), backend.clone());
            if change == "bot" {
                assert!(save(&held, &secrets, bot(OTHER)));
            } else {
                card::begin_pair(&*held, &secrets, &|| "123456".into(), &|_| true);
            }
            updates(&[(980, 42, "/pause"), (981, 42, "123456")])
        });
        let mut poller = resident(home.clone(), vault, tasks.clone(), service);
        poller.once(None).unwrap();
        assert!(!tasks.paused.load(Ordering::Relaxed), "{change}");
        let row = keep::pairing(&home.0).unwrap().unwrap_or_default();
        let place = row.get("update_offset").cloned().unwrap_or(Value::Null);
        assert_eq!(place, Value::Null, "{change}");
        assert_eq!(code_kept(&home).is_some(), change == "pair");
    }
}

/// ADVS-7 between two messages of one read.
#[test]
fn a_chat_forgotten_between_two_of_its_messages_is_not_obeyed_after() {
    let home = Arc::new(Home::new("between"));
    let vault = Arc::new(Vault::default());
    let tasks = Arc::new(Tasks::default());
    let (held, backend) = (home.clone(), vault.clone());
    let service = Service(move |r: &http::Request| {
        if r.url.contains("/getUpdates") {
            return updates(&[(10, 42, "hello"), (11, 42, "/pause")]);
        }
        let secrets = Secrets::new(held.registry(), backend.clone());
        card::forget(&*held, &"telegram".into(), &secrets);
        accepted("")
    });
    let mut poller = resident(home, vault, tasks.clone(), service);
    poller.once(None).unwrap();
    assert!(!tasks.paused.load(Ordering::Relaxed));
}

/// ADVS-8: the last place shown is taken, the next is not, and neither is any after a new process that sent no list.
#[test]
fn every_place_shown_can_be_cancelled_and_none_beyond() {
    let home = Arc::new(Home::new("places"));
    let vault = Arc::new(Vault::default());
    let tasks = Arc::new(Tasks::default());
    let service = |_: &http::Request| update(10, 42, NOW, "/list");
    let mut poller = resident(home.clone(), vault.clone(), tasks.clone(), Service(service));
    poller.once(None).unwrap();
    assert_eq!(
        poller.answer(&"/cancel task 20".into()),
        "task 20 is cancelled."
    );
    assert_eq!(
        poller.answer(&"/cancel task 21".into()),
        "That could not be done."
    );
    assert_eq!(
        poller.answer(&"/cancel task 22".into()),
        "The list has changed. Send /list again."
    );
    let mut again = resident(home, vault, tasks.clone(), Service(service));
    assert_eq!(
        again.answer(&"/cancel task 1".into()),
        "The list has changed. Send /list again."
    );
    assert_eq!(*tasks.cancelled.lock().unwrap(), ["fixture-20".into()]);
}

/// ADVS-16 with a code given before: it is the one under way again, and pairs.
#[test]
fn a_launch_that_fails_leaves_the_code_given_before() {
    let home = Home::new("before");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    assert!(save(&home, &secrets, bot(BOT)));
    let service = Service(|_: &http::Request| {
        card::begin_pair(&home, &secrets, &|| "654321".into(), &|_| false);
        updates(&[(10, 41, "654321"), (11, 42, "123456")])
    });
    assert_eq!(
        pair_with(&home, &secrets, &service, &AtomicU64::new(NOW)),
        0
    );
    assert_eq!(chat(&secrets).as_deref(), Some("42"));
}

fn rows(home: &Home) -> Vec<(String, i64)> {
    let connection = rusqlite::Connection::open(&home.0.path).unwrap();
    let mut asked = connection
        .prepare("SELECT state, tries FROM outbox ORDER BY item_id")
        .unwrap();
    let found = asked.query_map([], |row| Ok((row.get(0)?, row.get(1)?)));
    found.unwrap().map(Result::unwrap).collect()
}
/// One pass at `now`, the state's own clock on `clock`.
fn pass_at(home: &Home, secrets: &Secrets<'_>, service: &dyn http::Opener, now: f64) -> i64 {
    let catalogs = Catalogs::new(&home.1, Box::new(|| "en".into()));
    let seams = channels::Seams {
        opener: service,
        smtp: &|| unreachable!(),
        words: channels::Words {
            catalogs: &catalogs,
            locale: Some("en"),
            local: &Crt,
        },
    };
    channels::drain(home, secrets, &seams, Some(now)).unwrap()
}
fn hooked(home: &Home, secrets: &Secrets<'_>) {
    enable_webhook(home);
    assert!(save(
        home,
        secrets,
        webhook("https://first.example/a", "first")
    ));
}

/// ADVS-3: what the hour has no room for waits, asks for no courier until there is room, and goes then; and the hour is
/// counted from when each went, not from when its pass began.
#[test]
fn what_the_hour_has_no_room_for_goes_in_the_next() {
    let mut home = Home::new("next-hour");
    let clock = Arc::new(AtomicU64::new(NOW));
    let read = clock.clone();
    home.0.clock = Box::new(move || read.load(Ordering::Relaxed) as f64);
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    hooked(&home, &secrets);
    let now = NOW as f64;
    for _ in 0..30 {
        assert_eq!(enqueue(&home, now - 3601.0), 1);
    }
    for _ in 0..5 {
        assert_eq!(enqueue(&home, now), 1);
    }
    // each send takes ten seconds: the last of the thirty goes 290 s after the pass began
    let service = Service(|_: &http::Request| {
        clock.fetch_add(10, Ordering::Relaxed);
        accepted("")
    });
    assert_eq!(pass_at(&home, &secrets, &service, now), 30);
    assert_eq!(rows(&home)[30..], vec![("waiting".to_owned(), 0); 5]);
    assert!(!outbox::waiting(&home.0, now + 301.0).unwrap());
    assert_eq!(pass_at(&home, &secrets, &service, now + 301.0), 0);
    let service = Service(|_: &http::Request| accepted(""));
    // an hour after the pass began only those that went at its start are an hour old
    assert_eq!(pass_at(&home, &secrets, &service, now + 3625.0), 2);
    assert!(outbox::waiting(&home.0, now + 3900.0).unwrap());
    assert_eq!(pass_at(&home, &secrets, &service, now + 3900.0), 3);
    assert_eq!(rows(&home), vec![("sent".to_owned(), 1); 35]);
    // and one that is never sent is dropped at seven days, room or none
    assert_eq!(enqueue(&home, now + 3900.0), 1);
    assert!(outbox::waiting(&home.0, now + 3900.0 + outbox::MAX_AGE).unwrap());
}

/// ADVS-14 for the other answers: a body cut, or a time that ran out, after a success is a success; after anything else
/// it is not, and an answer with no status is none.
#[test]
fn only_the_status_says_whether_a_post_was_taken() {
    let answers = [
        (Some(204), Err(http::Fault::Timeout), false, true),
        (Some(200), Ok(vec![b'x']), true, true),
        (
            Some(200),
            Err(http::Fault::Raised("Odd".into())),
            false,
            true,
        ),
        (Some(302), Ok(vec![]), false, false),
        (Some(500), Err(http::Fault::Timeout), false, false),
        (None, Ok(vec![]), false, false),
    ];
    for (status, body, expired, taken) in answers {
        let said = format!("{status:?} {body:?} {expired}");
        let service = Service(|_: &http::Request| http::Answer {
            status,
            body: body.clone(),
            expired,
        });
        let posted = http::post("https://first.example/a", b"x", &[], 1.0, &service);
        assert_eq!(posted.is_ok(), taken, "{said}");
    }
    // what is asked for its body still needs it whole
    let service = Service(|_: &http::Request| http::Answer {
        status: Some(200),
        body: Err(http::Fault::Timeout),
        expired: false,
    });
    assert!(http::get("https://first.example/a", 1.0, &service, 10).is_err());
}

/// ADVS-15 one step later: a courier that ended during the last try leaves no row that waits for a fourth, or for seven
/// days; a try whose outcome alone cannot be written is still one of the three.
#[test]
fn a_try_is_counted_before_it_is_made() {
    let home = Home::new("counted");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    hooked(&home, &secrets);
    assert_eq!(enqueue(&home, home.clock() - 300.0), 1);
    let posts = AtomicU64::new(0);
    let service = Service(|_: &http::Request| {
        posts.fetch_add(1, Ordering::Relaxed);
        accepted("")
    });
    let sql = |text: &str| {
        let connection = rusqlite::Connection::open(&home.0.path).unwrap();
        connection.execute_batch(text).unwrap();
    };
    sql("CREATE TRIGGER no_outcome BEFORE UPDATE OF state ON outbox
         BEGIN SELECT RAISE(ABORT, 'no outcome'); END;");
    for _ in 0..5 {
        let _ = pass(&home, &secrets, &service);
        home.0.close();
    }
    assert_eq!(posts.load(Ordering::Relaxed), 3);
    assert_eq!(rows(&home), [("waiting".to_owned(), 3)]);
    sql("DROP TRIGGER no_outcome;");
    assert_eq!(drain(&home, &secrets, &service), 0);
    assert_eq!(posts.load(Ordering::Relaxed), 3);
    assert_eq!(rows(&home), [("dropped".to_owned(), 3)]);
}

/// ADVS-19: a pause during the pass stops it too, and what it did not reach waits.
#[test]
fn a_pause_during_a_pass_leaves_the_rest_waiting() {
    let home = Home::new("paused");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    hooked(&home, &secrets);
    for _ in 0..3 {
        assert_eq!(enqueue(&home, home.clock()), 1);
    }
    let paused = AtomicBool::new(false);
    let service = Service(|_: &http::Request| {
        paused.store(true, Ordering::Relaxed);
        accepted("")
    });
    let catalogs = Catalogs::new(&home.1, Box::new(|| "en".into()));
    let seams = channels::Seams {
        opener: &service,
        smtp: &|| unreachable!(),
        words: channels::Words {
            catalogs: &catalogs,
            locale: Some("en"),
            local: &Crt,
        },
    };
    let go_on = || !paused.load(Ordering::Relaxed);
    let sent = channels::drain_while(&home, &secrets, &seams, Some(home.clock()), &go_on);
    assert_eq!(sent.unwrap(), 1);
    let waits = ("waiting".to_owned(), 0);
    assert_eq!(rows(&home), [("sent".to_owned(), 1), waits.clone(), waits]);
}

/// Local time `before` hours from UTC until `change`, `after` hours from then on.
struct Changing(i64, i64, i64);
impl LocalClock for Changing {
    fn localtime(&self, seconds: f64) -> car_machine::pyval::Py<Tm> {
        let utc = seconds as i64;
        let local = utc + 3600 * if utc < self.0 { self.1 } else { self.2 };
        let day = car_adv_store::state::journal::utc_day(local as f64);
        let part = |range: std::ops::Range<usize>| day[range].parse().unwrap();
        Ok(Tm {
            year: part(0..4),
            mon: part(5..7),
            mday: part(8..10),
            hour: local.rem_euclid(86400) / 3600,
            min: local.rem_euclid(3600) / 60,
            sec: local.rem_euclid(60),
            wday: 0,
        })
    }
    fn mktime(
        &self,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
        _: i64,
    ) -> car_machine::pyval::Py<f64> {
        unreachable!()
    }
}

/// ADVS-10 in autumn, at every half hour of the days about each change, over a year's end and in a leap year: the
/// first of N days is N - 1 days of the calendar before today.
#[test]
fn the_first_of_so_many_days_is_a_day_of_the_calendar() {
    let first = |clock: &Changing, now: i64, days| {
        car_adv_control::control::analytics::first_day(clock, now as f64, days).unwrap()
    };
    let autumn = Changing(1_793_512_800, -4, -5); // 2026-11-01 06:00 UTC
    let late = 1_793_680_200; // 2026-11-02 23:30 there
    assert_eq!(first(&autumn, late, 1), "2026-11-02");
    assert_eq!(first(&autumn, late, 7), "2026-10-27");
    let spring = Changing(1_772_953_200, -5, -4);
    for (clock, change) in [(&autumn, 1_793_512_800), (&spring, 1_772_953_200)] {
        for half in -96..96 {
            let now = change + half * 1800;
            let tm = clock.localtime(now as f64).unwrap();
            for days in [7, 30, 90] {
                let noon = now - (tm.hour * 3600 + tm.min * 60) + 43_200;
                // noon of the first day, an hour's change to either side, is still that day
                let expected = clock.localtime((noon - (days - 1) * 86400) as f64).unwrap();
                let said = format!(
                    "{:04}-{:02}-{:02}",
                    expected.year, expected.mon, expected.mday
                );
                assert_eq!(first(clock, now, days), said, "{half} {days}");
            }
        }
    }
    let fixed = Changing(0, 9, 9);
    assert_eq!(first(&fixed, 1_767_225_600, 7), "2025-12-26"); // 2026-01-01 09:00 there
    assert_eq!(first(&fixed, 1_709_251_200, 2), "2024-02-29"); // 2024-03-01 09:00 there
}

/// ADVS-11 for the other damaged times, and the ordinary ones unchanged; a log that holds one is still read.
#[test]
fn any_time_is_rounded_down_to_its_minute() {
    let said = |at: Value| car_machine::pytext::py_str(&car_adv_store::watchlog::minute(&at));
    for (at, expected) in [
        (0.0, "0"),
        (59.9, "0"),
        (60.0, "60"),
        (1_800_000_059.5, "1800000000"),
        (-0.5, "-60"),
        (-60.0, "-60"),
        (-1e20, "-100000000000000005120"),
        (9.3e18, "9300000000000000000"),
    ] {
        assert_eq!(said(Value::Float(at)), expected, "{at}");
    }
    assert_eq!(said(Value::Float(1e300)).len(), 301);
    assert_eq!(said(Value::from(i64::MIN)), "-9223372036854775860");
    assert_eq!(said(Value::from(119)), "60");
    assert_eq!(said(Value::Float(f64::INFINITY)), "None");
    let line = |at: f64| {
        object([("answer", "tick".into()), ("at", Value::Float(at))])
            .into_object()
            .unwrap_or_else(|_| unreachable!())
    };
    let text = |value: Option<&Value>| car_machine::pytext::py_str(value.unwrap());
    let shown = car_adv_store::watchlog::entries(&[line(1e20), line(120.0)]);
    assert_eq!(shown[0].get("count"), Some(&2.into()));
    assert_eq!(shown[0].get("first"), Some(&120.into()));
    assert_eq!(text(shown[0].get("last")), "100000000000000005120");
    let shown = car_adv_store::watchlog::entries(&[line(-1e20), line(-60.0), line(-1e21)]);
    assert_eq!(text(shown[0].get("first")), "-999999999999999959040");
    assert_eq!(shown[0].get("last"), Some(&(-60).into()));
}

/// ADVS-1 at both edges, From as well as To: 78 bytes stay on one line, an address that fits a line of its own is
/// folded to it, and one longer than a line is not (measured on CPython 3.13's EmailMessage).
#[test]
fn an_address_is_folded_only_where_a_line_of_its_own_holds_it() {
    let of = |length: usize| {
        let (local, end) = ("a".repeat(60), ".org");
        let host = "b".repeat(length - local.len() - end.len() - 1);
        format!("{local}@{host}{end}")
    };
    for (length, from, to) in [
        (72, false, false),
        (73, true, false),
        (74, true, false),
        (75, true, true),
        (77, true, true),
        (78, false, false),
        (90, false, false),
    ] {
        let address = of(length);
        let made = channels::mime::flatten("Subject", &address, &address, "Test");
        let text = String::from_utf8(made).unwrap();
        for (name, folds) in [("From", from), ("To", to)] {
            let between = if folds { "\r\n " } else { " " };
            let line = format!("\r\n{name}:{between}{address}\r\n");
            assert!(text.contains(&line), "{name} {length}: {text}");
        }
    }
}

// ------------------------------------------------------------------------------------ after an independent review
/// Two Dashboards save two webhooks at once: whichever is kept is kept whole.
#[test]
fn two_saves_at_once_never_mix_two_services() {
    for name in ["webhook_url", "webhook_token"] {
        let home = Home::new("two-saves");
        let vault = Arc::new(Vault::default());
        let secrets = Secrets::new(home.registry(), vault.clone());
        assert!(save(
            &home,
            &secrets,
            webhook("https://old.example/o", "old")
        ));
        let (folder, shared) = (home.1.clone(), vault.clone());
        let (told, other_done) = std::sync::mpsc::channel();
        let threads = Arc::new(Mutex::new(Vec::new()));
        let kept = threads.clone();
        *vault.after.lock().unwrap() = Some((
            name,
            Box::new(move || {
                let other = std::thread::spawn(move || {
                    let home = Home::beside(&folder);
                    let secrets = Secrets::new(home.registry(), shared);
                    assert!(save(&home, &secrets, webhook("https://b.example/b", "b")));
                    home.0.close();
                    let _ = told.send(());
                });
                kept.lock().unwrap().push(other);
                let _ = other_done.recv_timeout(std::time::Duration::from_millis(700));
            }),
        ));
        // what is written over itself first is not where the two meet
        vault.values.lock().unwrap().clear();
        assert!(save(&home, &secrets, webhook("https://a.example/a", "a")));
        for thread in threads.lock().unwrap().drain(..) {
            thread.join().unwrap();
        }
        let pair = (vault.get("webhook_url"), vault.get("webhook_token"));
        let whole = [("https://a.example/a", "a"), ("https://b.example/b", "b")];
        assert!(
            whole.contains(&(
                pair.0.as_deref().unwrap_or(""),
                pair.1.as_deref().unwrap_or("")
            )),
            "{name}: {pair:?}"
        );
    }
}

/// A Dashboard that ends at any step of a save leaves the old channel, the new one or none: never an address without
/// its own token, nor a bot beside the other's chat, place in the messages or code.
#[test]
fn a_dashboard_that_ends_during_a_save_leaves_nothing_mixed() {
    let ends = |home: &Home, vault: &Arc<Vault>, step: usize, change: Value| {
        *vault.dies.lock().unwrap() = Some(step);
        let secrets = Secrets::new(home.registry(), vault.clone());
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            save(home, &secrets, change)
        }));
        *vault.dies.lock().unwrap() = None;
        home.0.close();
        ended.is_err()
    };
    let mut ended = 0;
    for step in 0..8 {
        let home = Home::new("ends");
        let vault = Arc::new(Vault::default());
        let secrets = Secrets::new(home.registry(), vault.clone());
        assert!(save(
            &home,
            &secrets,
            webhook("https://first.example/a", "first")
        ));
        let change = webhook("https://second.example/b", "second");
        ended += usize::from(ends(&home, &vault, step, change));
        let pair = (vault.get("webhook_url"), vault.get("webhook_token"));
        match pair.0.as_deref() {
            Some("https://first.example/a") => {
                assert_eq!(pair.1.as_deref(), Some("first"), "{step}")
            }
            Some(_) => assert_eq!(pair.1.as_deref(), Some("second"), "{step}"),
            None => {}
        }

        assert!(save(&home, &secrets, bot(BOT)));
        let first = Service(|_: &http::Request| update(980, 42, NOW, "123456"));
        assert_eq!(pair_with(&home, &secrets, &first, &AtomicU64::new(NOW)), 0);
        keep::begin_pairing(&home.0, &"654321".into(), home.clock()).unwrap();
        ended += usize::from(ends(&home, &vault, step, bot(OTHER)));
        let place = keep::pairing(&home.0)
            .unwrap()
            .unwrap()
            .get("update_offset")
            .cloned();
        match vault.get("telegram_token").as_deref() {
            Some(BOT) => {
                assert_eq!(vault.get("telegram_chat").as_deref(), Some("42"), "{step}");
                assert_eq!(place, Some(981_i64.into()), "{step}");
            }
            Some(_) => {
                assert_eq!(vault.get("telegram_chat"), None, "{step}");
                assert_eq!(
                    (place, code_kept(&home)),
                    (Some(Value::Null), None),
                    "{step}"
                );
            }
            None => {}
        }
    }
    assert!(ended >= 10, "{ended}");
}

/// A save refused for good because the token cannot be written says nothing was saved, and that is so: the old address
/// still gets the old token.
#[test]
fn a_token_that_cannot_be_written_leaves_the_old_pair() {
    let home = Home::new("old-pair");
    let vault = Arc::new(Vault::default());
    let secrets = Secrets::new(home.registry(), vault.clone());
    hooked(&home, &secrets);
    vault.fail_token.store(true, Ordering::Relaxed);
    assert!(!save(
        &home,
        &secrets,
        webhook("https://second.example/b", "second")
    ));
    assert_eq!(
        vault.get("webhook_url").as_deref(),
        Some("https://first.example/a")
    );
    assert_eq!(vault.get("webhook_token").as_deref(), Some("first"));
}

/// The bot's own name is asked over the network: a chat forgotten during that request is not obeyed after it.
#[test]
fn a_chat_forgotten_while_the_bots_name_is_asked_is_not_obeyed() {
    let home = Arc::new(Home::new("asked"));
    let vault = Arc::new(Vault::default());
    let tasks = Arc::new(Tasks::default());
    let (held, backend) = (home.clone(), vault.clone());
    let service = Service(move |r: &http::Request| {
        if r.url.contains("/getUpdates") {
            return update(10, 42, NOW, "/pause@MyBot");
        }
        if r.url.contains("/getMe") {
            let secrets = Secrets::new(held.registry(), backend.clone());
            card::forget(&*held, &"telegram".into(), &secrets);
            return accepted(r#"{"ok":true,"result":{"username":"MyBot"}}"#);
        }
        accepted("")
    });
    let mut poller = resident(home, vault, tasks.clone(), service);
    poller.once(None).unwrap();
    assert!(!tasks.paused.load(Ordering::Relaxed));
}

/// A pairing begun between two messages of one read: the second is not obeyed.
#[test]
fn a_pairing_begun_between_two_messages_stops_the_second() {
    let home = Arc::new(Home::new("begun"));
    let tasks = Arc::new(Tasks::default());
    let held = home.clone();
    let service = Service(move |r: &http::Request| {
        if r.url.contains("/getUpdates") {
            return updates(&[(10, 42, "hello"), (11, 42, "/pause")]);
        }
        keep::begin_pairing(&held.0, &"123456".into(), NOW as f64).unwrap();
        accepted("")
    });
    let mut poller = resident(home, Arc::new(Vault::default()), tasks.clone(), service);
    poller.once(None).unwrap();
    assert!(!tasks.paused.load(Ordering::Relaxed));
}

/// A code's two minutes are real ones: a clock that stands, or is set back, gives it no more.
#[test]
fn a_clock_that_does_not_go_on_gives_a_code_no_more_time() {
    let home = Home::new("stands");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    assert!(save(&home, &secrets, bot(BOT)));
    let now = NOW as f64;
    keep::begin_pairing(&home.0, &"123456".into(), now + 1.0 - keep::PAIR_SECONDS).unwrap();
    let service = Service(|_: &http::Request| {
        std::thread::sleep(std::time::Duration::from_millis(1300));
        update(10, 42, NOW, "123456")
    });
    let paired = channels::pair(&home, &secrets, &service, &|| now, &|_| ()).unwrap();
    assert_ne!(paired, 0);
    assert_eq!(chat(&secrets), None);
}

/// A bot that never answers is not waited for to the end of its code once another bot and code took its place.
#[test]
fn a_silent_bot_is_left_for_the_one_that_replaced_it() {
    let home = Home::new("silent");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    assert!(save(&home, &secrets, bot(BOT)));
    let service = Service(|r: &http::Request| {
        if r.url.contains(OTHER) {
            return update(1, 42, NOW, "654321");
        }
        assert_eq!(
            keep::read(&secrets, "telegram_token").unwrap().as_deref(),
            Some(BOT)
        );
        assert!(save(&home, &secrets, bot(OTHER)));
        card::begin_pair(&home, &secrets, &|| "654321".into(), &|_| true);
        http::Answer {
            status: Some(409),
            ..accepted("")
        }
    });
    assert_eq!(pair_with_sleep(&home, &secrets, &service), 0);
    assert_eq!(chat(&secrets).as_deref(), Some("42"));
}
fn pair_with_sleep(home: &Home, secrets: &Secrets<'_>, service: &dyn http::Opener) -> i32 {
    keep::begin_pairing(&home.0, &"123456".into(), home.clock()).unwrap();
    channels::pair(home, secrets, service, &|| NOW as f64, &|_| ()).unwrap()
}

/// The state keeps so many rows and forgets sent ones first: a pass counts what it sent itself.
#[test]
fn rows_forgotten_during_a_pass_give_no_more_room() {
    let home = Home::new("forgotten");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    hooked(&home, &secrets);
    for hour in 0..2 {
        for _ in 0..20 {
            assert_eq!(enqueue(&home, (NOW - 7200 * (2 - hour)) as f64), 1);
        }
    }
    let connection = rusqlite::Connection::open(&home.0.path).unwrap();
    let connection = Mutex::new(connection);
    let posts = AtomicU64::new(0);
    let service = Service(|_: &http::Request| {
        posts.fetch_add(1, Ordering::Relaxed);
        let connection = connection.lock().unwrap();
        connection
            .execute("DELETE FROM outbox WHERE state = 'sent'", [])
            .unwrap();
        accepted("")
    });
    assert_eq!(drain(&home, &secrets, &service), 30);
    assert_eq!(posts.load(Ordering::Relaxed), 30);
}

/// A try the state takes no count of, and says nothing of, is not made.
#[test]
fn a_try_that_was_not_counted_is_not_made() {
    let home = Home::new("ignored");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    hooked(&home, &secrets);
    assert_eq!(enqueue(&home, home.clock()), 1);
    let connection = rusqlite::Connection::open(&home.0.path).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER quiet BEFORE UPDATE OF tries ON outbox BEGIN SELECT RAISE(IGNORE); END;",
        )
        .unwrap();
    let service = Service(|_: &http::Request| panic!("sent"));
    assert!(pass(&home, &secrets, &service).is_err());
}

/// A secret that cannot be read for a while costs a notice none of its three tries.
#[test]
fn a_secret_that_cannot_be_read_costs_no_try() {
    let home = Home::new("unread");
    let vault = Arc::new(Vault::default());
    let secrets = Secrets::new(home.registry(), vault.clone());
    hooked(&home, &secrets);
    assert_eq!(enqueue(&home, home.clock() - 300.0), 1);
    let posts = AtomicU64::new(0);
    let service = Service(|_: &http::Request| {
        posts.fetch_add(1, Ordering::Relaxed);
        accepted("")
    });
    vault.fail_read.store(true, Ordering::Relaxed);
    for _ in 0..4 {
        assert!(pass(&home, &secrets, &service).is_err());
        assert_eq!(rows(&home), [("waiting".to_owned(), 0)]);
    }
    vault.fail_read.store(false, Ordering::Relaxed);
    assert_eq!(drain(&home, &secrets, &service), 1);
    assert_eq!(rows(&home), [("sent".to_owned(), 1)]);
}

/// Push notices turned off and on again during a send: what waited from before is not sent by this pass either.
#[test]
fn off_and_on_again_during_a_pass_ends_it() {
    use car_adv_store::state::arming::Move;
    let mut home = Home::new("again");
    let clock = Arc::new(AtomicU64::new(NOW));
    let read = clock.clone();
    home.0.clock = Box::new(move || read.load(Ordering::Relaxed) as f64);
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    let change = |state: &str, reason: Value| {
        let options = Move {
            actor: "dashboard".into(),
            reason,
            ..Move::default()
        };
        let moved = home
            .0
            .move_capability(&PUSH.into(), &state.into(), &options);
        assert!(moved.unwrap().0);
    };
    change("armed", Value::Null);
    hooked(&home, &secrets);
    for _ in 0..2 {
        assert_eq!(enqueue(&home, home.clock()), 1);
    }
    let posts = AtomicU64::new(0);
    let service = Service(|_: &http::Request| {
        if posts.fetch_add(1, Ordering::Relaxed) == 0 {
            clock.fetch_add(5, Ordering::Relaxed);
            change("off", "disarmed".into());
            change("armed", Value::Null);
        }
        accepted("")
    });
    drain(&home, &secrets, &service);
    drain(&home, &secrets, &service);
    assert_eq!(posts.load(Ordering::Relaxed), 1);
    assert_eq!(rows(&home)[1].0, "dropped");
}

/// A pass held up at its very start - another process had the state - still dates a refusal when it came.
#[test]
fn a_pass_held_up_at_its_start_dates_its_refusals_right() {
    let mut home = Home::new("held-up");
    let midnight = (NOW - NOW % 86400 + 86400) as f64;
    let began: Arc<Mutex<Option<std::time::Instant>>> = Arc::default();
    let read = began.clone();
    home.0.clock = Box::new(move || {
        let on = read
            .lock()
            .unwrap()
            .map_or(0.0, |at| at.elapsed().as_secs_f64());
        midnight - 1.0 + on
    });
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    hooked(&home, &secrets);
    for _ in 0..2 {
        assert_eq!(enqueue(&home, midnight - 1.0), 1);
    }
    for _ in 1..outbox::TRIPWIRE {
        let code = "refused_webhook_4xx".into();
        home.0
            .counted(&PUSH.into(), &code, &Value::Float(midnight + 1.0))
            .unwrap();
    }
    let other = rusqlite::Connection::open(&home.0.path).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let other = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        other.execute_batch("COMMIT").unwrap();
    });
    let posts = AtomicU64::new(0);
    let service = Service(|_: &http::Request| {
        posts.fetch_add(1, Ordering::Relaxed);
        http::Answer {
            status: Some(403),
            ..accepted("")
        }
    });
    *began.lock().unwrap() = Some(std::time::Instant::now());
    assert_eq!(pass_at(&home, &secrets, &service, midnight - 1.0), 0);
    other.join().unwrap();
    assert_eq!(posts.load(Ordering::Relaxed), 1);
}

/// A channel that refused for the twentieth time gets no more in that pass, also where it could not be turned off.
#[test]
fn a_channel_that_cannot_be_turned_off_is_left_for_the_pass() {
    let home = Home::new("cannot");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    hooked(&home, &secrets);
    for _ in 0..3 {
        assert_eq!(enqueue(&home, home.clock()), 1);
    }
    for _ in 1..outbox::TRIPWIRE {
        let code = "refused_webhook_4xx".into();
        home.0.counted(&PUSH.into(), &code, &Value::Null).unwrap();
    }
    let connection = rusqlite::Connection::open(&home.0.path).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER moved BEFORE UPDATE OF generation ON meta
             BEGIN SELECT RAISE(ABORT, 'moved'); END;",
        )
        .unwrap();
    let posts = AtomicU64::new(0);
    let service = Service(|_: &http::Request| {
        posts.fetch_add(1, Ordering::Relaxed);
        http::Answer {
            status: Some(403),
            ..accepted("")
        }
    });
    drain(&home, &secrets, &service);
    assert_eq!(posts.load(Ordering::Relaxed), 1);
    connection.execute_batch("DROP TRIGGER moved").unwrap();
}

/// The days shown end today: a day after it, read before the clock was set back, is left out.
#[test]
fn a_day_after_today_is_not_shown() {
    let row = |day: &str| {
        object([("day", day.into())])
            .into_object()
            .unwrap_or_else(|_| unreachable!())
    };
    let rows = vec![row("2026-03-08"), row("2026-03-09"), row("2026-03-10")];
    let shown = car_adv_control::control::analytics::up_to(rows, "2026-03-09");
    assert_eq!(shown, [row("2026-03-08"), row("2026-03-09")]);
}

/// A courier's surroundings: the mutex busy for so many looks, and a pause a request can set.
struct World {
    home: Arc<Home>,
    vault: Arc<Vault>,
    opener: Arc<dyn http::Opener>,
    catalogs: Catalogs,
    busy: AtomicU64,
    paused: Arc<AtomicBool>,
}
impl World {
    fn new(home: &Arc<Home>, vault: Arc<Vault>, opener: impl http::Opener + 'static) -> World {
        World {
            home: home.clone(),
            vault,
            opener: Arc::new(opener),
            catalogs: Catalogs::new(&home.1, Box::new(|| "en".into())),
            busy: AtomicU64::new(0),
            paused: Arc::default(),
        }
    }
    fn courier(&self, mode: &[&str]) -> i32 {
        let argv: Vec<String> = ["--home", "H"]
            .iter()
            .chain(mode)
            .map(|each| each.to_string())
            .collect();
        car_adv_courier::courier::main::main_with(&argv, self)
    }
}
impl car_adv_courier::courier::main::World for World {
    fn runtime(&self, _: &Paths) -> Result<car_adv_courier::courier::main::SharedRuntime, ()> {
        Ok(self.home.clone())
    }
    fn backend(&self) -> Arc<dyn Backend> {
        self.vault.clone()
    }
    fn opener(&self) -> Arc<dyn http::Opener> {
        self.opener.clone()
    }
    fn smtp(&self) -> Box<dyn channels::smtp::Wire> {
        unreachable!()
    }
    fn catalogs(&self) -> &Catalogs {
        &self.catalogs
    }
    fn local(&self) -> &dyn LocalClock {
        &Crt
    }
    fn paused(&self, _: &Paths) -> Option<bool> {
        Some(self.paused.load(Ordering::Relaxed))
    }
    fn clock(&self) -> f64 {
        NOW as f64
    }
    fn sleep(&self, _: f64) {}
    fn server(&self) -> car_adv_courier::courier::resident::ServerFactory {
        unreachable!()
    }
    fn poller(&self) -> car_adv_courier::courier::resident::Poller {
        unreachable!()
    }
    fn lock(&self, _: &Paths, _: bool) -> Result<Box<dyn std::any::Any>, &'static str> {
        let left = self.busy.load(Ordering::Relaxed);
        self.busy.store(left.saturating_sub(1), Ordering::Relaxed);
        if left > 0 {
            Err("mutex_busy")
        } else {
            Ok(Box::new(()))
        }
    }
    fn paths(&self, _: &str) -> Result<Paths, ()> {
        Ok(self.home.0.paths.clone())
    }
}

/// A pairing begun while a pass has the courier's mutex: its courier waits for it, and the pass ends for it.
#[test]
fn a_pairing_waits_for_the_pass_and_the_pass_ends_for_it() {
    let home = Arc::new(Home::new("busy"));
    let vault = Arc::new(Vault::default());
    let secrets = Secrets::new(home.registry(), vault.clone());
    assert!(save(&home, &secrets, bot(BOT)));
    hooked(&home, &secrets);
    for _ in 0..3 {
        assert_eq!(enqueue(&home, home.clock()), 1);
    }
    let held = home.clone();
    let world = World::new(
        &home,
        vault,
        Service(move |r: &http::Request| {
            if r.url.contains("/getUpdates") {
                return update(1, 42, NOW, "123456");
            }
            keep::begin_pairing(&held.0, &"123456".into(), NOW as f64).unwrap();
            accepted("")
        }),
    );
    assert_eq!(world.courier(&[]), 0);
    let waits = ("waiting".to_owned(), 0);
    assert_eq!(
        rows(&home),
        [("sent".to_owned(), 1), waits.clone(), waits.clone()]
    );
    world.busy.store(1000, Ordering::Relaxed);
    assert_eq!(world.courier(&["--pair"]), 3);
    assert_eq!(world.courier(&[]), 3);
    world.busy.store(40, Ordering::Relaxed);
    assert_eq!(world.courier(&["--pair"]), 0);
    assert_eq!(chat(&secrets).as_deref(), Some("42"));
}

/// Paused during the pass: the feed's request after it is not made either.
#[test]
fn a_pause_during_the_pass_stops_the_feed_after_it() {
    let home = Arc::new(Home::new("feed"));
    let vault = Arc::new(Vault::default());
    let secrets = Secrets::new(home.registry(), vault.clone());
    hooked(&home, &secrets);
    let asked = Arc::new(AtomicU64::new(0));
    let paused = Arc::new(AtomicBool::new(false));
    let (count, pause) = (asked.clone(), paused.clone());
    let mut world = World::new(
        &home,
        vault,
        Service(move |r: &http::Request| {
            if r.url == "https://first.example/a" {
                pause.store(true, Ordering::Relaxed);
            } else {
                count.fetch_add(1, Ordering::Relaxed);
            }
            accepted("")
        }),
    );
    world.paused = paused;
    let _ = world.courier(&["--feed"]);
    assert_eq!(asked.load(Ordering::Relaxed), 1);
    assert_eq!(enqueue(&home, home.clock()), 1);
    let _ = world.courier(&["--feed"]);
    assert_eq!(asked.load(Ordering::Relaxed), 1);
}

// ------------------------------------------------------------------------------------ WADV2-2: the watcher's own end
/// Push notices as the watcher `pid` has them, over `home`'s state and core's heartbeat in `store`; the courier's starts
/// counted.
struct Watcher {
    code: car_adv::engine::push::PushNotices,
    started: Arc<AtomicU64>,
}
const OWN: i64 = 700;
const SIGN_IN: &str = "00000000000abcde";
impl Watcher {
    fn new(home: &Arc<Home>, store: &Arc<Mutex<car_store::Store>>, paused: bool) -> Watcher {
        Self::with_pause(home, store, Arc::new(move |_| Some(paused)))
    }

    fn with_pause(
        home: &Arc<Home>,
        store: &Arc<Mutex<car_store::Store>>,
        paused: car_adv::engine::push::Paused,
    ) -> Watcher {
        use car_adv::capabilities::{Binding, Code};
        use car_adv::engine::push;
        use car_adv_store::state::scoped::Scoped;
        let started = Arc::new(AtomicU64::new(0));
        let count = started.clone();
        let mut code = push::PushNotices::new(
            home.0.paths.clone(),
            paused,
            Arc::new(move |_, _| {
                count.fetch_add(1, Ordering::Relaxed);
                true
            }),
        );
        let store = store.clone();
        code.before = Some(Arc::new(move |_| {
            let status = store.lock().unwrap().watcher_status().unwrap()?;
            push::ended(&status, OWN, Some(SIGN_IN), Some(NOW as f64 - 5000.0))
        }));
        let home = home.clone();
        let binding = Binding::scope(
            PUSH,
            Arc::new(move |act: &mut dyn FnMut(&Scoped<'_>)| {
                let (on, verdict, armed) = (|| true, |_: &Value| Value::Null, |_: &Value| true);
                act(&Scoped {
                    state: &home.0,
                    capability: PUSH.into(),
                    on: Some(&on),
                    verdict: Some(&verdict),
                    armed: Some(&armed),
                });
                true
            }),
        );
        let _ = code.bind(binding);
        Watcher { code, started }
    }
    fn tick(&mut self) {
        use car_adv::capabilities::{Code, Said};
        struct Nothing;
        impl car_policy::plug::View for Nothing {}
        if let Ok(Said::Errand(errand)) = self.code.tick(&Nothing) {
            errand.run(&Nothing, &mut |_| Ok(Value::Null)).unwrap();
        }
    }
}
/// A home whose person has push notices of `events` on by ntfy, and core's state beside it.
fn pushed(
    case: &str,
    events: &[car_adv_machine::vocabulary::CourierEvent],
) -> (Arc<Home>, Arc<Mutex<car_store::Store>>) {
    let home = Arc::new(Home::new(case));
    let bits: i64 = events
        .iter()
        .map(|each| car_adv::engine::push::bit(*each))
        .sum();
    for (key, value) in [("ntfy", 1), ("push_events", bits)] {
        let meta = home.0.meta().unwrap();
        let generation = meta.get("generation").unwrap();
        let (value, actor) = (value.into(), "dashboard".into());
        home.0
            .set_option(
                &PUSH.into(),
                &key.into(),
                &value,
                generation,
                &actor,
                &Value::Null,
            )
            .unwrap();
    }
    let folder = Path::new(&home.0.paths.state_dir).to_path_buf();
    let store = car_store::Store::open(&folder, Arc::new(car_control::host::Probe)).unwrap();
    (home, Arc::new(Mutex::new(store)))
}
fn beat(store: &Mutex<car_store::Store>, pid: i64, at: f64) {
    let beat = car_store::watcher::Beat {
        pid,
        session_id: "session".into(),
        started_at: Value::Float(at - 60.0),
        ok: true,
        engine_state: "ok".into(),
        code_version: "0".into(),
        usage: None,
        awake_since: Value::Null,
        memory_peak: Value::Null,
        sign_in: SIGN_IN.into(),
        booted_at: Value::Float(NOW as f64 - 5000.0),
        homes: Value::Null,
    };
    store.lock().unwrap().heartbeat(at, &beat).unwrap();
}
fn told(home: &Home) -> Vec<String> {
    let connection = rusqlite::Connection::open(&home.0.path).unwrap();
    let mut asked = connection
        .prepare("SELECT event FROM outbox ORDER BY item_id")
        .unwrap();
    let found = asked.query_map([], |row| row.get(0));
    found.unwrap().map(Result::unwrap).collect()
}

/// A watcher that starts tells once how the one before it ended, and starts the courier for it in that same tick.
#[test]
fn a_starting_watcher_tells_once_how_the_one_before_it_ended() {
    use car_adv_machine::vocabulary::CourierEvent::{Recovered, Restarted, StoppedUnexpectedly};
    let last = NOW as f64 - 30.0;
    let (both, stop) = ([StoppedUnexpectedly, Restarted], [StoppedUnexpectedly]);
    // what is picked, how it ended (a mark, or a crash and whether crash_restart started it again), what is told
    type Case<'a> = (
        &'a str,
        &'a [car_adv_machine::vocabulary::CourierEvent],
        Option<&'a str>,
        Option<bool>,
        &'a [&'a str],
    );
    let cases: [Case; 9] = [
        ("crashed", &both, None, None, &["stopped_unexpectedly"]),
        ("left", &both, None, Some(false), &["stopped_unexpectedly"]),
        ("again", &both, None, Some(true), &["restarted"]),
        (
            "again-stop",
            &stop,
            None,
            Some(true),
            &["stopped_unexpectedly"],
        ),
        ("guard", &both, Some("memory_guard"), None, &["restarted"]),
        ("guard-stop", &stop, Some("memory_guard"), None, &[]),
        ("clean", &both, Some("clean"), None, &[]),
        ("clean-row", &both, Some("clean"), Some(true), &[]),
        ("unpicked", &[Recovered], None, Some(true), &[]),
    ];
    for (case, events, mark, restarted, expected) in cases {
        let (home, store) = pushed(&format!("starting-watcher-{case}"), events);
        // an old restart is of another end
        home.0
            .restart_noted(&1.into(), &true.into(), &Value::Float(last - 900.0))
            .unwrap();
        beat(&store, 600, last);
        if let Some(mark) = mark {
            store
                .lock()
                .unwrap()
                .watcher_ended(last + 1.0, mark)
                .unwrap();
        }
        if let Some(restarted) = restarted {
            let at = Value::Float(last + 6.0);
            home.0
                .restart_noted(&1.into(), &restarted.into(), &at)
                .unwrap();
        }
        let mut watcher = Watcher::new(&home, &store, false);
        watcher.tick();
        assert_eq!(told(&home), expected, "{case}");
        assert_eq!(
            watcher.started.load(Ordering::Relaxed),
            expected.len() as u64,
            "{case}"
        );
        // the next ticks, and the next watcher where this one ended before its first heartbeat
        watcher.tick();
        Watcher::new(&home, &store, false).tick();
        assert_eq!(told(&home), expected, "{case} again");
    }
}

/// Nothing is told while recovery is paused, of a watcher that went with Windows, or of the one that asks itself.
#[test]
fn an_end_that_is_no_news_is_not_told() {
    use car_adv_machine::vocabulary::CourierEvent::{Restarted, StoppedUnexpectedly};
    let (home, store) = pushed("no-news", &[StoppedUnexpectedly, Restarted]);
    Watcher::new(&home, &store, false).tick();
    beat(&store, 600, NOW as f64 - 30.0);
    Watcher::new(&home, &store, true).tick();
    let status = store.lock().unwrap().watcher_status().unwrap().unwrap();
    let ended = car_adv::engine::push::ended;
    let boot = NOW as f64 - 5000.0;
    assert_eq!(
        ended(&status, OWN, Some(SIGN_IN), Some(NOW as f64 - 10.0)),
        None
    );
    assert_eq!(
        ended(&status, OWN, Some("00000000000abcdf"), Some(boot)),
        None
    );
    assert!(ended(&status, OWN, Some(SIGN_IN), Some(boot)).is_some());
    beat(&store, OWN, NOW as f64 - 5.0);
    Watcher::new(&home, &store, false).tick();
    assert_eq!(told(&home), [""; 0]);
}

/// The memory guard's stop is told by the watcher after it, not by the one that is about to end.
#[test]
fn the_memory_guards_stop_waits_for_the_next_start() {
    use car_adv::capabilities::{Code, Said};
    use car_adv_machine::vocabulary::CourierEvent::{Restarted, StoppedUnexpectedly};
    let (home, store) = pushed("guard-notice", &[StoppedUnexpectedly, Restarted]);
    let mut watcher = Watcher::new(&home, &store, false);
    let facts = object([
        ("kind", "memory_stopped".into()),
        ("at", Value::Float(NOW as f64)),
    ]);
    assert!(matches!(watcher.code.notice(&facts), Ok(Said::Defer)));
    assert_eq!(told(&home), [""; 0]);
}

#[test]
fn a_temporarily_unreadable_pause_does_not_lose_the_previous_end() {
    use car_adv_machine::vocabulary::CourierEvent::StoppedUnexpectedly;
    let (home, store) = pushed("paused-unreadable", &[StoppedUnexpectedly]);
    beat(&store, 600, NOW as f64 - 30.0);
    let first = AtomicBool::new(true);
    let mut watcher = Watcher::with_pause(
        &home,
        &store,
        Arc::new(move |_| (!first.swap(false, Ordering::Relaxed)).then_some(false)),
    );
    watcher.tick();
    assert!(told(&home).is_empty());
    beat(&store, OWN, NOW as f64);
    watcher.tick();
    watcher.tick();
    assert_eq!(told(&home), ["stopped_unexpectedly"]);
}

#[test]
fn pruning_keeps_the_hour_of_deliveries_even_for_old_notices() {
    let home = Home::new("sent-lately");
    let now = home.clock();
    assert_eq!(enqueue(&home, now - 3601.0), 1);
    home.0
        .writing(|db| {
            db.execute_batch(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<500)
            INSERT INTO outbox(channel,event,at,tries,state)
            SELECT channel,event,at,tries,state FROM outbox,n",
            )
            .unwrap();
            db.execute(
                "UPDATE outbox SET state='sent', finished_at=? WHERE item_id=1",
                [now],
            )
            .unwrap();
            car_adv_store::state::journal::prune(db, now)
        })
        .unwrap();
    assert_eq!(outbox::sent_lately(&home.0, now).unwrap(), 1);
    assert_eq!(outbox::due(&home.0, now).unwrap().len(), 499);
    home.0
        .writing(|db| car_adv_store::state::journal::prune(db, now + 7.0 * 86400.0))
        .unwrap();
    assert!(told(&home).is_empty());
}

#[test]
fn a_delayed_title_cannot_rename_the_new_telegram_chat() {
    let home = Arc::new(Home::new("delayed-name"));
    let vault = Arc::new(Vault::default());
    let service = Service(|_: &http::Request| {
        accepted(&format!(
            r#"{{"ok":true,"result":[{{"update_id":10,"message":{{"date":{NOW},"chat":{{"id":42,"title":"Old group"}},"text":"/pause"}}}}]}}"#
        ))
    });
    let tasks = Arc::new(Tasks::default());
    let mut poller = resident(home.clone(), vault.clone(), tasks.clone(), service);
    let calls = AtomicU64::new(0);
    let switched = vault.clone();
    poller.clock = Arc::new(move || {
        // After the offset and ownership checks, as stands asks about pairing.
        if calls.fetch_add(1, Ordering::Relaxed) == 2 {
            Secrets::new(home.registry(), switched.clone())
                .write(PUSH, &"telegram_chat".into(), &"43".into())
                .unwrap();
        }
        NOW as f64
    });
    poller.once(None).unwrap();
    assert_eq!(vault.get("telegram_chat").as_deref(), Some("43"));
    assert_eq!(vault.get("telegram_chat_name"), None);
    assert!(!tasks.paused.load(Ordering::Relaxed));
}

#[test]
fn the_advanced_journal_holds_both_bounds_between_prune_passes() {
    let home = Home::new("journal");
    let now = home.clock();
    let null = &Value::Null;
    home.0
        .writing(|db| {
            db.execute("DELETE FROM journal", []).unwrap();
            db.execute(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<5000)
            INSERT INTO journal(at,code) SELECT ?, 'armed' FROM n",
                [now],
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
    for (at, expected) in [(now, 5000), (now + 91.0 * 86400.0, 1)] {
        home.0
            .note(
                &"armed".into(),
                null,
                null,
                null,
                null,
                null,
                &Value::Float(at),
            )
            .unwrap();
        let db = rusqlite::Connection::open(&home.0.path).unwrap();
        let count: i64 = db
            .query_row("SELECT count(*) FROM journal", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, expected);
    }
}

#[test]
fn pruning_between_passes_keeps_the_last_hours_successes() {
    let home = Home::new("case-hour");
    let secrets = Secrets::new(home.registry(), Arc::new(Vault::default()));
    hooked(&home, &secrets);
    for hour in 0..2 {
        for _ in 0..15 {
            assert_eq!(enqueue(&home, home.clock() - 7200.0 * (2 - hour) as f64), 1);
        }
    }
    let service = Service(|_: &http::Request| accepted(""));
    let connection = rusqlite::Connection::open(&home.0.path).unwrap();
    connection
        .execute(
            "UPDATE outbox SET at=?1",
            [home.clock() - 7.0 * 86400.0 + 1.0],
        )
        .unwrap();
    assert_eq!(drain(&home, &secrets, &service), 30);
    car_adv_store::state::journal::prune(&connection, home.clock() + 2.0).unwrap();
    assert_eq!(enqueue(&home, home.clock() + 2.0), 1);
    assert_eq!(pass_at(&home, &secrets, &service, home.clock() + 3.0), 0);
}
