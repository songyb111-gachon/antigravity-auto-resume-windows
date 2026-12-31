//! advserve's calls of seat proxy5c (proxy completion part 5, the accounts and the auto-switch): the saved accounts
//! (`profiles.Profiles`), Codex's sign-in file (`codex/authfile.py`), the switch (`codex/swap.py`) and the account's
//! pure readings (`codex/account.py`) as car-adv's, every hand of the test's asked back (advproxy
//! `proxy5c_accounts.py` forwards them). Call `p5c` with `method` the function's dotted name.
//!
//! What crosses: a `Profiles` the test made is a session of the test's (its number is `store`); car-adv's
//! [`Profiles`] over it has a [`Host`] whose seal, opening, lock, private access list, sweep and put-back are asked of
//! that object (its `seal=`, `open_=`, `lock=`, `clock=` - or, where the test handed none, the reference's own
//! defaults as the test has them patched: the seal is then the harness's stand-in of win/dpapi, never DPAPI). A switch's
//! world (the process rows, the app servers this process holds, whether the app runs, the clock and the sleep of the
//! waits, the private access list) is asked of the call's own asker, answered only by the test's patch of the
//! reference's seam (`swap._inventory`, `swap._app_running`, `authfile._PRIVATE`): unpatched, no process row is read,
//! the app counts as running and no access list is changed outside the run's temp tree. A `restart` the test handed
//! is asked with `between` crossing back to car-adv here ([`ask_serving`]); none handed is refused (HELD: nothing is
//! closed), as is a `read_real` or a `session_for` the test did not hand - no real Codex, app or sign-in file.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use car_adv::capabilities::Raised;
use car_adv_codex::codex::account;
use car_adv_codex::codex::account::{Opener, Session as CodexSession};
use car_adv_codex::codex::authfile;
use car_adv_codex::codex::authfile::{Fault as AuthFault, Scratch};
use car_adv_codex::codex::swap;
use car_adv_store::profiles;
use car_adv_store::profiles::{Profiles, bytes_value, value_bytes};
use car_adv_store::state::seam::Tokens;
use car_adv_store::state::seam::accounts::{Failure, Host};
use car_machine::json::{Map, Str, Value};

use crate::proxied::int;
use crate::wire::{self, field, text, word};
use crate::{Fault, float, integer, list, object};

// ------------------------------------------------------------------ asking the test

/// `{"ask": "p5c", "session", "name", ...fields}` and the test's answer.
fn ask(session: i64, name: &str, fields: Vec<(&str, Value)>) -> Result<Value, Raised> {
    let mut all = vec![("session", int(session)), ("name", text(name))];
    all.extend(fields);
    wire::ask("p5c", all)
}

/// [`ask`], with the test's nested calls offered to `serve` first: a call it answers (a `between` handed to the test's
/// restart, which only this frame holds) is answered here, every other one as advserve answers any (`handle`).
fn ask_serving(
    session: i64,
    name: &str,
    fields: Vec<(&str, Value)>,
    serve: &mut dyn FnMut(&Value) -> Option<Value>,
) -> Result<Value, Raised> {
    let mut all = vec![("session", int(session)), ("name", text(name))];
    all.extend(fields);
    ask_serving_as("p5c", all, serve)
}

/// [`ask_serving`] for an ask of any kind (`{"ask": kind, ...fields}`): proxy5c2's MALR restart asks as `p4b2`.
pub fn ask_serving_as(
    kind: &str,
    fields: Vec<(&str, Value)>,
    serve: &mut dyn FnMut(&Value) -> Option<Value>,
) -> Result<Value, Raised> {
    let mut map = Map::new();
    map.insert(Str::new("ask"), text(kind));
    for (key, value) in fields {
        map.insert(Str::new(key), value);
    }
    wire::write(&Value::Object(map));
    loop {
        let Some(line) = wire::read() else {
            std::process::exit(0);
        };
        if !matches!(field(&line, "call"), Value::Null) {
            let reply = match serve(&line) {
                Some(reply) => reply,
                None => crate::handle(&line),
            };
            wire::write(&reply);
            continue;
        }
        if let Value::Object(map) = &line {
            if let Some(answer) = map.get("answer") {
                return Ok(answer.clone());
            }
            if let Some(class) = map.get("raise") {
                return Err(Raised {
                    class: word(class).unwrap_or("Exception").to_owned(),
                    cause: word(field(&line, "cause")).map(str::to_owned),
                    at: word(field(&line, "at")).map(str::to_owned),
                });
            }
        }
    }
}

/// The reply line advserve writes for request `line`: its value, or the class it raised.
fn reply_of(line: &Value, outcome: Result<Value, AuthFault>) -> Value {
    let reply = match outcome {
        Ok(value) => object([("ok", value)]),
        Err(fault) => object([
            ("raised", text(&fault.class)),
            ("message", text(&fault.message)),
            ("word", Value::Null),
        ]),
    };
    object([("id", field(line, "id").clone()), ("reply", reply)])
}

fn auth(raised: Raised) -> AuthFault {
    AuthFault::new(&raised.class, "")
}

fn fault(fault: AuthFault) -> Fault {
    Fault::new(&fault.class, &fault.message)
}

fn profile_fault(error: profiles::ProfileError) -> Fault {
    Fault::new(error.class, &error.message)
}

fn path_of(value: &Value) -> Option<PathBuf> {
    word(value).map(PathBuf::from)
}

fn path_text(path: &Path) -> Value {
    text(&path.to_string_lossy())
}

fn truthy(value: &Value) -> bool {
    car_machine::pyval::truthy(value)
}

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

/// The bytes a test handed (a list of numbers), or the AuthFileError the reference's `check` raises for anything else.
fn data_of(value: &Value) -> Result<Vec<u8>, AuthFault> {
    value_bytes(value).ok_or_else(|| AuthFault::auth("not a sign-in file's size"))
}

fn bytes_or_none(value: Option<Vec<u8>>) -> Value {
    value.map_or(Value::Null, |data| bytes_value(&data))
}

// ------------------------------------------------------------------ the saved accounts' host, asked

/// The saved accounts' hands of one `Profiles` the test made (its session `session`).
struct AskHost {
    session: i64,
}

/// A lock the test's `lock` handed out (its number on the test's side): let go as this drops.
struct AskHeld {
    session: i64,
    number: Value,
}

impl Drop for AskHeld {
    fn drop(&mut self) {
        let _ = ask(self.session, "unlock", vec![("held", self.number.clone())]);
    }
}

/// Whether the folder is the run's own: the test answers `own` only for a folder under its temp tree.
fn own_private(answer: &Value, directory: &Path) -> bool {
    if truthy(field(answer, "own")) {
        return authfile::private_dacl(directory);
    }
    truthy(field(answer, "value"))
}

impl Host for AskHost {
    fn seal(&self, data: &[u8]) -> Result<Vec<u8>, Failure> {
        let found = ask(self.session, "seal", vec![("data", bytes_value(data))])
            .map_err(|raised| Failure(raised.class))?;
        value_bytes(&found).ok_or_else(|| Failure("TypeError".into()))
    }
    fn open(&self, blob: &[u8]) -> Result<Vec<u8>, Failure> {
        let found = ask(self.session, "open", vec![("data", bytes_value(blob))])
            .map_err(|raised| Failure(raised.class))?;
        value_bytes(&found).ok_or_else(|| Failure("TypeError".into()))
    }
    fn lock(&self, directory: &Path, seconds: f64) -> Result<Box<dyn std::any::Any>, Failure> {
        let number = ask(
            self.session,
            "lock",
            vec![
                ("directory", path_text(directory)),
                ("seconds", Value::Float(seconds)),
            ],
        )
        .map_err(|raised| Failure(raised.class))?;
        Ok(Box::new(AskHeld {
            session: self.session,
            number,
        }))
    }
    fn private(&self, directory: &Path) {
        if let Ok(answer) = ask(
            self.session,
            "private",
            vec![("directory", path_text(directory))],
        ) {
            own_private(&answer, directory);
        }
    }
    fn sweep(&self, directory: &Path, codex_home: Option<&Path>) {
        let answer = ask(
            self.session,
            "sweep",
            vec![
                ("directory", path_text(directory)),
                ("codex_home", codex_home.map_or(Value::Null, path_text)),
            ],
        );
        if answer.is_ok_and(|answer| truthy(field(&answer, "own"))) {
            authfile::sweep(
                directory,
                codex_home,
                car_adv_store::state::session::wall_clock(),
                0.0,
            );
        }
    }
    fn unwind(&self, _intent: &Value, codex_home: Option<&Path>) -> bool {
        ask(
            self.session,
            "unwind",
            vec![("codex_home", codex_home.map_or(Value::Null, path_text))],
        )
        .is_ok_and(|answer| truthy(&answer))
    }
    fn token(&self, count: usize) -> String {
        car_adv_platform::credentials::SystemTokens.hex(count)
    }
}

/// One `Profiles` the test made: its folder and its asked host.
struct Kept {
    directory: PathBuf,
    host: Arc<AskHost>,
}

thread_local! {
    static STORES: RefCell<HashMap<i64, Kept>> = RefCell::new(HashMap::new());
    static SCRATCHES: RefCell<HashMap<i64, Scratch>> = RefCell::new(HashMap::new());
    static HELD: RefCell<HashMap<i64, Box<dyn std::any::Any>>> = RefCell::new(HashMap::new());
    static NEXT: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

/// The forwarder of `session` is gone (the pipe's `close`).
pub fn forget(session: i64) {
    let gone = STORES.with(|stores| stores.borrow_mut().remove(&session));
    drop(gone);
    let gone = SCRATCHES.with(|scratches| scratches.borrow_mut().remove(&session));
    drop(gone);
    let gone = SWITCHES.with(|switches| switches.borrow_mut().remove(&session));
    drop(gone);
}

/// car-adv's `Profiles` over the test's object numbered `session`: its folder, its asked host, its clock asked.
pub(crate) fn store_of(session: i64) -> Result<Profiles, Fault> {
    STORES
        .with(|stores| {
            stores.borrow().get(&session).map(|kept| Profiles {
                directory: kept.directory.clone(),
                host: kept.host.clone(),
                clock: Box::new(move || {
                    ask(session, "clock", vec![])
                        .map(|found| float(&found))
                        .unwrap_or(0.0)
                }),
            })
        })
        .ok_or_else(|| Fault::new("TypeError", "advproxy: not a forwarded Profiles"))
}

fn store(line: &Value) -> Result<Profiles, Fault> {
    store_of(integer(field(line, "store")))
}

fn map_value(map: car_machine::json::Map) -> Value {
    Value::Object(map)
}

fn fields_of(value: &Value) -> Vec<(String, Value)> {
    match value {
        Value::Object(map) => map
            .iter()
            .map(|(key, item)| (key.as_str().unwrap_or_default().to_owned(), item.clone()))
            .collect(),
        _ => Vec::new(),
    }
}

fn profiles_call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    if method == "new" {
        let session = integer(field(line, "store"));
        let home = path_of(&arg(args, 0)).unwrap_or_default();
        STORES.with(|stores| {
            stores.borrow_mut().insert(
                session,
                Kept {
                    directory: home.join(profiles::FOLDER),
                    host: Arc::new(AskHost { session }),
                },
            )
        });
        return Ok(Value::Null);
    }
    let store = store(line)?;
    let failed = profile_fault;
    match method {
        "lock" => {
            let held = store
                .host
                .lock(&store.directory, float(&arg(args, 0)))
                .map_err(|_| Fault::new("Locked", "the saved accounts are held"))?;
            let number = NEXT.with(|next| {
                next.set(next.get() + 1);
                next.get()
            });
            HELD.with(|kept| kept.borrow_mut().insert(number, held));
            Ok(int(number))
        }
        "unlock" => {
            let gone = HELD.with(|kept| kept.borrow_mut().remove(&integer(&arg(args, 0))));
            drop(gone);
            Ok(Value::Null)
        }
        "ids" => Ok(Value::Array(
            store.ids().iter().map(|id| text(id)).collect(),
        )),
        "get" => store.get(&arg(args, 0)).map(map_value).map_err(failed),
        "find" => store
            .find(&arg(args, 0))
            .map(|found| found.map_or(Value::Null, |id| text(&id)))
            .map_err(failed),
        "save" => {
            let data = data_of(&arg(args, 0)).map_err(fault)?;
            store
                .save(&data, &arg(args, 1), &arg(args, 2))
                .map(|id| text(&id))
                .map_err(failed)
        }
        "update" => store
            .update(&arg(args, 0), &fields_of(&arg(args, 1)))
            .map(|()| Value::Null)
            .map_err(failed),
        "delete" => Ok(Value::Bool(store.delete(&arg(args, 0)))),
        "delete_all" => store
            .delete_all(path_of(&arg(args, 0)).as_deref())
            .map(int)
            .map_err(failed),
        "state" => {
            let Value::Object(found) = &arg(args, 0) else {
                return Err(Fault::new("AttributeError", "get"));
            };
            let now = match arg(args, 1) {
                Value::Null => None,
                other => Some(float(&other)),
            };
            Ok(text(store.state(found, now)))
        }
        "view" => store
            .view()
            .map(|rows| Value::Array(rows.into_iter().map(Value::Object).collect()))
            .map_err(failed),
        "read_now_at" => store.read_now_at().map_err(failed),
        "note_read_now" => store
            .note_read_now(float(&arg(args, 0)))
            .map(|()| Value::Null)
            .map_err(failed),
        "intent" => store.intent().map_err(failed),
        "begin" => store
            .begin(
                &arg(args, 0),
                &arg(args, 1),
                &arg(args, 2),
                &arg(args, 3),
                &arg(args, 4),
                &arg(args, 5),
                &arg(args, 6),
            )
            .map(|()| Value::Null)
            .map_err(failed),
        "end" => {
            store.end();
            Ok(Value::Null)
        }
        "last_switch_at" => store.last_switch_at().map_err(failed),
        "attempts" => store.attempts().map_err(failed),
        "note_attempts" => {
            let times: Vec<i64> = list(&arg(args, 0)).iter().map(integer).collect();
            store
                .note_attempts(&times)
                .map(|()| Value::Null)
                .map_err(failed)
        }
        "mark_switched" => {
            let email = word(&arg(args, 0)).unwrap_or_default().to_owned();
            store
                .mark_switched(&email)
                .map(|()| Value::Null)
                .map_err(failed)
        }
        "switched_to" => store
            .switched_to(&arg(args, 0), &arg(args, 1))
            .map(Value::Bool)
            .map_err(failed),
        other => Err(Fault::new("AttributeError", other)),
    }
}

// ------------------------------------------------------------------ the call's own world, asked

/// A machine that answers nothing of this PC: core's pairing rules read the run's own environment only.
#[derive(Debug)]
struct Quiet;

impl car_codex::system::System for Quiet {
    fn env(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }
    fn processes_named(
        &self,
        _names: &[&str],
        _families: &[&str],
    ) -> car_codex::errors::Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn resource_users(&self, _paths: &[String]) -> car_codex::errors::Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn process_identity(&self, _pid: &Value) -> car_codex::errors::Result<Value> {
        Ok(Value::Null)
    }
    fn signer(&self, _path: &str) -> Result<String, Option<&'static str>> {
        Err(None)
    }
    fn own_pid(&self) -> i64 {
        i64::from(std::process::id())
    }
    fn monotonic(&self) -> f64 {
        0.0
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _family: &str) -> car_codex::errors::Result<Vec<String>> {
        Ok(Vec::new())
    }
}

/// The seams of one call, asked of its asker `session`.
struct Asked {
    session: i64,
}

impl Asked {
    fn private(&self, directory: &Path) -> bool {
        ask(
            self.session,
            "private",
            vec![("directory", path_text(directory))],
        )
        .is_ok_and(|answer| own_private(&answer, directory))
    }
    fn inventory(&self) -> Option<Vec<Value>> {
        ask(self.session, "inventory", vec![])
            .ok()
            .and_then(|v| v.into_array().ok())
    }
    fn own(&self) -> Vec<Value> {
        ask(self.session, "own", vec![])
            .map(|found| list(&found))
            .unwrap_or_default()
    }
    fn app_running(&self) -> Option<bool> {
        match ask(self.session, "app_running", vec![]) {
            Ok(Value::Bool(running)) => Some(running),
            _ => None,
        }
    }
    fn clock(&self) -> f64 {
        ask(self.session, "monotonic", vec![])
            .map(|found| float(&found))
            .unwrap_or(0.0)
    }
    fn sleep(&self, seconds: f64) {
        let _ = ask(
            self.session,
            "sleep",
            vec![("seconds", Value::Float(seconds))],
        );
    }
}

fn pause(seconds: f64) {
    std::thread::sleep(std::time::Duration::from_secs_f64(seconds.max(0.0)));
}

/// The world of `asked`: random names of the system's, the rest asked.
macro_rules! world_of {
    ($asked:expr, $world:ident) => {
        let private = |directory: &Path| $asked.private(directory);
        let inventory = || $asked.inventory();
        let own = || $asked.own();
        let app_running = || $asked.app_running();
        let clock = || $asked.clock();
        let sleep = |seconds: f64| $asked.sleep(seconds);
        let $world = swap::World {
            tokens: &car_adv_platform::credentials::SystemTokens,
            private: &private,
            pause: &pause,
            inventory: &inventory,
            own: &own,
            system: &Quiet,
            app_running: &app_running,
            clock: &clock,
            sleep: &sleep,
        };
    };
}

/// `session_for(home)` asked of the test: a session it opened, called and closed on its side; none handed refuses
/// (no Codex is started here).
struct AskOpener {
    session: i64,
    handed: bool,
}

struct AskSession {
    session: i64,
    number: Value,
}

impl CodexSession for AskSession {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, AuthFault> {
        ask(
            self.session,
            "session_call",
            vec![
                ("number", self.number.clone()),
                ("method", text(method)),
                ("params", params),
            ],
        )
        .map_err(auth)
    }
}

impl Drop for AskSession {
    fn drop(&mut self) {
        let _ = ask(
            self.session,
            "session_exit",
            vec![("number", self.number.clone())],
        );
    }
}

impl Opener for AskOpener {
    fn open(&self, home: Option<&Path>) -> Result<Box<dyn CodexSession + '_>, AuthFault> {
        if !self.handed {
            return Err(AuthFault::new("OSError", "advproxy starts no Codex"));
        }
        let number = ask(
            self.session,
            "session_open",
            vec![("home", home.map_or(Value::Null, path_text))],
        )
        .map_err(auth)?;
        Ok(Box::new(AskSession {
            session: self.session,
            number,
        }))
    }
}

/// `read_real()` asked of the test; none handed reads nothing (`account.parse(None)`: no answer).
fn read_real_of(session: i64, handed: bool) -> impl Fn() -> Value {
    move || {
        if !handed {
            return account::parse(&Value::Null);
        }
        ask(session, "read_real", vec![]).unwrap_or_else(|_| account::parse(&Value::Null))
    }
}

/// A restart a test handed, as car-adv's switch calls it.
type AskRestart = Box<
    dyn FnMut(
            &mut dyn FnMut() -> Result<(), AuthFault>,
        ) -> Result<Option<(Value, Value)>, AuthFault>
        + Send,
>;

/// The test's `restart(between)`, asked: `between` crosses back here as the nested call `p5c` `between` with this
/// ask's token. None handed is HELD (Ok(None)): nothing is closed.
fn restart_of(session: i64, handed: bool) -> AskRestart {
    Box::new(move |between| {
        if !handed {
            return Ok(None);
        }
        let token = NEXT.with(|next| {
            next.set(next.get() + 1);
            next.get()
        });
        let mut serve = |line: &Value| -> Option<Value> {
            let ours = word(field(line, "call")) == Some("p5c")
                && word(field(line, "method")) == Some("between")
                && integer(field(line, "token")) == token;
            ours.then(|| {
                let _faulted = Faulted::enter(line);
                reply_of(line, between().map(|()| Value::Null))
            })
        };
        let found = ask_serving(session, "restart", vec![("token", int(token))], &mut serve)
            .map_err(auth)?;
        match &found {
            Value::Array(pair) if pair.len() == 2 => Ok(Some((pair[0].clone(), pair[1].clone()))),
            Value::Null => Ok(None),
            _ => Err(AuthFault::new("TypeError", "cannot unpack")),
        }
    })
}

fn handed(line: &Value, name: &str) -> bool {
    truthy(field(field(line, "handed"), name))
}

fn now_of(value: &Value) -> Option<f64> {
    match value {
        Value::Null => None,
        other => Some(float(other)),
    }
}

fn swap_call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    let session = integer(field(line, "asker"));
    let asked = Asked { session };
    world_of!(asked, world);
    match method {
        "read_profile" => {
            let store = store(line)?;
            let opener = AskOpener {
                session,
                handed: handed(line, "session_for"),
            };
            swap::read_profile(
                &world,
                &store,
                &arg(args, 0),
                &opener,
                now_of(&arg(args, 1)),
            )
            .map(map_value)
            .map_err(fault)
        }
        "switch" => {
            let store = store(line)?;
            let home = path_of(&arg(args, 0)).unwrap_or_default();
            let mut restart = restart_of(session, handed(line, "restart"));
            let read_real = read_real_of(session, handed(line, "read_real"));
            swap::switch(
                &world,
                &store,
                &home,
                &arg(args, 1),
                &mut restart,
                &read_real,
                now_of(&arg(args, 2)),
            )
            .map(text)
            .map_err(fault)
        }
        "recover" => {
            let store = store(line)?;
            let home = path_of(&arg(args, 0)).unwrap_or_default();
            let mut restart = restart_of(session, true);
            let read_real = read_real_of(session, handed(line, "read_real"));
            let hand: Option<&mut swap::Restart> = if handed(line, "restart") {
                Some(&mut restart)
            } else {
                None
            };
            swap::recover(&world, &store, &home, &read_real, hand)
                .map(|found| found.map_or(Value::Null, text))
                .map_err(fault)
        }
        "unwind" => {
            let store = store(line)?;
            let home = path_of(&arg(args, 0));
            swap::unwind(&world, &store, home.as_deref())
                .map(Value::Bool)
                .map_err(fault)
        }
        "save_current" => {
            let store = store(line)?;
            let home = path_of(&arg(args, 0)).unwrap_or_default();
            let read_real = read_real_of(session, handed(line, "read_real"));
            swap::save_current(&store, &home, &read_real)
                .map(|found| found.map_or(Value::Null, |id| text(&id)))
                .map_err(fault)
        }
        "has_room" => Ok(Value::Bool(swap::has_room(&arg(args, 0)))),
        "engines_gone" => swap::engines_gone(&world, float(&arg(args, 0)))
            .map(Value::Bool)
            .map_err(fault),
        "read_answer" => {
            let read_real = read_real_of(session, true);
            swap::read_answer(
                &world,
                &read_real,
                usize::try_from(integer(&arg(args, 0))).unwrap_or(0),
            )
            .map_err(fault)
        }
        "known" => swap::known(&arg(args, 0)).map(Value::Bool).map_err(fault),
        other => Err(Fault::new("AttributeError", other)),
    }
}

// ------------------------------------------------------------------ codex/authfile.py

fn authfile_call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    let session = integer(field(line, "asker"));
    let asked = Asked { session };
    let path = |at: usize| path_of(&arg(args, at)).unwrap_or_default();
    match method {
        "store_mode" => authfile::store_mode(&path(0))
            .map(|found| found.map_or(Value::Null, text))
            .map_err(fault),
        "usable" => authfile::usable(&path(0)).map(text).map_err(fault),
        "check" => data_of(&arg(args, 0))
            .and_then(|data| authfile::check(&data))
            .map(|data| bytes_value(&data))
            .map_err(fault),
        "read" => authfile::read(&path(0))
            .map(|data| bytes_value(&data))
            .map_err(fault),
        "write_atomic" => {
            let data = value_bytes(&arg(args, 1))
                .ok_or_else(|| Fault::new("TypeError", "a bytes-like object is required"))?;
            authfile::write_atomic(
                &path(0),
                &data,
                &car_adv_platform::credentials::SystemTokens,
            )
            .map(|()| Value::Null)
            .map_err(fault)
        }
        "replace" => {
            let data = data_of(&arg(args, 1)).map_err(fault)?;
            authfile::replace(
                &path(0),
                &data,
                &car_adv_platform::credentials::SystemTokens,
            )
            .map(|()| Value::Null)
            .map_err(fault)
        }
        "own_folder" => authfile::own_folder(&path(0), &|directory| asked.private(directory))
            .map(|()| Value::Null)
            .map_err(fault),
        "confined" => Ok(Value::Bool(authfile::confined(&path(0)))),
        "remove_tree" => Ok(Value::Bool(authfile::remove_tree(&path(0)))),
        "sweep" => {
            let codex_home = path_of(&arg(args, 1));
            let now = match arg(args, 2) {
                Value::Null => car_adv_store::state::session::wall_clock(),
                other => float(&other),
            };
            let (removed, failed) =
                authfile::sweep(&path(0), codex_home.as_deref(), now, float(&arg(args, 3)));
            Ok(Value::Array(vec![int(removed), int(failed)]))
        }
        "scratch.enter" => {
            let number = integer(field(line, "scratch"));
            let data = match arg(args, 1) {
                Value::Null => None,
                other => Some(data_of(&other).map_err(fault)?),
            };
            let mut scratch = Scratch::new(&path(0), data);
            let entered = scratch
                .enter(&car_adv_platform::credentials::SystemTokens, &|directory| {
                    asked.private(directory)
                });
            let at = scratch.path.clone();
            SCRATCHES.with(|scratches| scratches.borrow_mut().insert(number, scratch));
            entered.map_err(fault)?;
            Ok(at.as_deref().map_or(Value::Null, path_text))
        }
        "scratch.exit" => {
            let number = integer(field(line, "scratch"));
            let Some(mut scratch) =
                SCRATCHES.with(|scratches| scratches.borrow_mut().remove(&number))
            else {
                return Err(Fault::new("AttributeError", "__exit__"));
            };
            let outcome = scratch.exit(&pause);
            let after = bytes_or_none(scratch.after.clone());
            let removed = scratch.removed.map_or(Value::Null, Value::Bool);
            outcome.map_err(fault)?;
            Ok(object([("after", after), ("removed", removed)]))
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

// ------------------------------------------------------------------ codex/account.py (its pure readings)

fn account_call(method: &str, args: &[Value]) -> Result<Value, Fault> {
    match method {
        "parse" => Ok(account::parse(&arg(args, 0))),
        "identity" => account::identity(&arg(args, 0))
            .map(|found| found.unwrap_or(Value::Null))
            .map_err(fault),
        "digest" => account::digest(&arg(args, 0), &arg(args, 1))
            .map(|found| text(&found))
            .map_err(fault),
        "mask" => Ok(account::mask(&arg(args, 0))),
        "plan_word" => Ok(account::plan_word(&arg(args, 0))),
        other => Err(Fault::new("AttributeError", other)),
    }
}

// ------------------------------------------------------------------ win/dpapi.py: the harness's stand-in

/// The stand-in's mark: what it seals starts with this, then the label's tag.
const SEALED: &[u8] = b"advproxy-standin-seal:";

fn keystream(entropy: &[u8], length: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(length + 32);
    let mut counter: u64 = 0;
    while out.len() < length {
        let mut block = entropy.to_vec();
        block.extend_from_slice(&counter.to_le_bytes());
        out.extend_from_slice(&car_machine::hash::sha256(&block));
        counter += 1;
    }
    out.truncate(length);
    out
}

fn tag(entropy: &[u8]) -> Vec<u8> {
    car_machine::hash::hex(&car_machine::hash::sha256(entropy)).as_bytes()[..16].to_vec()
}

/// `protect(data)` / `unprotect(blob)` as the harness's stand-in, with the label the test's `dpapi.ENTROPY` is: never
/// DPAPI. A blob opens only for the label it was made with; anything else is DpapiError, as Windows refuses it.
fn dpapi_call(method: &str, args: &[Value]) -> Result<Value, Fault> {
    let data = value_bytes(&arg(args, 0)).ok_or_else(|| Fault::new("TypeError", "bytes"))?;
    let entropy = value_bytes(&arg(args, 1)).unwrap_or_default();
    let mark = tag(&entropy);
    match method {
        "protect" => {
            let mut blob = SEALED.to_vec();
            blob.extend_from_slice(&mark);
            let stream = keystream(&entropy, data.len());
            blob.extend(data.iter().zip(stream).map(|(byte, key)| byte ^ key));
            Ok(bytes_value(&blob))
        }
        "unprotect" => {
            let head = SEALED.len() + mark.len();
            if data.len() < head
                || &data[..SEALED.len()] != SEALED
                || data[SEALED.len()..head] != mark
            {
                return Err(Fault::new("DpapiError", "CryptUnprotectData refused"));
            }
            let body = &data[head..];
            let stream = keystream(&entropy, body.len());
            Ok(bytes_value(
                &body
                    .iter()
                    .zip(stream)
                    .map(|(byte, key)| byte ^ key)
                    .collect::<Vec<u8>>(),
            ))
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

// ------------------------------------------------------------------ engine/autoswitch.py: AutoSwitch

/// The world of one `AutoSwitch` the test made, asked of it (its session) at each use.
struct AskWorldly {
    private: Box<dyn Fn(&Path) -> bool + Send + Sync>,
    inventory: Box<dyn Fn() -> Option<Vec<Value>> + Send + Sync>,
    own: Box<dyn Fn() -> Vec<Value> + Send + Sync>,
    app_running: Box<dyn Fn() -> Option<bool> + Send + Sync>,
    clock: Box<dyn Fn() -> f64 + Send + Sync>,
    sleep: Box<dyn Fn(f64) + Send + Sync>,
}

impl AskWorldly {
    fn new(session: i64) -> AskWorldly {
        AskWorldly {
            private: Box::new(move |directory| Asked { session }.private(directory)),
            inventory: Box::new(move || Asked { session }.inventory()),
            own: Box::new(move || Asked { session }.own()),
            app_running: Box::new(move || Asked { session }.app_running()),
            clock: Box::new(move || Asked { session }.clock()),
            sleep: Box::new(move |seconds| Asked { session }.sleep(seconds)),
        }
    }
}

impl car_adv::engine::autoswitch::Worldly for AskWorldly {
    fn world(&self) -> swap::World<'_> {
        swap::World {
            tokens: &car_adv_platform::credentials::SystemTokens,
            private: self.private.as_ref(),
            pause: &pause,
            inventory: self.inventory.as_ref(),
            own: self.own.as_ref(),
            system: &Quiet,
            app_running: self.app_running.as_ref(),
            clock: self.clock.as_ref(),
            sleep: self.sleep.as_ref(),
        }
    }
}

/// The test's own `Scoped` (`code.bind(scoped)`, or `code._scoped = ...`), asked by method name at each read.
struct AskStandIn {
    session: i64,
}

impl car_adv_store::state::standin::StandIn for AskStandIn {
    fn call(&self, method: &str, args: Vec<Value>) -> car_adv_store::state::Result<Value> {
        wire::ask(
            "standin",
            vec![
                ("session", int(self.session)),
                ("method", text(method)),
                ("args", Value::Array(args)),
            ],
        )
        .map_err(|raised| car_adv_store::state::standin::raised(&raised.class))
    }
}

/// A home no state can ever be made in: a folder under this program's own file, which cannot be created.
fn nowhere() -> String {
    std::env::current_exe()
        .unwrap_or_else(|_| PathBuf::from("advserve.exe"))
        .join("standin")
        .to_string_lossy()
        .into_owned()
}

fn nowhere_paths() -> Result<car_config::Paths, Fault> {
    let home = nowhere();
    car_config::Paths::new(
        Some(&home),
        &home,
        &|_| None,
        car_config::Os::here(false, Arc::new(crate::Links)),
    )
    .map_err(Fault::class)
}

/// The private state folder of one test's AutoSwitch, gone with it. v0.6.29's look keeps there which sets of waits it
/// tried (engine/autoswitch/times.rs, state/marks.rs), which the reference keeps in the object and no `Scoped` of a test
/// answers.
struct Marks(PathBuf);

impl Marks {
    fn new(session: i64) -> Result<Marks, Fault> {
        let folder =
            std::env::temp_dir().join(format!("advserve-switch-{}-{session}", std::process::id()));
        std::fs::create_dir_all(&folder).map_err(|_| Fault::class("OSError"))?;
        Ok(Marks(folder))
    }
    fn paths(&self) -> Result<car_config::Paths, Fault> {
        let home = self.0.to_string_lossy().into_owned();
        let os = car_config::Os::here(false, Arc::new(crate::Links));
        car_config::Paths::new(Some(&home), &home, &|_| None, os).map_err(Fault::class)
    }
}

impl Drop for Marks {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The binding of the code `session`: a `Scoped` that is on, every read the test's object has asked of it, the rest a
/// state in `marks`.
fn standin_binding(session: i64, marks: &Marks) -> Result<car_adv::capabilities::Binding, Fault> {
    use car_adv_store::state::scoped::Scoped;
    use car_adv_store::state::standin::StandIn;
    let asker = Arc::new(AskStandIn { session });
    let clock = asker.clone();
    let registry = Arc::new(
        car_adv_policy::registry::Registry::new(Vec::new())
            .map_err(|_| Fault::class("RegistryError"))?,
    );
    let mut state = car_adv_store::state::AdvancedState::new(
        marks.paths()?,
        registry,
        Box::new(move || match &clock.call("now", Vec::new()) {
            Ok(Value::Int(whole)) => whole.as_i64().map_or(f64::NAN, |each| each as f64),
            Ok(Value::Float(each)) => *each,
            _ => f64::NAN,
        }),
        Arc::new(car_adv_platform::credentials::SystemTokens),
    );
    state.standin = Some(asker);
    let state = Arc::new(state);
    let capability = text(swap::CAPABILITY);
    Ok(car_adv::capabilities::Binding::scope(
        swap::CAPABILITY,
        Arc::new(move |act: &mut dyn FnMut(&Scoped<'_>)| {
            let on = || true;
            act(&Scoped {
                state: &state,
                capability: capability.clone(),
                on: Some(&on),
                verdict: None,
                armed: None,
            });
            true
        }),
    ))
}

struct Switch {
    code: RefCell<car_adv::engine::autoswitch::AutoSwitch>,
    binding: car_adv::capabilities::Binding,
    _marks: Marks,
}

thread_local! {
    static SWITCHES: RefCell<HashMap<i64, std::rc::Rc<Switch>>> = RefCell::new(HashMap::new());
}

fn switch_of(session: i64) -> Result<std::rc::Rc<Switch>, Fault> {
    SWITCHES
        .with(|switches| switches.borrow().get(&session).cloned())
        .ok_or_else(|| Fault::new("RuntimeError", "no such code"))
}

fn spoke(found: car_adv::capabilities::Spoke) -> Result<Value, Fault> {
    use car_adv::capabilities::Said;
    match found {
        Ok(Said::Defer) => Ok(object([("defer", Value::Bool(true))])),
        Ok(Said::Word(word)) => Ok(object([("word", text(word.as_str()))])),
        Ok(Said::Value(value)) => Ok(object([("value", value)])),
        Ok(Said::Errand(_)) => Ok(object([("errand", Value::Bool(true))])),
        Ok(_) => Ok(object([("value", Value::Null)])),
        Err(raised) => Err(Fault::class(&raised.class)),
    }
}

fn scoped_or(found: Option<Result<Value, AuthFault>>) -> Result<Value, Fault> {
    found.unwrap_or(Ok(Value::Null)).map_err(fault)
}

fn autoswitch_new(session: i64, line: &Value) -> Result<Value, Fault> {
    use car_adv::capabilities::Code;
    use car_adv::engine::autoswitch::{AutoSwitch, Hands, Seams};
    let directory = path_of(field(line, "directory")).unwrap_or_default();
    let host = Arc::new(AskHost { session });
    let seams = Seams {
        store: Profiles {
            directory,
            host,
            clock: Box::new(move || {
                ask(session, "clock", vec![])
                    .map(|found| float(&found))
                    .unwrap_or(0.0)
            }),
        },
        home: Box::new(move || {
            let found = ask(session, "home", vec![]).map_err(auth)?;
            path_of(&found).ok_or_else(|| AuthFault::new("TypeError", "a Codex home"))
        }),
        session_for: Box::new(AskOpener {
            session,
            handed: true,
        }),
        read_real: Box::new(read_real_of(session, true)),
        world: Box::new(AskWorldly::new(session)),
        hands: Hands {
            restart: Some(restart_of(session, true)),
            idle: Box::new(move || ask(session, "idle", vec![]).unwrap_or(Value::Null)),
            busy: Box::new(move || {
                ask(session, "busy", vec![])
                    .map(|found| truthy(&found))
                    .map_err(auth)
            }),
            paths: nowhere_paths()?,
        },
    };
    let mut code = AutoSwitch::new(seams);
    let marks = Marks::new(session)?;
    let binding = standin_binding(session, &marks)?;
    let _ = code.bind(binding.again());
    SWITCHES.with(|switches| {
        switches.borrow_mut().insert(
            session,
            std::rc::Rc::new(Switch {
                code: RefCell::new(code),
                binding,
                _marks: marks,
            }),
        )
    });
    Ok(Value::Null)
}

thread_local! {
    /// The calls of a test's AutoSwitch standing, innermost last: its session and the methods and swap functions the
    /// test replaced (advproxy `AutoSwitch._replaced`).
    static REPLACING: RefCell<Vec<(i64, Vec<String>)>> = const { RefCell::new(Vec::new()) };
}

/// What a test replaced on its AutoSwitch's class or in swap, while one of its calls stands.
struct Replacing;

impl Replacing {
    fn enter(session: i64, line: &Value) -> Replacing {
        let names = list(field(line, "replaced"))
            .iter()
            .filter_map(|name| word(name).map(str::to_owned))
            .collect();
        REPLACING.with(|stack| stack.borrow_mut().push((session, names)));
        Replacing
    }
}

impl Drop for Replacing {
    fn drop(&mut self) {
        REPLACING.with(|stack| stack.borrow_mut().pop());
    }
}

/// car-adv's test seam `autoswitch::install_replaced`: a name the standing call's test replaced is asked of its
/// AutoSwitch (`replaced`, with the look's arguments); any other is car-adv's own.
fn replaced(name: &str, args: &[Value]) -> Option<Result<Value, AuthFault>> {
    let session = REPLACING.with(|stack| {
        stack
            .borrow()
            .last()
            .filter(|(_, names)| names.iter().any(|each| each == name))
            .map(|(session, _)| *session)
    })?;
    Some(
        ask(
            session,
            "replaced",
            vec![
                ("method", text(name)),
                ("args", Value::Array(args.to_vec())),
            ],
        )
        .map_err(auth),
    )
}

fn autoswitch_call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    use car_adv::capabilities::Code;
    let session = integer(field(line, "code"));
    if method == "new" {
        return autoswitch_new(session, line);
    }
    if method == "best" {
        let candidates: Vec<(Value, Value, Value)> = list(&arg(args, 0))
            .iter()
            .map(|each| {
                let parts = list(each);
                (arg(&parts, 0), arg(&parts, 1), arg(&parts, 2))
            })
            .collect();
        return car_adv_control::control::autoswitch::choice::best(&candidates)
            .map(|found| found.unwrap_or(Value::Null))
            .map_err(fault);
    }
    let switch = switch_of(session)?;
    let view = crate::proxied::ProxyView {
        session,
        id: field(line, "view").clone(),
    };
    let _replaced = Replacing::enter(session, line);
    match method {
        "look" => {
            let now = float(&arg(args, 0));
            let code = switch.code.borrow();
            scoped_or(
                switch
                    .binding
                    .with(|scoped| code.look(scoped, &view, now).map(|()| Value::Null)),
            )
        }
        "settle" => {
            let code = switch.code.borrow();
            scoped_or(
                switch
                    .binding
                    .with(|scoped| code.settle(scoped).map(|()| Value::Null)),
            )
        }
        "schedule" => {
            let code = switch.code.borrow();
            match switch
                .binding
                .with(|scoped| code.schedule_in(scoped, &arg(args, 0), &arg(args, 1)))
            {
                Some(found) => spoke(found),
                None => Ok(object([("defer", Value::Bool(true))])),
            }
        }
        "tend" => {
            let found = switch.code.borrow_mut().tend(&view);
            spoke(found.unwrap_or(Ok(car_adv::capabilities::Said::Defer)))
        }
        "notice" => Ok(switch.code.borrow().notice_view()),
        "put_in" => {
            let code = switch.code.borrow();
            code.put_in(&arg(args, 0), float(&arg(args, 1)), truthy(&arg(args, 2)))
                .map(|(outcome, closed)| Value::Array(vec![text(outcome), Value::Array(closed)]))
                .map_err(fault)
        }
        "choose" => {
            let code = switch.code.borrow();
            code.choose_now(float(&arg(args, 0)))
                .map(|found| found.unwrap_or(Value::Null))
                .map_err(fault)
        }
        // seat proxy5c2: the reference's methods a test calls or patches by name
        "not_finished" => {
            switch.code.borrow().not_finished_now(&arg(args, 0));
            Ok(Value::Null)
        }
        "waiting" => car_adv::engine::autoswitch::waiting(&view, float(&arg(args, 0)))
            .map(Value::Array)
            .map_err(fault),
        "why_not" => switch
            .code
            .borrow()
            .why_not_now(&view, &list(&arg(args, 0)))
            .map(|found| found.map_or(Value::Null, text))
            .map_err(fault),
        other => Err(Fault::new("AttributeError", other)),
    }
}

// ------------------------------------------------------------------ codex/restart.py: restart and busy, asked

/// A `Hands` the test handed `restart(paths, hands=...)`, asked of the call's asker by its method's name.
struct AskHands {
    session: i64,
}

impl AskHands {
    fn ask(&self, name: &str, fields: Vec<(&str, Value)>) -> Result<Value, AuthFault> {
        ask(self.session, name, fields).map_err(auth)
    }
}

impl car_adv_codex::codex::restart::Hands for AskHands {
    fn system(&self) -> &dyn car_codex::system::System {
        &Quiet
    }
    fn inventory(&self) -> Result<Vec<Value>, AuthFault> {
        self.ask("hands_inventory", vec![])
            .map(|found| list(&found))
    }
    fn created(&self, pid: &Value) -> Result<Value, AuthFault> {
        self.ask("hands_created", vec![("pid", pid.clone())])
    }
    fn ask_close(&self, pid: &Value, created: &Value) -> Result<Value, AuthFault> {
        self.ask(
            "hands_ask_close",
            vec![("pid", pid.clone()), ("created", created.clone())],
        )
    }
    fn end_process(&self, pid: &Value, created: &Value) -> Result<Value, AuthFault> {
        self.ask(
            "hands_end_process",
            vec![("pid", pid.clone()), ("created", created.clone())],
        )
    }
    fn newest_conversation(&self) -> Result<Value, AuthFault> {
        self.ask("hands_newest_conversation", vec![])
    }
    fn open(&self, link: &str) -> Result<Value, AuthFault> {
        self.ask("hands_open", vec![("link", text(link))])
    }
    fn read(&self) -> Result<Value, AuthFault> {
        self.ask("hands_read", vec![])
    }
    fn now(&self) -> f64 {
        self.ask("hands_now", vec![])
            .map(|found| float(&found))
            .unwrap_or(0.0)
    }
    fn sleep(&self, seconds: f64) {
        let _ = self.ask("hands_sleep", vec![("seconds", Value::Float(seconds))]);
    }
}

/// Core's store and LocalSource as `busy` reads them, asked of the call's asker (the test's own, or core's opened
/// on its side over the test's paths).
struct AskBusy {
    session: i64,
}

impl car_adv_codex::codex::restart::BusyStore for AskBusy {
    fn pending(&self) -> Result<Vec<Value>, AuthFault> {
        ask(self.session, "busy_pending", vec![])
            .map(|found| list(&found))
            .map_err(auth)
    }
    fn watcher_status(&self) -> Result<Value, AuthFault> {
        ask(self.session, "busy_status", vec![]).map_err(auth)
    }
}

impl car_adv_codex::codex::restart::Activity for AskBusy {
    fn activity(&self, now: &Value, booted: &Value) -> Result<Value, AuthFault> {
        ask(
            self.session,
            "busy_activity",
            vec![("now", now.clone()), ("booted", booted.clone())],
        )
        .map_err(auth)
    }
}

fn restart_call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    let session = integer(field(line, "asker"));
    match method {
        "restart" => {
            if !handed(line, "hands") {
                return Err(Fault::new("RuntimeError", "advproxy closes no Codex app"));
            }
            let hands = AskHands { session };
            let mut between = || {
                let _ = ask(session, "between_call", vec![]);
            };
            let between: Option<&mut dyn FnMut()> = if handed(line, "between") {
                Some(&mut between)
            } else {
                None
            };
            car_adv_codex::codex::restart::restart(&hands, between)
                .map(|(outcome, how)| {
                    Value::Array(vec![text(outcome), how.map_or(Value::Null, text)])
                })
                .map_err(fault)
        }
        "busy" => {
            let asked = AskBusy { session };
            car_adv_codex::codex::restart::busy(
                Ok(&asked),
                Ok(&asked),
                &arg(args, 0),
                truthy(&arg(args, 1)),
            )
            .map(|found| Value::Array(found.into_iter().map(text).collect()))
            .map_err(fault)
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

// ------------------------------------------------------------------ control/autoswitch.py: `_in_use`

fn card_call(method: &str, args: &[Value]) -> Result<Value, Fault> {
    match method {
        "in_use" => {
            let rows = list(&arg(args, 0))
                .into_iter()
                .map(|row| {
                    row.into_object()
                        .map_err(|_| Fault::new("AttributeError", "get"))
                })
                .collect::<Result<Vec<Map>, Fault>>()?;
            Ok(car_adv_control::control::autoswitch::in_use(&rows))
        }
        // seat proxy5c2: `_READING.get(home)` / `_READING.pop(home, None)`, car-adv's memory (test seams)
        "reading" | "forget_reading" => {
            let home = PathBuf::from(word(&arg(args, 0)).unwrap_or_default());
            let found = if method == "reading" {
                car_adv_control::control::autoswitch::reading_of(&home)
            } else {
                car_adv_control::control::autoswitch::forget_reading(&home)
            };
            Ok(found.map_or(Value::Null, |reading| {
                object([
                    ("state", reading.state.as_deref().map_or(Value::Null, text)),
                    ("done", int(reading.done)),
                    ("of", reading.of.map_or(Value::Null, int)),
                    (
                        "failed",
                        Value::Array(reading.failed.iter().map(|each| text(each)).collect()),
                    ),
                ])
            }))
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

// ------------------------------------------------------------------ engine/account.py: account_switch's asked world

/// One seam of a shipped code's world, asked of the runtime `session` (advproxy worlds.py `SEAMS`, this seat's own).
fn ask_world(
    session: i64,
    capability: &str,
    seam: &str,
    args: Vec<Value>,
) -> Result<Value, Raised> {
    wire::ask(
        "world",
        vec![
            ("session", int(session)),
            ("capability", text(capability)),
            ("seam", text(seam)),
            ("args", Value::Array(args)),
        ],
    )
}

/// The salt's Credential Manager, the test's: `code._secrets` (else the runtime's `arming.secrets`) asked; none
/// handed refuses (SecretError) - no Credential Manager entry is read or written here.
struct AskSecrets {
    session: i64,
}

impl AskSecrets {
    fn ask(&self, op: &str, args: Vec<Value>) -> Result<Value, AuthFault> {
        let mut all = vec![text(op)];
        all.extend(args);
        ask_world(
            self.session,
            car_adv::engine::account::CAPABILITY,
            "p5c_account_secrets",
            all,
        )
        .map_err(auth)
    }
}

impl car_adv::engine::account::SaltStore for AskSecrets {
    fn read(&self, capability: &str, name: &str) -> Result<Option<String>, AuthFault> {
        self.ask("read", vec![text(capability), text(name)])
            .map(|found| word(&found).map(str::to_owned))
    }
    fn write(&self, capability: &str, name: &str, secret: &str) -> Result<(), AuthFault> {
        self.ask("write", vec![text(capability), text(name), text(secret)])
            .map(|_| ())
    }
    fn delete(&self, capability: &str, name: &str) -> Result<bool, AuthFault> {
        self.ask("delete", vec![text(capability), text(name)])
            .map(|found| truthy(&found))
    }
}

/// account_switch's code with its world asked of the test (`code._read`, `code._secrets`, `code._hold`, `code._ours`
/// it set): no read of its own refuses (no answer: nothing read on a real home), no secrets of its own refuse; core's
/// hold is car-adv's own over the runtime's scratch paths where the test set none.
pub fn account_world(
    paths: &car_config::Paths,
    session: i64,
) -> Option<Box<dyn car_adv::capabilities::Code>> {
    use car_adv::engine::account as watch;
    let capability = watch::CAPABILITY;
    let mut seams = watch::live_seams(paths);
    seams.read = Box::new(move || {
        ask_world(session, capability, "p5c_account_read", vec![])
            .unwrap_or_else(|_| account::parse(&Value::Null))
    });
    seams.secrets = Box::new(AskSecrets { session });
    let live_hold = std::mem::replace(&mut seams.hold, Box::new(|_keys, _now| Ok(0)));
    seams.hold = Box::new(move |keys: &[String], now: f64| {
        let keys_value = Value::Array(keys.iter().map(|key| text(key)).collect());
        let found = ask_world(
            session,
            capability,
            "p5c_account_hold",
            vec![keys_value, Value::Float(now)],
        )
        .map_err(auth)?;
        if truthy(field(&found, "patched")) {
            return Ok(integer(field(&found, "value")));
        }
        live_hold(keys, now)
    });
    // `code._ours` the test set, else the reference's own `_switched_by_us` over its saved accounts (proxy5c's
    // Profiles, sealed with the harness's stand-in): False for anything that cannot be read, as there
    seams.ours = Box::new(move |identity: &Value, after: &Value| {
        ask_world(
            session,
            capability,
            "p5c_account_ours",
            vec![identity.clone(), after.clone()],
        )
        .is_ok_and(|found| truthy(&found))
    });
    watch::make_with(seams)
}

// ------------------------------------------------------------------ control/account.py: the account card, its hands asked

thread_local! {
    /// The asker of the card call being answered (its `reader`, `run`, `start` and core's restart seams), innermost
    /// last: the surfaces' world below asks it while it stands, and is the bare world's otherwise.
    static CARDS: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
    /// The jobs a card started through the test's `start`, by number, until the test runs them.
    static JOBS: RefCell<HashMap<i64, Box<dyn FnOnce() + Send>>> = RefCell::new(HashMap::new());
}

struct Carded;

impl Carded {
    fn enter(session: i64) -> Carded {
        CARDS.with(|cards| cards.borrow_mut().push(session));
        Carded
    }
}

impl Drop for Carded {
    fn drop(&mut self) {
        CARDS.with(|cards| {
            cards.borrow_mut().pop();
        });
    }
}

fn card() -> Option<i64> {
    CARDS.with(|cards| cards.borrow().last().copied())
}

/// A word the test answered, as the `&'static str` car-adv's card keeps (one of `known`, else kept for the run).
fn static_word(found: &Value, known: &[&'static str]) -> &'static str {
    let said = word(found).unwrap_or_default();
    known
        .iter()
        .find(|each| **each == said)
        .copied()
        .unwrap_or_else(|| Box::leak(said.to_owned().into_boxed_str()))
}

/// The surfaces' world of advserve: the bare world, but for the account card's hands while a card call of the
/// test's stands (`CARDS`) - its reader, its switch run, core's busy and restart as it has them patched, its start.
fn card_world() -> car_adv_control::surfaces::World {
    use car_adv_codex::codex::restart as restarts;
    let bare = car_adv_control::surfaces::World::bare();
    let (read, switch, busy, run, spawn) = (
        bare.account_read.clone(),
        bare.account_switch.clone(),
        bare.restart_busy.clone(),
        bare.restart_run.clone(),
        bare.spawn.clone(),
    );
    car_adv_control::surfaces::World {
        account_read: Arc::new(move |paths| match card() {
            Some(session) => {
                ask(session, "card_read", vec![]).unwrap_or_else(|_| account::parse(&Value::Null))
            }
            None => read(paths),
        }),
        account_switch: Arc::new(move |paths| match card() {
            Some(session) => ask(session, "card_switch_run", vec![])
                .map(|found| static_word(&found, &account::OUTCOMES))
                .unwrap_or(account::FAILED),
            None => switch(paths),
        }),
        restart_busy: Arc::new(move |paths| match card() {
            Some(session) => match ask(session, "card_busy", vec![]) {
                Ok(found) => list(&found)
                    .iter()
                    .map(|each| {
                        static_word(
                            each,
                            &[
                                restarts::TURN_RUNNING,
                                restarts::QUEUED,
                                restarts::RECOVERY,
                                restarts::UNKNOWN,
                            ],
                        )
                    })
                    .collect(),
                Err(_) => vec![restarts::UNKNOWN],
            },
            None => busy(paths),
        }),
        restart_run: Arc::new(move |paths| match card() {
            Some(session) => match &ask(session, "card_restart_run", vec![]) {
                Ok(Value::Array(pair)) if pair.len() == 2 => (
                    static_word(&pair[0], &restarts::OUTCOMES),
                    match &pair[1] {
                        Value::Null => None,
                        how => Some(static_word(how, &[restarts::CLOSED, restarts::ENDED])),
                    },
                ),
                _ => (restarts::FAILED, None),
            },
            None => run(paths),
        }),
        spawn: Arc::new(move |job| match card() {
            Some(session) => {
                let number = NEXT.with(|next| {
                    next.set(next.get() + 1);
                    next.get()
                });
                JOBS.with(|jobs| jobs.borrow_mut().insert(number, job));
                ask(session, "card_start", vec![("job", int(number))])
                    .is_ok_and(|found| truthy(&found))
            }
            None => spawn(job),
        }),
        ..bare
    }
}

fn runtime_shared(line: &Value) -> Result<Arc<car_adv::runtime::Shared>, Fault> {
    let session = crate::session(line)?;
    match &session.kind {
        crate::Kind::Runtime(shared) => Ok(shared.clone()),
        crate::Kind::State(_) => Err(Fault::class("TypeError")),
    }
}

fn card_account_call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    use car_adv_control::control::account as card;
    let asker = integer(field(line, "asker"));
    let _carded = Carded::enter(asker);
    if method == "job" {
        // the job a card started through the test's `start`, run now on the test's thread, as its target is called
        let job = JOBS.with(|jobs| jobs.borrow_mut().remove(&integer(&arg(args, 0))));
        if let Some(job) = job {
            job();
        }
        return Ok(Value::Null);
    }
    let shared = runtime_shared(line)?;
    shared.enter(|runtime| match method {
        "view" => card::view(runtime).map_err(|error| Fault::new(error.class(), &error.message())),
        "switch" => {
            card::switch(runtime).map_err(|error| Fault::new(error.class(), &error.message()))
        }
        "restart" => {
            let argument = arg(args, 0).into_object().unwrap_or_default();
            card::restart(runtime, &argument)
                .map_err(|error| Fault::new(error.class(), &error.message()))
        }
        "offered" => Ok(Value::Bool(card::offered(runtime))),
        "failed" => Ok(Value::Bool(card::failed(runtime))),
        "switching" => Ok(card::switching(runtime).map_or(Value::Null, |found| text(&found))),
        "restarting" => Ok(card::restarting(runtime).map_or(Value::Null, |found| text(&found))),
        other => Err(Fault::new("AttributeError", other)),
    })
}

// ------------------------------------------------------------------ what the test patched to raise

thread_local! {
    /// What `os.replace` raises while the request being answered says the test patched it (`faults.replace`):
    /// innermost request last.
    static FAULTS: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

/// The request `line`'s faults stand while this lives.
struct Faulted;

impl Faulted {
    fn enter(line: &Value) -> Faulted {
        FAULTS.with(|faults| faults.borrow_mut().push(field(line, "faults").clone()));
        Faulted
    }
}

impl Drop for Faulted {
    fn drop(&mut self) {
        FAULTS.with(|faults| {
            faults.borrow_mut().pop();
        });
    }
}

/// The patched `os.replace`'s raise, as an operating system error of its errno where it has one.
fn replace_fault() -> Option<std::io::Error> {
    let found = FAULTS.with(|faults| faults.borrow().last().cloned())?;
    let replace = field(&found, "replace");
    if matches!(replace, Value::Null) {
        return None;
    }
    let message = word(field(replace, "message"))
        .unwrap_or_default()
        .to_owned();
    Some(match field(replace, "errno") {
        Value::Int(errno) => {
            let kind = match errno.as_i64() {
                Some(13) => std::io::ErrorKind::PermissionDenied,
                Some(2) => std::io::ErrorKind::NotFound,
                _ => std::io::ErrorKind::Other,
            };
            std::io::Error::new(kind, message)
        }
        _ => std::io::Error::other(message),
    })
}

/// The usage world's `switched` here (worlds::refusing): car-adv's own `_switched_at(paths)` - the saved accounts of
/// `paths.home` through the product's host, sealed with the stand-in - for a home of the run's temp tree and none of
/// this PC's real homes; None (nothing read) for any other.
pub fn switched_at(paths: &car_config::Paths) -> Option<f64> {
    crate::ops_proxy4b2::admit(
        &text(&paths.home),
        &std::env::temp_dir(),
        &crate::ops_proxy4b2::real_homes(),
    )
    .ok()?;
    car_adv::engine::usage::switched_at(paths)
}

/// Read usage's `read_all` as the test has it (seat proxy5c2, car-adv's test seam `install_read_all`): the request's
/// runtime asked (worlds seam `p5c_read_all`); unpatched, no request, or not asked: None - car-adv's own.
fn read_all_of(paths: &car_config::Paths) -> Option<Option<String>> {
    let session = crate::ops_proxy4b::current()?;
    let found = wire::ask(
        "world",
        vec![
            ("session", session),
            (
                "capability",
                text(car_adv_control::control::autoswitch::CAPABILITY),
            ),
            ("seam", text("p5c_read_all")),
            ("args", Value::Array(vec![text(&paths.home)])),
        ],
    )
    .ok()?;
    match field(&found, "patched") {
        Value::Bool(true) => Some(word(field(&found, "ended")).map(str::to_owned)),
        _ => None,
    }
}

/// What advserve installs at its start (main).
pub fn install() {
    authfile::install_replace_fault(Box::new(replace_fault));
    car_adv_control::control::autoswitch::install_read_all(Box::new(read_all_of));
    car_adv::engine::autoswitch::install_replaced(Box::new(replaced));
    // the account card's hands asked of the test while its call stands, the bare world's otherwise; the ONE surfaces
    // world advserve installs (car-adv keeps the first), with proxy5d2's bridge `measuring` (Integration 15)
    car_adv_control::surfaces::install_world(crate::ops_proxy5d2::with_measuring(card_world()));
    // car-adv's own saved accounts (the cards', the usage rules' `switch.last`) seal with the harness's stand-in under
    // the product's label - what a test's Profiles with no seal of its own seals with here - never with DPAPI
    car_adv_codex::codex::live_profiles::install_seal(Box::new(|data, sealing| {
        let entropy = bytes_value(car_adv_platform::win::dpapi::ENTROPY);
        let method = if sealing { "protect" } else { "unprotect" };
        dpapi_call(method, &[bytes_value(data), entropy])
            .ok()
            .and_then(|found| value_bytes(&found))
            .ok_or_else(|| Failure("DpapiError".into()))
    }));
}

// ------------------------------------------------------------------ the call

pub fn call(line: &Value) -> Result<Value, Fault> {
    let _faulted = Faulted::enter(line);
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    let args = list(field(line, "args"));
    let (family, name) = method.split_once('.').unwrap_or((method.as_str(), ""));
    match family {
        "profiles" => profiles_call(name, line, &args),
        "swap" => swap_call(name, line, &args),
        "authfile" => authfile_call(name, line, &args),
        "account" => account_call(name, &args),
        "dpapi" => dpapi_call(name, &args),
        "autoswitch" => autoswitch_call(name, line, &args),
        "restart" => restart_call(name, line, &args),
        "card" => card_call(name, &args),
        "card_account" => card_account_call(name, line, &args),
        other => Err(Fault::new("AttributeError", other)),
    }
}
