// env! and format! require a literal at expansion time. Keep those spellings in the same table.
macro_rules! product {
    (@port $port:literal; $($field:ident $constant:ident = $value:literal;)*) => {
        #[macro_export]
        macro_rules! product_text {
            (port) => { $port };
            $(($field) => { $value };)*
            // Optional rows keep older product tables usable without copying defaults into them.
            $(($field, $default:literal) => { $value };)*
            ($key:ident, $default:literal) => { $default };
        }
    };
}
#[cfg(not(car_product_file))]
include!("codex.rs");
#[cfg(car_product_file)]
include!(env!("CAR_PRODUCT_NAMES"));
