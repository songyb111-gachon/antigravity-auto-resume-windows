//! The watcher logs the fault class and keeps the message for callers.

use car_machine::caught::{Payload, catch, class_of, raised};
use car_store::errors::Kind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Newer {
    State,
    RecordShape,
}

/// Keep the exception's words even for scripted variants with a nonstandard detail.
#[derive(Clone, Debug)]
pub enum Fault {
    Newer { kind: Newer, message: String },
    Unreadable { message: String },
    Store { kind: Kind, message: String },
    Control { message: String },
    NotJoined { message: String },
    Panic { class: String, message: String },
    Named { class: String, message: String },
}

impl Fault {
    pub fn named(class: &str, message: impl Into<String>) -> Self {
        let message = message.into();
        match class {
            "StateFromNewerVersion" => Self::Newer {
                kind: Newer::State,
                message,
            },
            "RecordSchemaMismatch" => Self::Newer {
                kind: Newer::RecordShape,
                message,
            },
            "Unreadable" => Self::Unreadable { message },
            "StoreError" => Self::Store {
                kind: Kind::Store,
                message,
            },
            "UpgradePending" => Self::Store {
                kind: Kind::UpgradePending,
                message,
            },
            "ControlError" => Self::Control { message },
            "EngineNotJoined" => Self::NotJoined { message },
            _ => Self::Named {
                class: class.into(),
                message,
            },
        }
    }

    pub fn class(&self) -> &str {
        match self {
            Self::Newer {
                kind: Newer::State, ..
            } => "StateFromNewerVersion",
            Self::Newer {
                kind: Newer::RecordShape,
                ..
            } => "RecordSchemaMismatch",
            Self::Unreadable { .. } => "Unreadable",
            Self::Control { .. } => "ControlError",
            Self::NotJoined { .. } => "EngineNotJoined",
            Self::Store { kind, .. } => kind.class(),
            Self::Panic { class, .. } | Self::Named { class, .. } => class,
        }
    }
    pub fn message(&self) -> &str {
        match self {
            Self::Newer { message, .. }
            | Self::Unreadable { message }
            | Self::Store { message, .. }
            | Self::Control { message }
            | Self::NotJoined { message }
            | Self::Panic { message, .. }
            | Self::Named { message, .. } => message,
        }
    }
    pub fn is_newer(&self) -> bool {
        matches!(self, Self::Newer { .. })
    }
    pub fn is_store_refusal(&self) -> bool {
        matches!(self, Self::Store { .. })
    }

    pub fn of_panic(payload: &Payload) -> Self {
        let message = raised(&**payload)
            .map(|found| found.message.clone())
            .or_else(|| {
                payload
                    .downcast_ref::<&str>()
                    .map(|text| (*text).to_owned())
            })
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        // A panic carrying a known class must still reach that class's loop branch.
        match Self::named(&class_of(&**payload), message) {
            Self::Named { class, message } => Self::Panic { class, message },
            classified => classified,
        }
    }
}

// As before, two exceptions with the same class and text compare equal whatever raised them.
impl PartialEq for Fault {
    fn eq(&self, other: &Self) -> bool {
        self.class() == other.class() && self.message() == other.message()
    }
}
impl Eq for Fault {}

impl std::fmt::Display for Fault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.class(), self.message())
    }
}

impl From<car_store::errors::Error> for Fault {
    fn from(error: car_store::errors::Error) -> Fault {
        Fault::named(error.class(), error.message())
    }
}

impl From<car_control::error::Failure> for Fault {
    fn from(error: car_control::error::Failure) -> Fault {
        match error {
            car_control::error::Failure::Control(refused) => {
                Fault::named("ControlError", lossy(&refused.message))
            }
            car_control::error::Failure::Other(class) => Fault::named(&class, ""),
        }
    }
}

impl From<car_control::host::Raised> for Fault {
    fn from(error: car_control::host::Raised) -> Fault {
        Fault::named(&error.class, error.message)
    }
}

impl From<Fault> for car_control::host::Raised {
    fn from(failed: Fault) -> Self {
        Self::new(failed.class(), failed.message())
    }
}

/// A result of the watcher's own.
pub type Res<T> = Result<T, Fault>;

/// `try: body() except Exception`: the body's own error, or a panic read as the exception it stands for (D15).
pub fn guarded<T>(body: impl FnOnce() -> Res<T>) -> Res<T> {
    match catch(body) {
        Ok(result) => result,
        Err(payload) => Err(Fault::of_panic(&payload)),
    }
}

/// The body, any panic in it caught and dropped: a thread's or a callback's last word (D15).
pub fn quietly(body: impl FnOnce()) {
    let _ = catch(body);
}

/// A Python `str` as Rust text, a surrogate as U+FFFD.
pub fn lossy(text: &car_machine::json::Str) -> String {
    text.code_points()
        .map(|point| char::from_u32(point).unwrap_or('\u{fffd}'))
        .collect()
}
