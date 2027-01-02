// Read the published literals directly. The core also uses these as format strings
// and in macros, so fields must still be literals when its product! expands.
// A separate input macro keeps the exported literal macro visible inside functions.
macro_rules! published {
    (@port $port:literal; $($field:ident $constant:ident = $value:literal;)*) => {
        adapt! { (@port $port;) $(($field $constant = $value;))* }
    };
}

macro_rules! adapt {
    (($($rows:tt)*)) => {
        product! {
            $($rows)*
            id ID = "antigravity";
            chat_prefix CHAT_PREFIX = "about:invalid#";
            host_class HOST_CLASS = "AntigravityAutoResume.HostPump";
            window_class WINDOW_CLASS = "AntigravityAutoResume{class_type}-{}-{}";
            forms_class FORMS_CLASS = "WindowsForms10.AntigravityAutoResume.Window";
            beside_class BESIDE_CLASS = "AntigravityAutoResume.Beside";
            pipe PIPE = "\\\\.\\pipe\\antigravity-ipc";
            core CORE = "aar_core";
            library LIBRARY = "aar_core.dll";
            host HOST = "AntigravityAutoResume.exe";
            setup SETUP = "antigravity-auto-resume-setup.exe";
            link LINK = "antigravity-auto-resume-link.exe";
            measure MEASURE = "antigravity-auto-resume-measure.exe";
            marketplace MARKETPLACE = "antigravity-auto-resume-windows";
            layout_prefix LAYOUT_PREFIX = "antigravity-layout.";
            layout_file LAYOUT_FILE = "antigravity-layout.json";
            usage_export USAGE_EXPORT = "antigravity-usage.csv";
            compat_export COMPAT_EXPORT = "antigravity-compat-report.json";
            paste_prefix PASTE_PREFIX = "antigravity-auto-resume-paste-";
            archive_name ARCHIVE_NAME = "antigravity-auto-resume-{}";
            link_stem LINK_STEM = "antigravity-auto-resume-link";
            advanced_stem ADVANCED_STEM = "AntigravityAutoResumeSettingsAdvanced";
            measure_stem MEASURE_STEM = "antigravity-auto-resume-measure";
            setup_path SETUP_PATH = "payload/app/bin/antigravity-auto-resume-setup.exe";
            exe_path EXE_PATH = "app/bin/antigravity-auto-resume.exe";
            engine_path ENGINE_PATH = "{}\\agy\\bin\\agy.exe";
            app_family APP_FAMILY = "Unknown.Antigravity_0000000000000";
            package_prefix PACKAGE_PREFIX = "Unknown.Antigravity_";
            app_id APP_ID = "Unknown.Antigravity";
            app_title APP_TITLE = "Antigravity";
            app_vendor_path APP_VENDOR_PATH = "agy/bin";
            app_bin_suffix APP_BIN_SUFFIX = "\\agy.exe";
            app_state APP_STATE = ".antigravity-global-state.json";
            numbers NUMBERS = "numbers.log";
            words_cache WORDS_CACHE = "advanced-words-cache.json";
            desktop_path DESKTOP_PATH = "Antigravity.exe";
            desktop_suffix DESKTOP_SUFFIX = "\\Antigravity.exe";
            desktop_lower DESKTOP_LOWER = "antigravity.exe";
            localproof LOCALPROOF = "localproof.json";
            goaltries GOALTRIES = "goaltries.json";
            env_car_setup_archive_path ENV_CAR_SETUP_ARCHIVE_PATH = "AAR_SETUP_ARCHIVE_PATH";
            env_car_setup_version ENV_CAR_SETUP_VERSION = "AAR_SETUP_VERSION";
            env_car_setup_filename ENV_CAR_SETUP_FILENAME = "AAR_SETUP_FILENAME";
            env_car_setup_edition ENV_CAR_SETUP_EDITION = "AAR_SETUP_EDITION";
            env_car_setup_archive_name ENV_CAR_SETUP_ARCHIVE_NAME = "AAR_SETUP_ARCHIVE_NAME";
            env_car_setup_archive_length ENV_CAR_SETUP_ARCHIVE_LENGTH = "AAR_SETUP_ARCHIVE_LENGTH";
            env_car_gui_locked ENV_CAR_GUI_LOCKED = "AAR_GUI_LOCKED";
            env_car_soak_probe ENV_CAR_SOAK_PROBE = "AAR_SOAK_PROBE";
            env_car_core_panic ENV_CAR_CORE_PANIC = "AAR_CORE_PANIC";
            env_codex_ar_render_out ENV_CODEX_AR_RENDER_OUT = "ANTIGRAVITY_AR_RENDER_OUT";
            env_disable_auto_resume ENV_DISABLE_AUTO_RESUME = "DISABLE_AUTO_RESUME";
            env_car_no_real_ipc ENV_CAR_NO_REAL_IPC = "AAR_NO_REAL_IPC";
            env_car_no_real_toast ENV_CAR_NO_REAL_TOAST = "AAR_NO_REAL_TOAST";
            env_car_no_real_engine ENV_CAR_NO_REAL_ENGINE = "AAR_NO_REAL_ENGINE";
            env_car_no_real_power ENV_CAR_NO_REAL_POWER = "AAR_NO_REAL_POWER";
            env_car_no_real_launch ENV_CAR_NO_REAL_LAUNCH = "AAR_NO_REAL_LAUNCH";
            env_car_no_real_secrets ENV_CAR_NO_REAL_SECRETS = "AAR_NO_REAL_SECRETS";
            env_car_no_real_network ENV_CAR_NO_REAL_NETWORK = "AAR_NO_REAL_NETWORK";
            env_car_no_real_processes ENV_CAR_NO_REAL_PROCESSES = "AAR_NO_REAL_PROCESSES";
            env_car_proof_registry_build ENV_CAR_PROOF_REGISTRY_BUILD = "AAR_PROOF_REGISTRY_BUILD";
            env_car_proof_registry_hive ENV_CAR_PROOF_REGISTRY_HIVE = "AAR_PROOF_REGISTRY_HIVE";
            env_car_no_real_registry ENV_CAR_NO_REAL_REGISTRY = "AAR_NO_REAL_REGISTRY";
            env_legacy_entry ENV_LEGACY_ENTRY = "ANTIGRAVITY_AUTO_RESUME_LEGACY_ENTRY";
            env_setup_claimed_home ENV_SETUP_CLAIMED_HOME = "ANTIGRAVITY_AUTO_RESUME_SETUP_CLAIMED_HOME";
            env_setup_claimed_core ENV_SETUP_CLAIMED_CORE = "ANTIGRAVITY_AUTO_RESUME_SETUP_CLAIMED_CORE";
            env_setup_claimed_token ENV_SETUP_CLAIMED_TOKEN = "ANTIGRAVITY_AUTO_RESUME_SETUP_CLAIMED_TOKEN";
            env_dashboard_starts_setup ENV_DASHBOARD_STARTS_SETUP = "ANTIGRAVITY_AUTO_RESUME_DASHBOARD_STARTS_SETUP";
            env_updating_page ENV_UPDATING_PAGE = "ANTIGRAVITY_AUTO_RESUME_UPDATING_PAGE";
            env_test_core ENV_TEST_CORE = "ANTIGRAVITY_AUTO_RESUME_TEST_CORE";
            env_test_core_script ENV_TEST_CORE_SCRIPT = "ANTIGRAVITY_AUTO_RESUME_TEST_CORE_SCRIPT";
            env_test_core_exe ENV_TEST_CORE_EXE = "ANTIGRAVITY_AUTO_RESUME_TEST_CORE_EXE";
            env_codex_app_server_ws_url ENV_CODEX_APP_SERVER_WS_URL = "ANTIGRAVITY_APP_SERVER_WS_URL";
            env_car_metaseed_root ENV_CAR_METASEED_ROOT = "AAR_METASEED_ROOT";
            browser_agent BROWSER_AGENT = "antigravity.";
            app_server_family APP_SERVER_FAMILY = "Unknown.Antigravity_0000000000000";
            status_api STATUS_API = "https://example.invalid/unsupported";
            client_report CLIENT_REPORT = "antigravity-cli-{version}.json";
            host_registry HOST_REGISTRY = "Software\\Classes\\antigravity";
            app_nt_prefix APP_NT_PREFIX = "\\unknown.antigravity_";
            env_car_setup_archive_sha256 ENV_CAR_SETUP_ARCHIVE_SHA256 = "AAR_SETUP_ARCHIVE_SHA256";
            access_class ACCESS_CLASS = "AntigravityAutoResume.AccessProbe";
            standard_title STANDARD_TITLE = "Antigravity Auto Resume (standard edition)";
            setup_title SETUP_TITLE = "Antigravity Auto Resume setup (standard edition)";
            link_title LINK_TITLE = "Antigravity Auto Resume link handler";
            library_title LIBRARY_TITLE = "Antigravity Auto Resume core library (standard edition)";
            legacy_title LEGACY_TITLE = "Antigravity Auto Resume compatibility entry";
            legacy_window_title LEGACY_WINDOW_TITLE = "Antigravity Auto Resume compatibility entry (windowless)";
            host_title HOST_TITLE = "Antigravity Auto Resume watcher host";
            advanced_title ADVANCED_TITLE = "Antigravity Auto Resume (advanced edition)";
            advanced_setup_title ADVANCED_SETUP_TITLE = "Antigravity Auto Resume setup (advanced edition)";
            hook_title HOOK_TITLE = "Antigravity Auto Resume Stop hook launcher";
            measure_title MEASURE_TITLE = "Antigravity Auto Resume measuring helper";
            advanced_library_title ADVANCED_LIBRARY_TITLE = "Antigravity Auto Resume core library (advanced edition)";
            app_publisher APP_PUBLISHER = "0000000000000";
            app_cli APP_CLI = "agy ";
            sandbox_group SANDBOX_GROUP = "antigravitysandboxusers";
            native_hosts NATIVE_HOSTS = "chrome-native-hosts-v2.json";
            words_cache_prefix WORDS_CACHE_PREFIX = "advanced-words-cache.";
            app_scheme APP_SCHEME = "antigravity";
            app_nt_store APP_NT_STORE = "\\WindowsApps\\Unknown.Antigravity_";
            default_package DEFAULT_PACKAGE = "{default}\\Unknown.Antigravity_";
            store_package STORE_PACKAGE = "{folder}\\Unknown.Antigravity_";
            advanced_url ADVANCED_URL = "https://example.invalid/unsupported";
            words WORDS = "../../../../../product/words/{locale}.json";
            setup_end SETUP_END = "antigravity-auto-resume-setup: ended ";
            advanced_build_manifest ADVANCED_BUILD_MANIFEST = "../../../../../../../plugin/plugin.json";
            advanced_locale ADVANCED_LOCALE = "../../../src/antigravity_auto_resume_advanced/locales/{locale}.json";
            client_type CLIENT_TYPE = "{\"clientType\": \"antigravity-auto-resume\"}";
            advanced_settings ADVANCED_SETTINGS = "AntigravityAutoResumeSettingsAdvanced.exe";
            app_manifest_host APP_MANIFEST_HOST = "AntigravityAutoResume.Host";
            env_car_access_reader ENV_CAR_ACCESS_READER = "AAR_ACCESS_READER";
            abi_start ABI_START = "car_start";
            abi_stop ABI_STOP = "car_stop";
            abi_bridge ABI_BRIDGE = "car_bridge";
            abi_next_event ABI_NEXT_EVENT = "car_next_event";
            abi_post_action ABI_POST_ACTION = "car_post_action";
            abi_free ABI_FREE = "car_free";
            entry_legacy ENTRY_LEGACY = "{home}\\app\\src\\auto_resume.py";
            entry_command ENTRY_COMMAND = "auto_resume";
            env_handover_update ENV_HANDOVER_UPDATE = "ANTIGRAVITY_AR_HANDOVER_UPDATE";
            env_remove_confirm ENV_REMOVE_CONFIRM = "ANTIGRAVITY_AR_REMOVE_CONFIRM";
            env_setup_repair ENV_SETUP_REPAIR = "ANTIGRAVITY_AUTO_RESUME_SETUP_REPAIR";
            dashboard_place DASHBOARD_PLACE = "dashboard-place.txt";
            dashboard_place_temp DASHBOARD_PLACE_TEMP = "dashboard-place.tmp";
            usage_answers USAGE_ANSWERS = "usage-answers.sqlite";
            default_home DEFAULT_HOME = "default-home.txt";
            homes_lost HOMES_LOST = "homes-lost.txt";
            panel_global PANEL_GLOBAL = "__ANTIGRAVITY_AUTO_RESUME";
            lacks LACKS = "engine homes cloud";
            look LOOK = "../../../../../product/look.rs";
            app_exe_help APP_EXE_HELP = "cli.app_exe_help";
            tip_pools TIP_POOLS = "yes";
            setup_plugin SETUP_PLUGIN = "yes";
            setup_install_lines SETUP_INSTALL_LINES = "0.27|plugin_check|Checking the Antigravity plugin;0.62|plugin|Copying the Antigravity plugin";
            setup_update_lines SETUP_UPDATE_LINES = "0.40|prepare|Checking the Antigravity plugin;0.68|plugin|Copying the Antigravity plugin";
            setup_remove_lines SETUP_REMOVE_LINES = "0.40|remove_plugin|Removing the Antigravity plugin";
            setup_held SETUP_HELD = "[x]  Antigravity is holding the plugin files";
            setup_held_remove SETUP_HELD_REMOVE = "Close Antigravity to release the plugin files, then run this uninstaller again";
            setup_held_word SETUP_HELD_WORD = "installer.done.antigravity_open";
            setup_again_word SETUP_AGAIN_WORD = "installer.try_again";
            setup_without SETUP_WITHOUT = "Without agy, tasks stopped by temporary errors ";
            setup_without_word SETUP_WITHOUT_WORD = "desktop.agy_missing";
            setup_no_app SETUP_NO_APP = "no-antigravity";
            own_report OWN_REPORT = "yes";
            local_card LOCAL_CARD = "yes";
            card_refresh CARD_REFRESH = "yes";
            card_labels CARD_LABELS = "desktop.home desktop.version compat.reported compat.local desktop.compat compat.data desktop.relay compat.route desktop.agy";
            relay RELAY = "yes";
            reasons REASONS = "engine_unavailable app_server_unmatched";
            rescan_reason RESCAN_REASON = "desktop.rescan.reason.";
            no_answer_word NO_ANSWER_WORD = "action.no_answer";
            updated_from_word UPDATED_FROM_WORD = "selfcheck.unpaired_after_update";
            pick_notes PICK_NOTES = "advanced_since";
            handover_alias HANDOVER_ALIAS = "-Force";
            plugin_order PLUGIN_ORDER = "before";
            setup_part SETUP_PART = "../../../../../product/setup.json";
            // What this product does otherwise than Codex's, each as 0.1.4 does it.
            capacity_retry_after CAPACITY_RETRY_AFTER = "yes";
            forced_ordinary_cap FORCED_ORDINARY_CAP = "yes";
            retry_busy_ledger RETRY_BUSY_LEDGER = "yes";
            extra_notices EXTRA_NOTICES = "terminal_permission=terminal_policy";
            extra_reasons EXTRA_REASONS = "engine_incompatible";
            extra_skips EXTRA_SKIPS = "interrupted_app_resumes conversation_not_idle not_fully_idle background_tasks termination_not_error projection_stale";
            report_version REPORT_VERSION = "antigravity_version";
            report_engine REPORT_ENGINE = "desktop";
            report_written_reset REPORT_WRITTEN_RESET = "yes";
            report_version_form REPORT_VERSION_FORM = "bare";
            report_log_line REPORT_LOG_LINE = "compatibility: @WORD@ for Desktop @VERSION@ (";
            report_log_passes REPORT_LOG_PASSES = "VERIFIED CHECKED COMPATIBLE";
            report_log_covers REPORT_LOG_COVERS = "engine_present";
            report_source REPORT_SOURCE = "desktop_view";
            report_rule REPORT_RULE = "a record counts for this version only when the product's compatibility log lines before and after it - or the Antigravity Desktop version installed now - name this version and no other";
            report_note REPORT_NOTE = "Written on this PC from its own records and sent nowhere: counts, states and times, with no conversation text, identifiers, paths or names. progress_items are null: the Dashboard does not read Antigravity's conversation files.";
            report_windows REPORT_WINDOWS = "yes";
            // The log's sentences that are ours: every one 0.1.4 words otherwise than the original.
            log_words LOG_WORDS = "../../../../../product/log-words.json";
            log_home LOG_HOME = "this Desktop home";
            log_adapter LOG_ADAPTER = "initialising Antigravity adapter";
            // Our own marker in the conversation: the continuation was delivered, and no person took over.
            rescan_arrived RESCAN_ARRIVED = "marker_in_transcript";
            // The settings page: crates/aar-product/assets/panel/REGISTRATION.md.
            panel_script PANEL_SCRIPT = "../../../../../../../crates/aar-product/assets/panel/panel.js";
            panel_style PANEL_STYLE = "../../../../../../../crates/aar-product/assets/panel/panel.css";
            panel_mime PANEL_MIME = "text/html;profile=mcp-app";
            panel_tool_meta PANEL_TOOL_META = "{\"ui\":{\"resourceUri\":\"@URI@\"},\"com.google.antigravity/ui\":{\"entrypoints\":[{\"type\":\"aux_pane\",\"title\":\"Auto Resume\"},{\"type\":\"global\",\"title\":\"Auto Resume\"}]}}";
            panel_result_meta PANEL_RESULT_META = "null";
            panel_resource_meta PANEL_RESOURCE_META = "null";
            // Antigravity ends what its plugins start, so the tool server starts the watcher outside that tree.
            mcp_apart MCP_APART = "yes";
            mcp_end_key MCP_END_KEY = "ends_with_antigravity";
            mcp_summary_only MCP_SUMMARY_ONLY = "yes";
        }
    };
    // The published row is the Python program's file. The core starts its own.
    (($($rows:tt)*) (launcher $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* launcher $name = "antigravity-auto-resume.exe";) $($rest)* }
    };
    (($($rows:tt)*) (setup_stem $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* setup_stem $name = "antigravity-auto-resume-setup";) $($rest)* }
    };
    (($($rows:tt)*) (setup_prefix $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* setup_prefix $name = "\\antigravity-auto-resume-";) $($rest)* }
    };
    (($($rows:tt)*) (home_locks $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* home_locks $name = "{local}\\antigravity-auto-resume\\homes";) $($rest)* }
    };
    (($($rows:tt)*) (stop_uri $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* stop_uri $name = "{SCHEME}:power-stop?n={}";) $($rest)* }
    };
    (($($rows:tt)*) (open_uri $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* open_uri $name = "{SCHEME}:open?page={}";) $($rest)* }
    };
    (($($rows:tt)*) (backup $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* backup $name = "state.v{version}-backup-{}.sqlite";) $($rest)* }
    };
    (($($rows:tt)*) (diagnostic_name $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* diagnostic_name $name = "antigravity-auto-resume-diagnostics-{stamp}{second:02}.json";) $($rest)* }
    };
    (($($rows:tt)*) (panel_day $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* panel_day $name = "<script>window.__ANTIGRAVITY_AUTO_RESUME_DAY__={};</script>";) $($rest)* }
    };
    (($($rows:tt)*) (app_compat_path $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* app_compat_path $name = "advanced/compat/antigravity_compat_advanced.json";) $($rest)* }
    };
    (($($rows:tt)*) (build_manifest $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* build_manifest $name = "../../../../../../plugin/plugin.json";) $($rest)* }
    };
    (($($rows:tt)*) (identity_lock $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* identity_lock $name = "{root}\\id-{identity}.lock";) $($rest)* }
    };
    (($($rows:tt)*) (close_event $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* close_event $name = "Local\\AntigravityAutoResume.CloseForUpdate.{}";) $($rest)* }
    };
    (($($rows:tt)*) (open_page $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* open_page $name = "{SCHEME}:open?page={page}";) $($rest)* }
    };
    (($($rows:tt)*) (export_name $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* export_name $name = "antigravity-auto-resume-diagnostics-{}.json";) $($rest)* }
    };
    (($($rows:tt)*) (panel_locale $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* panel_locale $name = "<script>window.__ANTIGRAVITY_AUTO_RESUME_LOCALE__={};window.__ANTIGRAVITY_AUTO_RESUME_CATALOGS__={};window.__ANTIGRAVITY_AUTO_RESUME_RTL__={};window.__ANTIGRAVITY_AUTO_RESUME_SWEEP__={};</script>";) $($rest)* }
    };
    (($($rows:tt)*) (cancel_uri $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* cancel_uri $name = "{SCHEME}:cancel?i={}";) $($rest)* }
    };
    (($($rows:tt)*) (tray_class $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* tray_class $name = "AntigravityAutoResumeTray-{}-{}";) $($rest)* }
    };
    (($($rows:tt)*) (panel_strings $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* panel_strings $name = "<script>window.__ANTIGRAVITY_AUTO_RESUME_STRINGS__={};</script>";) $($rest)* }
    };
    (($($rows:tt)*) (hook $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* hook $name = "antigravity-auto-resume-hook.exe";) $($rest)* }
    };
    (($($rows:tt)*) (build_icon $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* build_icon $name = "../../../../../../assets/antigravity-auto-resume.ico";) $($rest)* }
    };
    (($($rows:tt)*) (lock_path $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* lock_path $name = "{root}\\{}.lock";) $($rest)* }
    };
    (($($rows:tt)*) (panel_data $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* panel_data $name = "<script>window.__ANTIGRAVITY_AUTO_RESUME__={};</script>";) $($rest)* }
    };
    (($($rows:tt)*) (hook_stem $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* hook_stem $name = "antigravity-auto-resume-hook";) $($rest)* }
    };
    (($($rows:tt)*) (setup_temp $name:ident = $_old:literal;) $($rest:tt)*) => {
        adapt! { ($($rows)* setup_temp $name = "AntigravityAutoResume-Setup-{token}";) $($rest)* }
    };
    // Forward runs of unchanged names together to stay below the macro recursion limit.
    (($($rows:tt)*) (name $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* name $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (app $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* app $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (aumid $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* aumid $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (installing $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* installing $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (control $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* control $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (mcp_path $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* mcp_path $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (report_format $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* report_format $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (measure_format $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* measure_format $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (status $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* status $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (settings_file $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* settings_file $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (desktop_exe $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* desktop_exe $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (env_lang $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* env_lang $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (env_arg $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* env_arg $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (env_codex_ar_still_host $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* env_codex_ar_still_host $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (tool_get_status $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* tool_get_status $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (tool_reset_recovery_budget $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* tool_reset_recovery_budget $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (tool_get_recovery_timeline $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* tool_get_recovery_timeline $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (state_dir $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* state_dir $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (db_restoring $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* db_restoring $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (open_flag $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* open_flag $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (split_chains_prefix $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* split_chains_prefix $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (client_label $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* client_label $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (payload_manifest $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* payload_manifest $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) (reg_quiet_uninstall_string $($a:tt)*) ($($b:tt)*) ($($c:tt)*) ($($d:tt)*) ($($e:tt)*) ($($f:tt)*) ($($g:tt)*) ($($h:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* reg_quiet_uninstall_string $($a)* $($b)* $($c)* $($d)* $($e)* $($f)* $($g)* $($h)*) $($rest)* }
    };
    (($($rows:tt)*) ($($one:tt)*) $($rest:tt)*) => {
        adapt! { ($($rows)* $($one)*) $($rest)* }
    };
}

include!("../crates/product-names/src/antigravity.rs");
