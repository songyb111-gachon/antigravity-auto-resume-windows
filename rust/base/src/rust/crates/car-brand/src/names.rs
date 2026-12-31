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

        impl Product {
            /// A complete enumeration for audits. It is compiled from the same rows as the fields.
            pub fn entries(&self) -> impl Iterator<Item = (&'static str, &'static str)> {
                [ ("port", self.port), $((stringify!($field), self.$field),)* ].into_iter()
            }
        }
    };
}

#[cfg(not(car_product_file))]
include!("codex.rs");
#[cfg(car_product_file)]
include!(env!("CAR_PRODUCT_NAMES"));

// A build script is not given RUSTFLAGS when cargo builds for a named --target. Half a program under each name is
// worse than none, so a file that is named and not taken stops the build.
#[cfg(not(car_product_file))]
const _: () = assert!(
    option_env!("CAR_PRODUCT_NAMES").is_none(),
    "CAR_PRODUCT_NAMES is set, but --cfg car_product_file did not reach this crate"
);
