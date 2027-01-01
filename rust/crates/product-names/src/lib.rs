//! Published names for the Antigravity build.
#![forbid(unsafe_code)]

macro_rules! published {
    (@port $port:literal; $($field:ident $constant:ident = $value:literal;)*) => {
        /// Distinct fields keep the case, punctuation and spelling expected by each reader.
        pub struct Product {
            pub port: &'static str,
            $(pub $field: &'static str,)*
        }

        pub const ANTIGRAVITY: &Product = &Product { port: stringify!($port), $($field: $value,)* };
        pub const PORT: i64 = $port;

        // Match arms as well as expressions need to name individual fields.
        $(pub const $constant: &str = ANTIGRAVITY.$field;)*

        impl Product {
            /// A complete enumeration for audits. It is compiled from the same rows as the fields.
            pub fn entries(&self) -> impl Iterator<Item = (&'static str, &'static str)> {
                [ ("port", self.port), $((stringify!($field), self.$field),)* ].into_iter()
            }
        }
    };
}

include!("antigravity.rs");

macro_rules! relay_and_cli {
    ($($field:ident $constant:ident = $value:literal;)*) => {
        pub struct RelayAndCli {
            $(pub $field: &'static str,)*
        }
        pub const RELAY_AND_CLI: &RelayAndCli = &RelayAndCli { $($field: $value,)* };
        $(pub const $constant: &str = RELAY_AND_CLI.$field;)*

        impl RelayAndCli {
            pub fn entries(&self) -> impl Iterator<Item = (&'static str, &'static str)> {
                [ $((stringify!($field), self.$field),)* ].into_iter()
            }
        }
    };
}

include!("relay.rs");

/// Fields the shared core must leave out of this build.
pub const ABSENT: &[(&str, &str)] = &[
    (
        "status_api",
        "OpenAI's service status. Python still spells it, but no feature offered here asks that page.",
    ),
    (
        "chat_prefix",
        "Codex's own link. Python still spells it, but this product never opens a Codex conversation.",
    ),
    (
        "pipe",
        "The Codex app's own pipe. Python still spells it, but this product never talks to that app.",
    ),
    (
        "client_type",
        "What the other product calls itself on the Codex app's pipe, which this one never opens.",
    ),
    ("host_class", "No such window class in the Python UI."),
    (
        "window_class",
        "Four concrete class templates are listed separately.",
    ),
    ("forms_class", "No such window class in the Python UI."),
    ("beside_class", "No such window class in the Python UI."),
    (
        "core",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "library",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "host",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "setup",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "link",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "measure",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "marketplace",
        "No marketplace registration. Advanced retains a hook lookup only.",
    ),
    ("layout_prefix", "Only legacy layout documentation remains."),
    ("layout_file", "Only legacy layout documentation remains."),
    (
        "usage_export",
        "No corresponding file name in the Python release.",
    ),
    (
        "compat_export",
        "No corresponding file name in the Python release.",
    ),
    (
        "paste_prefix",
        "No corresponding file name in the Python release.",
    ),
    (
        "archive_name",
        "No corresponding file name in the Python release.",
    ),
    (
        "link_stem",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "advanced_stem",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "measure_stem",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "setup_path",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "exe_path",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "engine_path",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "app_family",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "package_prefix",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "app_id",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "app_title",
        "No matching PE description in the Python build.",
    ),
    (
        "app_vendor_path",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "app_bin_suffix",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "app_state",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "numbers",
        "No corresponding file name in the Python release.",
    ),
    (
        "words_cache",
        "No corresponding file name in the Python release.",
    ),
    (
        "desktop_path",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "desktop_suffix",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "desktop_lower",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "localproof",
        "No corresponding file name in the Python release.",
    ),
    (
        "goaltries",
        "No corresponding file name in the Python release.",
    ),
    (
        "env_car_setup_archive_path",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_setup_version",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_setup_filename",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_setup_edition",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_setup_archive_name",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_setup_archive_length",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_gui_locked",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_soak_probe",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_core_panic",
        "No such environment input in the Python release.",
    ),
    (
        "env_codex_ar_render_out",
        "No such environment input in the Python release.",
    ),
    (
        "env_disable_auto_resume",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_no_real_ipc",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_no_real_toast",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_no_real_engine",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_no_real_power",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_no_real_launch",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_no_real_secrets",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_no_real_network",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_no_real_processes",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_proof_registry_build",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_proof_registry_hive",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_no_real_registry",
        "No such environment input in the Python release.",
    ),
    (
        "env_legacy_entry",
        "No such environment input in the Python release.",
    ),
    (
        "env_setup_claimed_home",
        "No such environment input in the Python release.",
    ),
    (
        "env_setup_claimed_core",
        "No such environment input in the Python release.",
    ),
    (
        "env_setup_claimed_token",
        "No such environment input in the Python release.",
    ),
    (
        "env_dashboard_starts_setup",
        "No such environment input in the Python release.",
    ),
    (
        "env_updating_page",
        "No such environment input in the Python release.",
    ),
    (
        "env_test_core",
        "No such environment input in the Python release.",
    ),
    (
        "env_test_core_script",
        "No such environment input in the Python release.",
    ),
    (
        "env_test_core_exe",
        "No such environment input in the Python release.",
    ),
    (
        "env_codex_app_server_ws_url",
        "No such environment input in the Python release.",
    ),
    (
        "env_car_metaseed_root",
        "No such environment input in the Python release.",
    ),
    (
        "browser_agent",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "app_server_family",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "client_report",
        "No corresponding file name in the Python release.",
    ),
    (
        "host_registry",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "app_nt_prefix",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "env_car_setup_archive_sha256",
        "No such environment input in the Python release.",
    ),
    ("access_class", "No such window class in the Python UI."),
    (
        "standard_title",
        "No matching PE description in the Python build.",
    ),
    (
        "setup_title",
        "No matching PE description in the Python build.",
    ),
    (
        "link_title",
        "No matching PE description in the Python build.",
    ),
    (
        "library_title",
        "No matching PE description in the Python build.",
    ),
    (
        "legacy_title",
        "No matching PE description in the Python build.",
    ),
    (
        "legacy_window_title",
        "No matching PE description in the Python build.",
    ),
    (
        "host_title",
        "No matching PE description in the Python build.",
    ),
    (
        "advanced_title",
        "No matching PE description in the Python build.",
    ),
    (
        "advanced_setup_title",
        "No matching PE description in the Python build.",
    ),
    (
        "hook_title",
        "No matching PE description in the Python build.",
    ),
    (
        "measure_title",
        "No matching PE description in the Python build.",
    ),
    (
        "advanced_library_title",
        "No matching PE description in the Python build.",
    ),
    (
        "app_publisher",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "app_cli",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "sandbox_group",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "native_hosts",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "words_cache_prefix",
        "No corresponding file name in the Python release.",
    ),
    (
        "app_scheme",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "app_nt_store",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "default_package",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "store_package",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "advanced_url",
        "Advanced publishes a repository path, not a fixed URL.",
    ),
    (
        "setup_end",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "advanced_build_manifest",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "advanced_locale",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "advanced_settings",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "app_manifest_host",
        "Codex desktop or app-server identity does not apply to agy.",
    ),
    (
        "env_car_access_reader",
        "No such environment input in the Python release.",
    ),
    ("abi_start", "No native core exports in the Python release."),
    ("abi_stop", "No native core exports in the Python release."),
    (
        "abi_bridge",
        "No native core exports in the Python release.",
    ),
    (
        "abi_next_event",
        "No native core exports in the Python release.",
    ),
    (
        "abi_post_action",
        "No native core exports in the Python release.",
    ),
    ("abi_free", "No native core exports in the Python release."),
    (
        "entry_legacy",
        "No matching native build artifact or launcher in this distribution.",
    ),
    (
        "entry_command",
        "No matching native build artifact or launcher in this distribution.",
    ),
];
