/// A hook that raised (Python: any exception out of a capability's code). It costs its own answer and trips its
/// capability (or, kept on, passes it over for that record: K8). `class` is the exception's type, `cause` the type it
/// was raised from and `at` the edition's frames it passed (`file:line function < ...`), as the watcher's log line
/// says them (`runtime._said_raised`); a Rust code says what it knows of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raised {
    pub class: String,
    pub cause: Option<String>,
    pub at: Option<String>,
}

impl Raised {
    /// An exception of `class`, from nothing, passing no frame of the edition's.
    pub fn new(class: &str) -> Self {
        Raised {
            class: class.to_owned(),
            cause: None,
            at: None,
        }
    }

    /// What a code that has no hook at a point raises when asked there (Python's AttributeError).
    pub fn missing() -> Self {
        Raised::new("AttributeError")
    }

    /// An exception of `class` raised at the caller's own place: `at` is Rust's location (`file name:line`) where
    /// the reference's line names its Python frames (`anchor.py:N look`) - the port has none (maintainer 2026-11-30,
    /// DECISIONS.md: test_advanced_window_anchor_state's SaidTests on the amendment list). Never a folder.
    #[track_caller]
    pub fn here(class: &str) -> Self {
        let location = std::panic::Location::caller();
        let file = location
            .file()
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default();
        Raised {
            class: class.to_owned(),
            cause: None,
            at: Some(format!("{file}:{}", location.line())),
        }
    }
}
