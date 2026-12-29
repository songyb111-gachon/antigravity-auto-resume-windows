relay_and_cli! {
    // Desktop, installer and plugin identities
    language_server LANGUAGE_SERVER = "language_server.exe";
    advanced_uninstall ADVANCED_UNINSTALL = "AntigravityAutoResumeAdvanced";
    // Advanced still checks the old marketplace cache layout.
    hook_marketplace HOOK_MARKETPLACE = "antigravity-auto-resume-windows";
    // Existing settings retain the old executable override key.
    exe_setting EXE_SETTING = "codex_exe";
    settings_lower SETTINGS_LOWER = "antigravityautoresumesettings.exe";
    runtime_dir RUNTIME_DIR = "runtime";
    plugin_manifest PLUGIN_MANIFEST = "antigravity-plugin/plugin.json";
    scheme_template SCHEME_TEMPLATE = "Software\\Classes\\%s";
    aumid_template AUMID_TEMPLATE = "Software\\Classes\\AppUserModelId\\%s";
    // The retained Advanced discovery reader checks this override.
    legacy_env LEGACY_ENV = "CODEX_HOME";
    // The retained Advanced discovery reader looks for this file.
    legacy_exe LEGACY_EXE = "codex.exe";
    advanced_identity ADVANCED_IDENTITY = "AntigravityAutoResume.Advanced";
    plugin_schema PLUGIN_SCHEMA = "https://antigravity.google/schemas/v1/plugin.json";
    desktop_flag DESKTOP_FLAG = "--antigravity-home";
    agy_flag AGY_FLAG = "--agy-exe";
    cli_conversation CLI_CONVERSATION = "--conversation";
    cli_stream CLI_STREAM = "stream-json";
    cli_credit CLI_CREDIT = "useG1Credits";
    cli_permission CLI_PERMISSION = "toolPermission";
    cli_review CLI_REVIEW = "request-review";
    relay_target RELAY_TARGET = "target_home_key";
    relay_identity RELAY_IDENTITY = "relay_identity";
    relay_part RELAY_PART = ".part";
    home_parent HOME_PARENT = ".gemini";
    home_lock_dir HOME_LOCK_DIR = "homes";
    mutex_tag MUTEX_TAG = "\0";
    relay_env_prefix RELAY_ENV_PREFIX = "ANTIGRAVITY_AUTO_RESUME_RELAY_";
    uninstall_script UNINSTALL_SCRIPT = "uninstall\\install.ps1";
    advanced_setup_stem ADVANCED_SETUP_STEM = "AntigravityAutoResume-Advanced-Setup-v";
    settings_assembly SETTINGS_ASSEMBLY = "AntigravityAutoResume.Settings";
    plugin_keyword PLUGIN_KEYWORD = "antigravity auto resume";
    privacy PRIVACY = "https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/PRIVACY.md";
    terms TERMS = "https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/LICENSE";
    changelog CHANGELOG = "https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/CHANGELOG.md";
    // Registrations and inherited settings
    scheme SCHEME = "antigravity-auto-resume";
    uninstall UNINSTALL = "AntigravityAutoResume";
    plugin PLUGIN = "antigravity-auto-resume";
    server SERVER = "antigravity-auto-resume";
    relay_server RELAY_SERVER = "resume";
    server_command SERVER_COMMAND = "./mcp/antigravity-auto-resume-mcp.exe";
    // Existing settings store additional homes under this key.
    home_field HOME_FIELD = "codex_homes";
    // Existing Advanced settings store this option by id.
    start_setting START_SETTING = "start_with_codex";
    // The path guard rejects this foreign installation.
    legacy_root LEGACY_ROOT = ".codex-auto-resume";
    // The path guard rejects this foreign profile.
    legacy_home LEGACY_HOME = ".codex";
    // The Advanced compatibility reader expects this published spelling.
    legacy_measurement LEGACY_MEASUREMENT = "codex-auto-resume-measurement/1";
    // The Advanced compatibility reader expects this published spelling.
    legacy_data LEGACY_DATA = "codex_compat.json";
    // The Advanced compatibility reader expects this published spelling.
    legacy_prefix LEGACY_PREFIX = "codex-auto-resume-compat/";
    // The Advanced compatibility reader expects this published spelling.
    legacy_format LEGACY_FORMAT = "codex-auto-resume-compat/1";
    // Desktop, CLI and sidecar storage
    desktop_dir DESKTOP_DIR = "antigravity";
    // record_home_key
    desktop_key DESKTOP_KEY = "antigravity-desktop\0";
    // home_key
    cli_key CLI_KEY = "antigravity-cli\0";
    cli_dir CLI_DIR = "antigravity-cli";
    cli_settings CLI_SETTINGS = "cli-run-settings.json";
    agy_dir AGY_DIR = "agy";
    summaries SUMMARIES = "conversation_summaries.db";
    conversation_dir CONVERSATION_DIR = "conversations";
    // conversation_db
    conversation_db CONVERSATION_DB = "{conversation_id}.db";
    presence PRESENCE = "presence";
    // presence_lock
    presence_lock PRESENCE_LOCK = "{conversation_id}.lock";
    brain BRAIN = "brain";
    generated GENERATED = ".system_generated";
    transcript TRANSCRIPT = "transcript.jsonl";
    transcript_full TRANSCRIPT_FULL = "transcript_full.jsonl";
    agentapi AGENTAPI = "agentapi.bat";
    plugins_dir PLUGINS_DIR = "plugins";
    // render_plugin_commands
    sidecar SIDECAR = "sidecars/relay/sidecar.json";
    sidecar_name SIDECAR_NAME = "Auto Resume relay";
    sidecar_entry SIDECAR_ENTRY = "run_relay.py";
    stop_entry STOP_ENTRY = "on_stop.py";
    mcp_entry MCP_ENTRY = "run_mcp.py";
    plugin_config PLUGIN_CONFIG = "mcp_config.json";
    // Relay protocol and quotas
    // relay_root
    relay_dir RELAY_DIR = "relay";
    relay_request RELAY_REQUEST = "antigravity-auto-resume-relay-request-v2";
    relay_result RELAY_RESULT = "antigravity-auto-resume-relay-result-v2";
    relay_heartbeat RELAY_HEARTBEAT = "antigravity-auto-resume-relay-heartbeat-v2";
    relay_seen_format RELAY_SEEN_FORMAT = "antigravity-auto-resume/relay-seen/1";
    relay_seen RELAY_SEEN = "relay-seen.json";
    relay_seen_prefix RELAY_SEEN_PREFIX = "relay-seen.";
    desktop_compat DESKTOP_COMPAT = "desktop-compat.json";
    desktop_compat_prefix DESKTOP_COMPAT_PREFIX = "desktop-compat.";
    heartbeat HEARTBEAT = "heartbeat.json";
    relay_stop RELAY_STOP = "stop.json";
    relay_log RELAY_LOG = "relay.jsonl";
    requests REQUESTS = "requests";
    claims CLAIMS = "claims";
    results RESULTS = "results";
    // request_send
    request_file REQUEST_FILE = "{request_id}.json";
    pool_gemini POOL_GEMINI = "gemini";
    pool_claude_gpt POOL_CLAUDE_GPT = "claude_gpt";
    pool_unknown POOL_UNKNOWN = "unknown";
    bucket_gemini BUCKET_GEMINI = "gemini-";
    bucket_third_party BUCKET_THIRD_PARTY = "3p-";
    step_namespace STEP_NAMESPACE = "urn:antigravity-auto-resume:step-turn-id";
    // Window classes and installation files
    // create
    card_class CARD_CLASS = "AntigravityAutoResumeCard-%d-%d";
    // create
    menu_class MENU_CLASS = "AntigravityAutoResumeMenu-%d-%d";
    // create
    popup_class POPUP_CLASS = "AntigravityAutoResumePopup-%d-%d";
    // create
    tip_class TIP_CLASS = "AntigravityAutoResumeTip-%d-%d";
    capture_mutex CAPTURE_MUTEX = "Local\\AntigravityAutoResume.Capture";
    still_mutex STILL_MUTEX = "Local\\AntigravityAutoResume.Still.";
    render_mutex RENDER_MUTEX = "Local\\AntigravityAutoResume.Render";
    windows_mutex WINDOWS_MUTEX = "Local\\AntigravityAutoResume.Windows";
    journal_writing JOURNAL_WRITING = ".antigravity-auto-resume-install-journal.json.writing";
    installing_writing INSTALLING_WRITING = ".antigravity-auto-resume-installing.writing";
    pick_writing PICK_WRITING = ".antigravity-auto-resume-pick.json.writing";
    outside_temp OUTSIDE_TEMP = "AntigravityAutoResume-Outside-";
    setup_archive SETUP_ARCHIVE = "AntigravityAutoResume-Setup-v{version}.exe";
    advanced_setup_archive ADVANCED_SETUP_ARCHIVE = "AntigravityAutoResume-Advanced-Setup-v{version}.exe";
    advanced_skill ADVANCED_SKILL = "antigravity-auto-resume-advanced";
    passive PASSIVE = "antigravity-auto-resume-passive-stop";
    // Credential targets and report formats
    // target
    credential_api CREDENTIAL_API = "AntigravityAutoResume/advanced/local_api/token";
    // target
    credential_push CREDENTIAL_PUSH = "AntigravityAutoResume/advanced/push_notices/";
    handover_format HANDOVER_FORMAT = "antigravity-auto-resume/setup-handover/1";
    community_format COMMUNITY_FORMAT = "antigravity-auto-resume-compat-community/1";
    withdrawn_format WITHDRAWN_FORMAT = "antigravity-auto-resume-compat-withdrawn/1";
    live_format LIVE_FORMAT = "antigravity-auto-resume-live-acceptance/1";
    task_unreadable TASK_UNREADABLE = "antigravity-auto-resume:task:unreadable";
    layout_temp LAYOUT_TEMP = "antigravity-auto-resume-layout-audit-";
    render_temp RENDER_TEMP = "antigravity-auto-resume-render-";
    repo_name REPO_NAME = "antigravity-auto-resume-windows";
    // Panel globals and environment
    panel_aside PANEL_ASIDE = "window.__ANTIGRAVITY_AUTO_RESUME_ASIDE__";
    panel_catalogs PANEL_CATALOGS = "window.__ANTIGRAVITY_AUTO_RESUME_CATALOGS__";
    panel_rtl PANEL_RTL = "window.__ANTIGRAVITY_AUTO_RESUME_RTL__";
    panel_sweep PANEL_SWEEP = "window.__ANTIGRAVITY_AUTO_RESUME_SWEEP__";
    env_ar_edition ENV_AR_EDITION = "ANTIGRAVITY_AR_EDITION";
    env_ar_start_marks ENV_AR_START_MARKS = "ANTIGRAVITY_AR_START_MARKS";
    env_ar_still_clock ENV_AR_STILL_CLOCK = "ANTIGRAVITY_AR_STILL_CLOCK";
    env_ar_still_desktop ENV_AR_STILL_DESKTOP = "ANTIGRAVITY_AR_STILL_DESKTOP";
    env_ar_still_light ENV_AR_STILL_LIGHT = "ANTIGRAVITY_AR_STILL_LIGHT";
    env_ar_still_now ENV_AR_STILL_NOW = "ANTIGRAVITY_AR_STILL_NOW";
    env_ar_still_relay ENV_AR_STILL_RELAY = "ANTIGRAVITY_AR_STILL_RELAY";
    env_auto_resume_arg_args ENV_AUTO_RESUME_ARG_ARGS = "ANTIGRAVITY_AUTO_RESUME_ARG_ARGS";
    env_auto_resume_arg_aumid ENV_AUTO_RESUME_ARG_AUMID = "ANTIGRAVITY_AUTO_RESUME_ARG_AUMID";
    env_auto_resume_arg_desc ENV_AUTO_RESUME_ARG_DESC = "ANTIGRAVITY_AUTO_RESUME_ARG_DESC";
    env_auto_resume_arg_heartbeat_cmd ENV_AUTO_RESUME_ARG_HEARTBEAT_CMD = "ANTIGRAVITY_AUTO_RESUME_ARG_HEARTBEAT_CMD";
    env_auto_resume_arg_icon ENV_AUTO_RESUME_ARG_ICON = "ANTIGRAVITY_AUTO_RESUME_ARG_ICON";
    env_auto_resume_arg_lnk ENV_AUTO_RESUME_ARG_LNK = "ANTIGRAVITY_AUTO_RESUME_ARG_LNK";
    env_auto_resume_arg_root ENV_AUTO_RESUME_ARG_ROOT = "ANTIGRAVITY_AUTO_RESUME_ARG_ROOT";
    env_auto_resume_arg_silent ENV_AUTO_RESUME_ARG_SILENT = "ANTIGRAVITY_AUTO_RESUME_ARG_SILENT";
    env_auto_resume_arg_target ENV_AUTO_RESUME_ARG_TARGET = "ANTIGRAVITY_AUTO_RESUME_ARG_TARGET";
    env_auto_resume_arg_workdir ENV_AUTO_RESUME_ARG_WORKDIR = "ANTIGRAVITY_AUTO_RESUME_ARG_WORKDIR";
    env_auto_resume_arg_xml ENV_AUTO_RESUME_ARG_XML = "ANTIGRAVITY_AUTO_RESUME_ARG_XML";
    env_auto_resume_outside ENV_AUTO_RESUME_OUTSIDE = "ANTIGRAVITY_AUTO_RESUME_OUTSIDE";
    env_auto_resume_relay_edition ENV_AUTO_RESUME_RELAY_EDITION = "ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION";
    env_auto_resume_relay_home ENV_AUTO_RESUME_RELAY_HOME = "ANTIGRAVITY_AUTO_RESUME_RELAY_HOME";
    // key_name
    uninstall_suffix UNINSTALL_SUFFIX = "edition.capitalize()";
    owner_writer OWNER_WRITER = "OWNER_TEXT";
    cli_model CLI_MODEL = "--model";
    cli_timeout CLI_TIMEOUT = "--print-timeout";
    cli_settings_flag CLI_SETTINGS_FLAG = "--settings";
    cli_input CLI_INPUT = "--input-format";
    cli_output CLI_OUTPUT = "--output-format";
    // Build inputs and packaged paths
    env_stem ENV_STEM = "ANTIGRAVITY_AUTO_RESUME";
    outside_assignment OUTSIDE_ASSIGNMENT = "ANTIGRAVITY_AUTO_RESUME_OUTSIDE=1";
    installer_render INSTALLER_RENDER = "AntigravityAutoResume.InstallerRender";
    smoke_isolation SMOKE_ISOLATION = "AntigravityAutoResumeSmokeIsolation";
    setup_namespace SETUP_NAMESPACE = "AntigravityAutoResumeSetup";
    install_namespace INSTALL_NAMESPACE = "AntigravityAutoResumeInstall";
    shell_namespace SHELL_NAMESPACE = "AntigravityAutoResumeShell";
    setup_caption SETUP_CAPTION = "Antigravity Auto Resume - setting up";
    advanced_caption ADVANCED_CAPTION = "Antigravity Auto Resume, advanced edition";
    compat_temp COMPAT_TEMP = "antigravity-auto-resume-compat-";
    cli_module CLI_MODULE = "antigravity_auto_resume.cli";
    control_module CONTROL_MODULE = "antigravity_auto_resume.controlcli";
    control_path CONTROL_PATH = "antigravity_auto_resume\\controlcli.py";
    courier_module COURIER_MODULE = "antigravity_auto_resume_advanced.courier";
    usage_module USAGE_MODULE = "antigravity_auto_resume_advanced.engine.usagestop";
    installed_init INSTALLED_INIT = "app/src/antigravity_auto_resume/__init__.py";
    windows_icon WINDOWS_ICON = "assets\\antigravity-auto-resume.ico";
    repository_files REPOSITORY_FILES = "https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/";
    payload_settings PAYLOAD_SETTINGS = "payload/AntigravityAutoResumeSettings.exe";
    payload_mcp PAYLOAD_MCP = "payload/app/mcp/antigravity-auto-resume-mcp.exe";
    payload_skill PAYLOAD_SKILL = "payload/app/skills/antigravity-auto-resume-advanced/";
    payload_edition PAYLOAD_EDITION = "payload/app/src/antigravity_auto_resume/edition.py";
    payload_locales PAYLOAD_LOCALES = "payload/app/src/antigravity_auto_resume/locales/";
    payload_server PAYLOAD_SERVER = "payload/app/src/antigravity_auto_resume/mcpserver.py";
    payload_advanced PAYLOAD_ADVANCED = "payload/app/src/antigravity_auto_resume_advanced/";
    advanced_skill_path ADVANCED_SKILL_PATH = "skills/antigravity-auto-resume-advanced/SKILL.md";
    skill_path SKILL_PATH = "skills/antigravity-auto-resume/SKILL.md";
    wire_path WIRE_PATH = "src/antigravity_auto_resume/control/wire.py";
    compat_path COMPAT_PATH = "src/antigravity_auto_resume/data/antigravity_compat.json";
    reported_path REPORTED_PATH = "src/antigravity_auto_resume/data/reported.json";
    panel_css PANEL_CSS = "src/antigravity_auto_resume/mcp/assets/panel.css";
    panel_js PANEL_JS = "src/antigravity_auto_resume/mcp/assets/panel.js";
    init_path INIT_PATH = "src\\antigravity_auto_resume\\__init__.py";
    catalog_script CATALOG_SCRIPT = "window.__ANTIGRAVITY_AUTO_RESUME_CATALOGS__=%s;";
    rtl_script RTL_SCRIPT = "window.__ANTIGRAVITY_AUTO_RESUME_RTL__=%s;";
    sweep_script SWEEP_SCRIPT = "window.__ANTIGRAVITY_AUTO_RESUME_SWEEP__=%s;</script>";
    // Names retained by Advanced readers
    // Existing schema names the legacy desktop state file.
    legacy_state LEGACY_STATE = ".codex-global-state.json";
    // The Advanced compatibility reader expects this published spelling.
    legacy_app_id LEGACY_APP_ID = "OpenAI.Codex_";
    // Retain the package publisher used to compose the legacy family.
    legacy_publisher LEGACY_PUBLISHER = "2p2nqsd0c76g0";
    // The Advanced pairing check compares this exact signer.
    legacy_signer LEGACY_SIGNER = "OpenAI OpCo, LLC";
    // Existing Advanced inventory matches the old desktop executable.
    legacy_desktop LEGACY_DESKTOP = "ChatGPT.exe";
    // The existing Advanced link handler reads this foreign registration.
    legacy_scheme LEGACY_SCHEME = "Software\\Classes\\codex";
    // The Advanced compatibility reader expects this published spelling.
    legacy_cli LEGACY_CLI = "codex-cli ";
    // Version resources and plugin substitutions
    settings_edition SETTINGS_EDITION = "Standard";
    settings_advanced_edition SETTINGS_ADVANCED_EDITION = "Advanced";
    settings_edition_suffix SETTINGS_EDITION_SUFFIX = " edition)";
    install_profile INSTALL_PROFILE = "%USERPROFILE%\\.antigravity-auto-resume";
    marker_regex MARKER_REGEX = "\\s*\\[antigravity-auto-resume:[0-9a-f]{16}\\]\\s*$";
    plugin_source PLUGIN_SOURCE = "@APP_SRC@";
    plugin_home_token PLUGIN_HOME_TOKEN = "@PRODUCT_HOME@";
    python_token PYTHON_TOKEN = "@PYTHONW@";
    mcp_token MCP_TOKEN = "@RUN_MCP@";
    exe_python EXE_PYTHON = "python.exe";
    exe_pythonw EXE_PYTHONW = "pythonw.exe";
    hook_stop HOOK_STOP = "Stop";
    sidecar_restart SIDECAR_RESTART = "on-failure";
    settings_title_prefix SETTINGS_TITLE_PREFIX = "Antigravity Auto Resume settings (";
    command_suffix COMMAND_SUFFIX = "\\shell\\open\\command";
    panel_locale_prefix PANEL_LOCALE_PREFIX = "<script>window.__ANTIGRAVITY_AUTO_RESUME_LOCALE__=%s;";
    // Credential components and other composed values
    api_capability API_CAPABILITY = "local_api";
    api_label API_LABEL = "token";
    push_capability PUSH_CAPABILITY = "push_notices";
    push_ntfy_url PUSH_NTFY_URL = "ntfy_url";
    push_webhook_url PUSH_WEBHOOK_URL = "webhook_url";
    push_webhook_token PUSH_WEBHOOK_TOKEN = "webhook_token";
    push_telegram_token PUSH_TELEGRAM_TOKEN = "telegram_token";
    push_telegram_chat PUSH_TELEGRAM_CHAT = "telegram_chat";
    push_smtp PUSH_SMTP = "smtp";
    // target
    credential_pattern CREDENTIAL_PATTERN = "TARGET_PREFIX + capability + \"/\" + name";
    export_stamp EXPORT_STAMP = "yyyyMMdd-HHmmss";
    app_data_dir APP_DATA_DIR = "app_data_dir";
    install_src INSTALL_SRC = "src";
    plugin_folder PLUGIN_FOLDER = "antigravity-auto-resume";
    server_name SERVER_NAME = "antigravity-auto-resume";
    push_chat_name PUSH_CHAT_NAME = "telegram_chat_name";
    // Advanced recognises this key when checking the old plugin cache.
    hook_copy HOOK_COPY = "codex_copy";
}
