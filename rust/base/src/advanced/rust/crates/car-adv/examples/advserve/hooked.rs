//! A test's patch of a shipped code's hook on the reference's class (seat proxy3): `patch.object(StartWithCodex,
//! "start_route", side_effect=RuntimeError("boom"))` makes the reference's code raise at that hook, so car-adv's code
//! of that capability raises the same class there while the patch stands - what runtime.py's tripwire meets either
//! way. The test names the hooks patched with a raise on each request (`"patched": [[capability, hook, class], ...]`,
//! advproxy pipe.py), and every code advserve makes for a shipped capability is wrapped in [`Hooked`], which asks that
//! list before handing each hook to car-adv's code. Nothing is patched in the product; here a hook no request names is
//! car-adv's, unchanged.

//!
//! Seat proxy5a2: a hook patched with a FUNCTION of the test's own (named `"__function__"`; advproxy
//! proxy5a2_hooked.py) is asked of the test (`{"ask": "hooked", "session", "capability", "hook"}`), which calls its
//! function with its code; where that function calls the class's own hook it replaced, the forwarded class asks
//! car-adv's code back (`{"call": "p5a2", "method": "hooked.inner"}`), on the view this hook was handed - the inner
//! code and the view reached through `INNER` while the ask waits, as worlds.rs's gates are.

use std::cell::RefCell;
use std::collections::HashMap;

use car_adv::capabilities::{Binding, Code, Raised, Said, Spoke};
use car_machine::json::{Map, Value};
use car_policy::plug::{Point, View};

use crate::proxied::{Wants, int, said_of};
use crate::wire::{self, field, text, word};

type InnerAt = (*mut (dyn Code + 'static), *const (dyn View + 'static));

thread_local! {
    /// (capability, hook, class it raises - or `__function__`) of the request being handled.
    static PATCHED: RefCell<Vec<(String, String, String)>> = const { RefCell::new(Vec::new()) };
    /// The inner code and the view of each hook asking the test's function, innermost last (seat proxy5a2).
    static INNER: RefCell<Vec<(String, InnerAt)>> = const { RefCell::new(Vec::new()) };
    /// What car-adv's own hook answered a nested `hooked.inner`, kept by number until the test's answer names it.
    static KEPT: RefCell<HashMap<i64, Said>> = RefCell::new(HashMap::new());
    /// (capability, hook) of the request being handled that a test replaced with a function (seat proxy5f).
    static CALLED: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

/// `{"call": "p5a2", "method": "hooked.inner", "capability", "hook"}`: the class's own hook, car-adv's, of the code whose
/// patched hook is asking now - its answer as the test reads a hook's (`{"inner": n}` for what stays car-adv's).
pub fn inner_call(capability: &str, hook: &str) -> Result<Value, String> {
    let found = INNER.with(|inner| {
        inner
            .borrow()
            .iter()
            .rev()
            .find(|(id, _)| id == capability)
            .map(|(_, at)| *at)
    });
    let Some((code, view)) = found else {
        return Err("RuntimeError".to_owned());
    };
    // SAFETY: see `Hooked::asked` - both are alive and borrowed for the ask this request is made inside.
    let (code, view) = unsafe { (&mut *code, &*view) };
    let said = match hook {
        "tick" => code.tick(view),
        "records" => code.records(view),
        _ => return Err("AttributeError".to_owned()),
    }
    .map_err(|raised| raised.class)?;
    let mut map = Map::new();
    match said {
        Said::Defer => {
            map.insert("defer".into(), Value::Bool(true));
        }
        Said::Word(word) => {
            map.insert("word".into(), text(word.as_str()));
        }
        Said::Value(value) => {
            map.insert("value".into(), value);
        }
        Said::Tuple(items) => {
            map.insert("tuple".into(), Value::Array(items));
        }
        Said::Set(items) => {
            map.insert("set".into(), Value::Array(items));
        }
        other => {
            let number = KEPT.with(|kept| {
                let mut kept = kept.borrow_mut();
                let number = kept.len() as i64 + 1;
                kept.insert(number, other);
                number
            });
            map.insert("inner".into(), Value::from(number));
        }
    }
    Ok(Value::Object(map))
}

/// Seat inthost (H3a): `{"call": "p5a2", "method": "hooked.method", "capability", "name", "args"}` - a method of
/// usage_pause's code that an older version's replaced methods call on the code (`self._mark()`, `self.holding()`,
/// `self._count(code)`: the base class's, never replaced), car-adv's - on the code whose patched hook is asking now
/// (`INNER`, borrowed for that ask), or `{"not_inner": true}` where none is asking (the caller then asks the runtime's
/// code, advserve `code_call`).
pub fn method_call(capability: &str, name: &str, args: &Value) -> Result<Value, String> {
    let found = INNER.with(|inner| {
        inner
            .borrow()
            .iter()
            .rev()
            .find(|(id, _)| id == capability)
            .map(|(_, at)| *at)
    });
    let Some((code, _view)) = found else {
        let mut map = Map::new();
        map.insert("not_inner".into(), Value::Bool(true));
        return Ok(Value::Object(map));
    };
    // SAFETY: see `Hooked::asked` - the code is alive and borrowed for the ask this request is made inside.
    let code = unsafe { &mut *code };
    let stop = code
        .as_any()
        .and_then(|any| any.downcast_mut::<car_adv::engine::usagestop::UsageStop>())
        .ok_or_else(|| "AttributeError".to_owned())?;
    stop_method(stop, name, args)
}

/// usage_pause's own `name(*args)` (seat inthost, H3a): what the test's RustCode reaches of car-adv's stop - the base
/// class's marking, holding and counting, and the stop's own memory (`_waiting`, `_once`, `_notice`, `notices`).
pub fn stop_method(
    stop: &car_adv::engine::usagestop::UsageStop,
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    let items: Vec<Value> = match args {
        Value::Array(items) => items.clone(),
        _ => Vec::new(),
    };
    let first = items.first().cloned().unwrap_or(Value::Null);
    let rows = |value: &Value| -> Vec<Map> {
        match value {
            Value::Array(items) => items
                .iter()
                .filter_map(|item| match item {
                    Value::Object(row) => Some(row.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    };
    let listed = |found: Vec<Map>| Value::Array(found.into_iter().map(Value::Object).collect());
    match name {
        "_mark" => Ok(listed(stop.with(|inner| inner.core.mark()))),
        "holding" => stop
            .with(|inner| inner.core.holding())
            .map(Value::Bool)
            .map_err(|raised| raised.class),
        "_count" => {
            let Some(code) = word(&first) else {
                return Err("TypeError".to_owned());
            };
            stop.with(|inner| inner.core.count(code));
            Ok(Value::Null)
        }
        "_waiting" => Ok(listed(stop.with(|inner| inner.waiting()))),
        "_once" => Ok(listed(stop.with(|inner| inner.once(rows(&first))))),
        "_notice" => {
            let (Some(kind), Some(Value::Object(window))) = (word(&first), items.get(1)) else {
                return Err("TypeError".to_owned());
            };
            Ok(Value::Bool(stop.with(|inner| inner.notice(kind, window))))
        }
        "notices" => {
            let now = match &first {
                Value::Int(whole) => whole.as_i64().unwrap_or(0) as f64,
                Value::Float(each) => *each,
                _ => return Err("TypeError".to_owned()),
            };
            Ok(Value::Array(stop.with(|inner| inner.notices(now))))
        }
        _ => Err("AttributeError".to_owned()),
    }
}

/// The hooks a request names as patched (none where it names none).
pub fn set(line: &Value) {
    let found = match field(line, "patched") {
        Value::Array(items) => items
            .iter()
            .filter_map(|item| match item {
                Value::Array(parts) if parts.len() == 3 => Some((
                    word(&parts[0])?.to_owned(),
                    word(&parts[1])?.to_owned(),
                    word(&parts[2])?.to_owned(),
                )),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    PATCHED.with(|patched| *patched.borrow_mut() = found);
    // seat proxy5f: the hooks a test replaced with a function (advproxy proxy5f_codes.called_hooks)
    let called = match field(line, "called") {
        Value::Array(items) => items
            .iter()
            .filter_map(|item| match item {
                Value::Array(parts) if parts.len() == 2 => {
                    Some((word(&parts[0])?.to_owned(), word(&parts[1])?.to_owned()))
                }
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    CALLED.with(|held| *held.borrow_mut() = called);
}

/// A shipped code with the test's patched hooks raising.
pub struct Hooked {
    pub id: String,
    /// The runtime's session (seat proxy5a2): what a hook patched with a function is asked of - and (seat proxy5f)
    /// what a replaced hook is asked through.
    pub session: i64,
    pub inner: Box<dyn Code>,
}

impl Hooked {
    fn function(&self, hook: &str) -> bool {
        PATCHED.with(|patched| {
            patched.borrow().iter().any(|(capability, name, class)| {
                *capability == self.id && name == hook && class == "__function__"
            })
        })
    }

    /// The test's function for `hook`, asked while the inner code and `view` can be reached by a nested request.
    fn asked(&mut self, hook: &str, view: &dyn View, wants: Wants) -> Spoke {
        let code: *mut (dyn Code + '_) = self.inner.as_mut();
        let seen: *const (dyn View + '_) = view;
        // SAFETY: the pointers are used only by `inner_call`, from a request read while this ask waits for its answer -
        // inside this call, where the code and the view are borrowed - and they are taken off the stack before this
        // returns.
        let at: InnerAt = unsafe {
            (
                std::mem::transmute::<*mut (dyn Code + '_), *mut (dyn Code + 'static)>(code),
                std::mem::transmute::<*const (dyn View + '_), *const (dyn View + 'static)>(seen),
            )
        };
        let depth = INNER.with(|inner| {
            let mut inner = inner.borrow_mut();
            inner.push((self.id.clone(), at));
            inner.len() - 1
        });
        // seat inthost: the view this hook was handed, by the id the test gave it (proxied VIEWS), so the test's function
        // is handed core's own view as on the reference - a replaced tick that keeps it for its errand reads it there
        let viewed = crate::proxied::VIEWS
            .with(|views| views.borrow().last().cloned().unwrap_or(Value::Null));
        let found = wire::ask(
            "hooked",
            vec![
                ("session", int(self.session)),
                ("capability", text(&self.id)),
                ("hook", text(hook)),
                ("view", viewed),
            ],
        );
        INNER.with(|inner| inner.borrow_mut().truncate(depth));
        let answer = found?;
        if let Value::Int(number) = field(&answer, "inner") {
            let number = number.as_i64().unwrap_or(0);
            return KEPT
                .with(|kept| kept.borrow_mut().remove(&number))
                .ok_or_else(|| Raised::new("RuntimeError"));
        }
        Ok(said_of(&answer, wants, self.session))
    }

    fn raised(&self, hook: &str) -> Option<Raised> {
        PATCHED.with(|patched| {
            patched
                .borrow()
                .iter()
                .find(|(capability, name, class)| {
                    *capability == self.id && name == hook && class != "__function__"
                })
                .map(|(_, _, class)| Raised::new(class))
        })
    }

    fn spoke(&mut self, hook: &str, call: impl FnOnce(&mut dyn Code) -> Spoke) -> Spoke {
        match self.raised(hook) {
            Some(raised) => Err(raised),
            None => call(self.inner.as_mut()),
        }
    }

    /// `spoke`, and where the test replaced `hook` with a function (seat proxy5f): that function asked with the
    /// hook's arguments (world seam `p5f_hook`), its answer said back as car-adv's code would say one.
    fn spoke_with(
        &mut self,
        hook: &str,
        arguments: &[&Value],
        call: impl FnOnce(&mut dyn Code) -> Spoke,
    ) -> Spoke {
        if let Some(raised) = self.raised(hook) {
            return Err(raised);
        }
        let replaced = CALLED.with(|held| {
            held.borrow()
                .iter()
                .any(|(capability, name)| *capability == self.id && name == hook)
        });
        if replaced {
            asked(self.session, &self.id, hook, arguments)
        } else {
            call(self.inner.as_mut())
        }
    }

    fn own<R>(
        &mut self,
        hook: &str,
        call: impl FnOnce(&mut dyn Code) -> Option<Result<R, Raised>>,
    ) -> Option<Result<R, Raised>> {
        match self.raised(hook) {
            Some(raised) => Some(Err(raised)),
            None => call(self.inner.as_mut()),
        }
    }
}

/// `code` wrapped for `id`, a replaced hook asked through the runtime's `session`.
pub fn wrap(id: &str, session: i64, code: Option<Box<dyn Code>>) -> Option<Box<dyn Code>> {
    code.map(|inner| {
        Box::new(Hooked {
            id: id.to_owned(),
            session,
            inner,
        }) as Box<dyn Code>
    })
}

/// The test's function at `hook` of `capability`'s code, asked (seat proxy5f).
fn asked(session: i64, capability: &str, hook: &str, arguments: &[&Value]) -> Spoke {
    use car_adv::capabilities::Said;
    use car_policy::plug::Alternative;
    let args = vec![
        Value::Str(car_machine::json::Str::new(hook)),
        Value::Array(arguments.iter().map(|each| (*each).clone()).collect()),
    ];
    let answer = crate::wire::ask(
        "world",
        vec![
            ("session", Value::from(session)),
            (
                "capability",
                Value::Str(car_machine::json::Str::new(capability)),
            ),
            ("seam", Value::Str(car_machine::json::Str::new("p5f_hook"))),
            ("args", Value::Array(args)),
        ],
    )
    .map_err(|raised| Raised::new(&raised.class))?;
    let list = |found: &Value| match found {
        Value::Array(items) => items.clone(),
        _ => Vec::new(),
    };
    Ok(if !matches!(field(&answer, "defer"), Value::Null) {
        Said::Defer
    } else if let Some(word) = word(field(&answer, "word")) {
        match Alternative::parse(word) {
            Some(found) => Said::Word(found),
            None => Said::Value(Value::Str(car_machine::json::Str::new(word))),
        }
    } else if !matches!(field(&answer, "tuple"), Value::Null) {
        Said::Tuple(list(field(&answer, "tuple")))
    } else if !matches!(field(&answer, "set"), Value::Null) {
        Said::Set(list(field(&answer, "set")))
    } else {
        Said::Value(field(&answer, "value").clone())
    })
}

impl Code for Hooked {
    fn records(&mut self, view: &dyn View) -> Spoke {
        if self.function("records") {
            return self.asked("records", view, Wants::Value);
        }
        self.spoke("records", |code| code.records(view))
    }
    fn gate(&mut self, name: &Value, record: &Value, facts: &Value) -> Spoke {
        self.spoke_with("gate", &[name, record, facts], |code| {
            code.gate(name, record, facts)
        })
    }
    fn text(&mut self, record: &Value, text: &Value) -> Spoke {
        self.spoke_with("text", &[record, text], |code| code.text(record, text))
    }
    fn sender(&mut self, record: &Value) -> Spoke {
        // seat proxy5a3: the chat's and the prompt queue's channels kept with their capability (ops_proxy5a3.rs);
        // seat proxy5f: a replaced sender asked of the test
        let said = self.spoke_with("sender", &[record], |code| code.sender(record));
        crate::ops_proxy5a3::labelled(&self.id, said)
    }
    fn outcome(&mut self, record: &Value, outcome: &Value) -> Spoke {
        self.spoke_with("outcome", &[record, outcome], |code| {
            code.outcome(record, outcome)
        })
    }
    fn schedule(&mut self, record: &Value, due: &Value) -> Spoke {
        self.spoke_with("schedule", &[record, due], |code| {
            code.schedule(record, due)
        })
    }
    fn tick(&mut self, view: &dyn View) -> Spoke {
        if self.function("tick") {
            return self.asked("tick", view, Wants::Errand);
        }
        self.spoke("tick", |code| code.tick(view))
    }
    fn start_route(&mut self, request: &Value) -> Spoke {
        self.spoke_with("start_route", &[request], |code| code.start_route(request))
    }
    fn partition(&mut self, records: &Value) -> Spoke {
        self.spoke_with("partition", &[records], |code| code.partition(records))
    }
    fn supervise(&mut self, facts: &Value) -> Spoke {
        self.spoke_with("supervise", &[facts], |code| code.supervise(facts))
    }
    fn delivery(&mut self, record: &Value) -> Spoke {
        self.spoke_with("delivery", &[record], |code| code.delivery(record))
    }
    fn unloaded(&mut self, record: &Value) -> Spoke {
        self.spoke_with("unloaded", &[record], |code| code.unloaded(record))
    }
    fn admission(&mut self, failure: &Value) -> Spoke {
        self.spoke_with("admission", &[failure], |code| code.admission(failure))
    }
    fn sessions(&mut self) -> Spoke {
        self.spoke("sessions", |code| code.sessions())
    }
    fn eligibility(&mut self) -> Spoke {
        self.spoke("eligibility", |code| code.eligibility())
    }
    fn notice(&mut self, facts: &Value) -> Spoke {
        self.spoke_with("notice", &[facts], |code| code.notice(facts))
    }
    fn power(&mut self, facts: &Value) -> Spoke {
        self.spoke_with("power", &[facts], |code| code.power(facts))
    }
    fn resident(&mut self, view: &dyn View) -> Spoke {
        self.spoke("resident", |code| code.resident(view))
    }
    fn bind(&mut self, binding: Binding) -> Option<Result<(), Raised>> {
        self.own("bind", |code| code.bind(binding))
    }
    fn rule_for(&mut self, facts: &Value, answer: &Value) -> Option<Result<Value, Raised>> {
        self.own("rule_for", |code| code.rule_for(facts, answer))
    }
    fn taken(
        &mut self,
        point: Point,
        answer: &Value,
        arguments: &[&Value],
    ) -> Option<Result<Value, Raised>> {
        self.own("taken", |code| code.taken(point, answer, arguments))
    }
    fn carries(&mut self, word: &Value) -> Option<Result<Value, Raised>> {
        self.own("carries", |code| code.carries(word))
    }
    fn not_taken(&mut self, record: &Value) -> Option<Result<(), Raised>> {
        self.own("not_taken", |code| code.not_taken(record))
    }
    fn holds(&mut self, record: &Value) -> Option<Result<Value, Raised>> {
        self.own("holds", |code| code.holds(record))
    }
    fn watched_due(&mut self, view: &dyn View) -> Option<Spoke> {
        self.own("watched_due", |code| code.watched_due(view))
    }
    fn words_sent(&mut self, record: &Value) -> Option<Result<(), Raised>> {
        self.own("words_sent", |code| code.words_sent(record))
    }
    fn acted_when_told(&mut self, told: Box<dyn FnOnce() + Send>) -> Option<Result<(), Raised>> {
        self.own("acted_when_told", |code| code.acted_when_told(told))
    }
    fn tend(&mut self, view: &dyn View) -> Option<Spoke> {
        self.own("tend", |code| code.tend(view))
    }
    fn images_of(&mut self, record: &Value) -> Option<Spoke> {
        self.own("images_of", |code| code.images_of(record))
    }
    fn as_any(&mut self) -> Option<&mut dyn std::any::Any> {
        self.inner.as_any()
    }
}
