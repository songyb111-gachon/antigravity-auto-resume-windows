//! The product chosen for this build. All spellings are literal, including published exceptions.
//! Shared as source so the colour library stays pure std and configuration keeps its one dependency.
//!
//! A build that says nothing is the Codex product. `--cfg car_product_file` in RUSTFLAGS takes the table the variable
//! `CAR_PRODUCT_NAMES` names instead (a full path; the same `product! { .. }` form as codex.rs).

macro_rules! product {
    (@port $port:literal; $($field:ident $constant:ident = $value:literal;)*) => {
        /// Distinct fields keep the case, punctuation and spelling expected by each reader.
        pub struct Product {
            pub port: &'static str,
            $(pub $field: &'static str,)*
        }

        /// The table this build was given.
        pub const THIS: &Product = &Product { port: stringify!($port), $($field: $value,)* };
        /// The name every caller had before a second product could be chosen. It is [`THIS`], whichever that is.
        pub const CODEX: &Product = THIS;
        pub const PORT: i64 = $port;

        // Match arms as well as expressions need to name individual fields.
        $(pub const $constant: &str = THIS.$field;)*

        /// Keep only tool names in the page, even in an unoptimized build.
        pub const TOOLS: [(&str, &str); 0 $(+ is_tool(stringify!($field)) as usize)*] = {
            const COUNT: usize = 0 $(+ is_tool(stringify!($field)) as usize)*;
            let mut rows = [("", ""); COUNT];
            let mut rest = rows.as_mut_slice();
            $(if is_tool(stringify!($field))
                && let [head, tail @ ..] = rest
            {
                *head = (stringify!($field), $value);
                rest = tail;
            })*
            let _ = rest;
            rows
        };

        // This file also stands alone in build scripts without the exported macro.
        macro_rules! product_text {
            $(($field, $default:literal) => { $value };)*
            ($key:ident, $default:literal) => { $default };
        }

        /// A product without the shared engine can still write some of its reasons.
        pub fn writes_reason(word: &str) -> bool {
            let reason = word.split_once(':').map_or(word, |(base, _)| base);
            !lacks("engine") || product_text!(reasons, "").split_ascii_whitespace().any(|w| w == reason)
        }

        /// Local compatibility data can also hold back a send.
        pub fn has_compatibility_gate() -> bool {
            !lacks("compatibility") || matches!(product_text!(local_card, ""), "yes")
        }

        pub fn card_refresh() -> bool {
            matches!(product_text!(card_refresh, ""), "yes") && matches!(product_text!(local_card, ""), "yes")
        }

        /// A product can report its own version without offering the engine or its card.
        pub fn own_report() -> bool {
            (!lacks("engine") && !lacks("compatibility"))
                || matches!(product_text!(own_report, ""), "yes")
        }

        impl Product {
            /// A complete enumeration for audits. It is compiled from the same rows as the fields.
            pub fn entries(&self) -> impl Iterator<Item = (&'static str, &'static str)> {
                [ ("port", self.port), $((stringify!($field), self.$field),)* ].into_iter()
            }
        }
    };
}

const fn is_tool(key: &str) -> bool {
    matches!(key.as_bytes(), [b't', b'o', b'o', b'l', b'_', ..])
}

#[path = "article.rs"]
pub mod article;

#[cfg(not(car_product_file))]
include!("codex.rs");
#[cfg(car_product_file)]
include!(env!("CAR_PRODUCT_NAMES"));

/// Codex's own product: its plugin is registered through the marketplace command, its MCP connection starts the watcher,
/// and its texts stay as they were published. A sister may well have a plugin; it brings its own steps and words.
pub const IS_CODEX: bool = THIS.is_codex();

impl Product {
    const fn is_codex(&self) -> bool {
        matches!(self.id.as_bytes(), b"codex")
    }

    /// Boundary products share one open reservation per conversation across the core and advanced ledgers.
    pub const fn reservation_index(&self) -> bool {
        !self.is_codex()
    }
}

/// What a product may be without: the card of measured compatibility, the version of the app's engine, more than one home
/// of the app, and the count of its cloud tasks.
pub const PARTS: [&str; 4] = ["compatibility", "engine", "homes", "cloud"];

/// Whether this product is without a part, as its row `lacks` says.
pub fn lacks(part: &str) -> bool {
    LACKS.split_ascii_whitespace().any(|one| one == part)
}

// A build script is not given RUSTFLAGS when cargo builds for a named --target. Half a program under each name is
// worse than none, so a file that is named and not taken stops the build.
#[cfg(not(car_product_file))]
const _: () = assert!(
    option_env!("CAR_PRODUCT_NAMES").is_none(),
    "CAR_PRODUCT_NAMES is set, but --cfg car_product_file did not reach this crate"
);
