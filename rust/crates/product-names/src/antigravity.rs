// Published product names. See tests/data/sources.tsv for the defining expressions.
product! {
    @port 47625;
    // Published names and Windows registration
    name NAME = "Antigravity Auto Resume";
    slug SLUG = "antigravity-auto-resume";
    windows WINDOWS = "AntigravityAutoResume";
    publisher PUBLISHER = "songyb111-gachon";
    repo REPO = "songyb111-gachon/antigravity-auto-resume-windows";
    project PROJECT = "https://github.com/songyb111-gachon/antigravity-auto-resume-windows";
    guide GUIDE = "https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/GUIDE.md";
    display_settings DISPLAY_SETTINGS = "Antigravity Auto Resume Settings";
    app APP = "Antigravity";
    vendor VENDOR = "Google";
    // default_home
    app_home APP_HOME = ".gemini\\antigravity";
    app_exe APP_EXE = "agy.exe";
    // The published notification reader still recognises Codex thread links.
    chat_prefix CHAT_PREFIX = "codex://threads/";
    chat_link CHAT_LINK = "antigravity-auto-resume:chat?thread=";
    scheme_label SCHEME_LABEL = "URL:Antigravity Auto Resume";
    protocol_key PROTOCOL_KEY = "Software\\Classes\\antigravity-auto-resume";
    command_key COMMAND_KEY = "Software\\Classes\\antigravity-auto-resume\\shell\\open\\command";
    aumid AUMID = "AntigravityAutoResume.Watcher";
    aumid_key AUMID_KEY = "Software\\Classes\\AppUserModelId\\AntigravityAutoResume.Watcher";
    settings_aumid SETTINGS_AUMID = "AntigravityAutoResume.Settings";
    shortcut SHORTCUT = "Antigravity Auto Resume.lnk";
    policy_path POLICY_PATH = "Software\\Policies\\AntigravityAutoResume";
    policy_flag POLICY_FLAG = "DisableAutoResume";
    install_root INSTALL_ROOT = ".antigravity-auto-resume";
    // Join-Path
    journal JOURNAL = ".antigravity-auto-resume-install-journal.json";
    installing INSTALLING = ".antigravity-auto-resume-installing";
    removing REMOVING = ".antigravity-auto-resume-removing";
    marker MARKER = "[antigravity-auto-resume:";
    client_namespace CLIENT_NAMESPACE = "urn:antigravity-auto-resume:continuation-client-id";
    dpapi DPAPI = "antigravity-auto-resume/account_auto_switch/1";
    user_agent USER_AGENT = "antigravity-auto-resume-advanced-courier";
    // Kernel objects and window classes
    install_mutex INSTALL_MUTEX = "Local\\AntigravityAutoResume.Install";
    // Mutex.__init__
    mutex MUTEX = "Local\\antigravity-auto-resume-";
    // StopEvent.__init__
    stop STOP = "Local\\antigravity-auto-resume-stop-";
    // WakeEvent.__init__
    wake WAKE = "Local\\antigravity-auto-resume-wake-";
    // DemoEvent.__init__
    demo DEMO = "Local\\antigravity-auto-resume-demo-";
    // App.__init__
    home_locks HOME_LOCKS = "antigravity-auto-resume";
    // Get-UpdateEventName
    close_event CLOSE_EVENT = "Local\\AntigravityAutoResume.CloseForUpdate.";
    // _create
    tray_class TRAY_CLASS = "AntigravityAutoResumeTray-%d-%d";
    // Advanced IPC names the external Codex endpoint.
    pipe PIPE = "\\\\.\\pipe\\codex-ipc";
    // Programs and plugin
    icon ICON = "antigravity-auto-resume.ico";
    settings SETTINGS = "AntigravityAutoResumeSettings.exe";
    launcher LAUNCHER = "watcher-launcher.py";
    mcp MCP = "antigravity-auto-resume-mcp";
    // Advanced searches its existing plugin copies for this executable.
    hook HOOK = "codex-auto-resume-hook.exe";
    control CONTROL = "antigravity-auto-resume-control";
    manifest MANIFEST = "plugin\\plugin.json";
    manifest_path MANIFEST_PATH = "plugin/plugin.json";
    plugin_dir PLUGIN_DIR = "plugin";
    package PACKAGE = "antigravity_auto_resume";
    advanced_package ADVANCED_PACKAGE = "antigravity_auto_resume_advanced";
    entry ENTRY = "auto_resume.py";
    // Files and ownership
    owner_marker OWNER_MARKER = ".owned-by-antigravity-auto-resume";
    owner_text OWNER_TEXT = "Created by antigravity-auto-resume. Deleting this file makes `uninstall` skip this directory.\n";
    // Path.write_text (Windows text mode)
    owner_disk OWNER_DISK = "Created by antigravity-auto-resume. Deleting this file makes `uninstall` skip this directory.\r\n";
    log LOG = "auto-resume.log";
    start_log START_LOG = "antigravity-start.log";
    compat_data COMPAT_DATA = "antigravity_compat.json";
    mcp_uri MCP_URI = "ui://antigravity-auto-resume/settings";
    setup_log SETUP_LOG = "AntigravityAutoResume-Setup.log";
    // Folder.Fresh
    setup_temp SETUP_TEMP = "AntigravityAutoResume-Setup-";
    uninstall_temp UNINSTALL_TEMP = "AntigravityAutoResume-Uninstall-";
    // default_name
    diagnostic_name DIAGNOSTIC_NAME = "antigravity-auto-resume-diagnostics-%s.json";
    // ExportDiagnostics
    export_name EXPORT_NAME = "antigravity-auto-resume-diagnostics-";
    setup_stem SETUP_STEM = "AntigravityAutoResume-Setup-v";
    settings_stem SETTINGS_STEM = "AntigravityAutoResumeSettings";
    // Preserve the basename of the Advanced hook.
    hook_stem HOOK_STEM = "codex-auto-resume-hook";
    mcp_path MCP_PATH = "app/mcp/antigravity-auto-resume-mcp.exe";
    app_signature APP_SIGNATURE = "Google LLC";
    // Published formats
    power_format POWER_FORMAT = "antigravity-auto-resume/power-action/1";
    status_format STATUS_FORMAT = "antigravity-auto-resume/status/1";
    check_format CHECK_FORMAT = "antigravity-auto-resume/selfcheck/1";
    compat_prefix COMPAT_PREFIX = "antigravity-auto-resume-desktop-compat/";
    compat_format COMPAT_FORMAT = "antigravity-auto-resume-desktop-compat/1";
    // The Advanced compatibility reader expects this published spelling.
    cache_format CACHE_FORMAT = "codex-auto-resume-compat-cache/1";
    // The Advanced compatibility reader expects this published spelling.
    report_format REPORT_FORMAT = "codex-auto-resume-compat-report/1";
    diag_format DIAG_FORMAT = "antigravity-auto-resume-diagnostics/1";
    own_format OWN_FORMAT = "antigravity-auto-resume-own-report/1";
    reported_format REPORTED_FORMAT = "antigravity-auto-resume-reported/1";
    autocheck_format AUTOCHECK_FORMAT = "antigravity-auto-resume-autocheck/1";
    proof_format PROOF_FORMAT = "antigravity-auto-resume-compat-evidence/1";
    tasks_format TASKS_FORMAT = "antigravity-auto-resume/power-tasks/1";
    // The Advanced compatibility reader expects this published spelling.
    advanced_format ADVANCED_FORMAT = "codex-auto-resume-compat-advanced/1";
    measure_format MEASURE_FORMAT = "antigravity-auto-resume-measurement/1";
    fleet_format FLEET_FORMAT = "antigravity-auto-resume/fleet/1";
    seen_format SEEN_FORMAT = "antigravity-auto-resume/fleet-seen/1";
    // State and logs
    errors ERRORS = "errors.log";
    config_path CONFIG_PATH = "config/settings.json";
    cache CACHE = "compat-cache.json";
    reported REPORTED = "reported.json";
    compatibility COMPATIBILITY = "compatibility.json";
    runtime RUNTIME = "runtime.json";
    unsupervised UNSUPERVISED = "unsupervised.txt";
    launcher_log LAUNCHER_LOG = "launcher.log";
    database DATABASE = "state.sqlite";
    // _forensic_copy
    backup BACKUP = "state.v%d-backup-%s.sqlite";
    status STATUS = "status.json";
    uninstall_root UNINSTALL_ROOT = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
    run_key RUN_KEY = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    sign_in_left SIGN_IN_LEFT = "sign-in-left.txt";
    edition_left EDITION_LEFT = "edition-left.txt";
    mcp_config MCP_CONFIG = "app/.mcp.json";
    chosen CHOSEN = "chosen.json";
    once ONCE = "once-words.json";
    settings_file SETTINGS_FILE = "settings.json";
    failure_seen FAILURE_SEEN = "failure-seen.json";
    self_check SELF_CHECK = "selfcheck.json";
    split_chains SPLIT_CHAINS = "split-chains.json";
    power_action POWER_ACTION = "power-action.json";
    compat_adv COMPAT_ADV = "compat-advanced.json";
    compat_download COMPAT_DOWNLOAD = "compat-advanced.download.json";
    strings_cache STRINGS_CACHE = "strings-cache.json";
    desktop_exe DESKTOP_EXE = "Antigravity.exe";
    plugin_file PLUGIN_FILE = "plugin.json";
    advanced_db ADVANCED_DB = "advanced.sqlite";
    hooks HOOKS = "hooks.json";
    power_tasks POWER_TASKS = "power-tasks.json";
    autocheck AUTOCHECK = "autocheck.json";
    fleet_seen FLEET_SEEN = "fleet-seen.json";
    notes NOTES = "notes.jsonl";
    // Environment
    env_lang ENV_LANG = "ANTIGRAVITY_AUTO_RESUME_LANG";
    env_codex_home ENV_CODEX_HOME = "ANTIGRAVITY_HOME";
    env_relaunched ENV_RELAUNCHED = "ANTIGRAVITY_AUTO_RESUME_RELAUNCHED";
    env_after_stop ENV_AFTER_STOP = "ANTIGRAVITY_AUTO_RESUME_AFTER_STOP";
    env_codex_ar_render_plan ENV_CODEX_AR_RENDER_PLAN = "ANTIGRAVITY_AR_RENDER_PLAN";
    env_codex_ar_still_ready ENV_CODEX_AR_STILL_READY = "ANTIGRAVITY_AR_STILL_READY";
    env_keep_entry ENV_KEEP_ENTRY = "ANTIGRAVITY_AUTO_RESUME_KEEP_ENTRY";
    env_car_no_power_action ENV_CAR_NO_POWER_ACTION = "ANTIGRAVITY_AR_NO_POWER_ACTION";
    env_arg ENV_ARG = "ANTIGRAVITY_AUTO_RESUME_ARG_";
    env_desktop ENV_DESKTOP = "ANTIGRAVITY_AUTO_RESUME_DESKTOP";
    env_plugin_home ENV_PLUGIN_HOME = "ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME";
    env_setup_sign_in_answered ENV_SETUP_SIGN_IN_ANSWERED = "ANTIGRAVITY_AUTO_RESUME_SETUP_SIGN_IN_ANSWERED";
    env_progress_lines ENV_PROGRESS_LINES = "ANTIGRAVITY_AUTO_RESUME_PROGRESS_LINES";
    env_codex_ar_uninstall_pid ENV_CODEX_AR_UNINSTALL_PID = "ANTIGRAVITY_AR_UNINSTALL_PID";
    env_codex_ar_uninstall_folder ENV_CODEX_AR_UNINSTALL_FOLDER = "ANTIGRAVITY_AR_UNINSTALL_FOLDER";
    env_updating_dashboard ENV_UPDATING_DASHBOARD = "ANTIGRAVITY_AUTO_RESUME_UPDATING_DASHBOARD";
    env_codex_ar_still_host ENV_CODEX_AR_STILL_HOST = "ANTIGRAVITY_AR_STILL_HOST";
    env_home ENV_HOME = "ANTIGRAVITY_AUTO_RESUME_HOME";
    env_codex_exe ENV_CODEX_EXE = "ANTIGRAVITY_AUTO_RESUME_AGY_EXE";
    env_setup_will_look_again ENV_SETUP_WILL_LOOK_AGAIN = "ANTIGRAVITY_AUTO_RESUME_SETUP_WILL_LOOK_AGAIN";
    env_setup_says_left_stopped ENV_SETUP_SAYS_LEFT_STOPPED = "ANTIGRAVITY_AUTO_RESUME_SETUP_SAYS_LEFT_STOPPED";
    env_setup_says_started_again ENV_SETUP_SAYS_STARTED_AGAIN = "ANTIGRAVITY_AUTO_RESUME_SETUP_SAYS_STARTED_AGAIN";
    env_setup_english ENV_SETUP_ENGLISH = "ANTIGRAVITY_AUTO_RESUME_SETUP_ENGLISH";
    // MCP tools
    tool_open_settings TOOL_OPEN_SETTINGS = "open_settings";
    tool_get_status TOOL_GET_STATUS = "get_status";
    tool_list_pending TOOL_LIST_PENDING = "list_pending";
    tool_update_settings TOOL_UPDATE_SETTINGS = "update_settings";
    tool_restore_default_settings TOOL_RESTORE_DEFAULT_SETTINGS = "restore_default_settings";
    tool_pause_auto_recovery TOOL_PAUSE_AUTO_RECOVERY = "pause_auto_recovery";
    tool_turn_off_power_action TOOL_TURN_OFF_POWER_ACTION = "turn_off_power_action";
    tool_resume_auto_recovery TOOL_RESUME_AUTO_RECOVERY = "resume_auto_recovery";
    tool_cancel_recovery TOOL_CANCEL_RECOVERY = "cancel_recovery";
    tool_reset_recovery_budget TOOL_RESET_RECOVERY_BUDGET = "reset_recovery_budget";
    tool_start_watcher TOOL_START_WATCHER = "start_watcher";
    tool_retry_now TOOL_RETRY_NOW = "retry_now";
    tool_postpone_recovery TOOL_POSTPONE_RECOVERY = "postpone_recovery";
    tool_release_hold TOOL_RELEASE_HOLD = "release_hold";
    tool_disable_conversation_recovery TOOL_DISABLE_CONVERSATION_RECOVERY = "disable_conversation_recovery";
    tool_enable_conversation_recovery TOOL_ENABLE_CONVERSATION_RECOVERY = "enable_conversation_recovery";
    tool_get_recovery_statistics TOOL_GET_RECOVERY_STATISTICS = "get_recovery_statistics";
    tool_get_recovery_timeline TOOL_GET_RECOVERY_TIMELINE = "get_recovery_timeline";
    tool_clear_recovery_history TOOL_CLEAR_RECOVERY_HISTORY = "clear_recovery_history";
    tool_preview_recovery_message TOOL_PREVIEW_RECOVERY_MESSAGE = "preview_recovery_message";
    // Advanced edition and application
    credential_prefix CREDENTIAL_PREFIX = "AntigravityAutoResume/advanced/";
    // The retained Advanced status feed polls this address.
    status_api STATUS_API = "https://status.openai.com/api/v2/summary.json";
    autocheck_agent AUTOCHECK_AGENT = "antigravity-auto-resume-autocheck";
    usage_metric USAGE_METRIC = "antigravity_auto_resume_recovery_on";
    running_metric RUNNING_METRIC = "antigravity_auto_resume_watcher_running";
    pending_metric PENDING_METRIC = "antigravity_auto_resume_pending";
    pending_state_metric PENDING_STATE_METRIC = "antigravity_auto_resume_pending_state";
    next_metric NEXT_METRIC = "antigravity_auto_resume_next_check_seconds";
    written_metric WRITTEN_METRIC = "antigravity_auto_resume_written_seconds";
    // Version resources
    mcp_title MCP_TITLE = "Antigravity Auto Resume MCP launcher";
    settings_title SETTINGS_TITLE = "Antigravity Auto Resume settings (Standard edition)";
    advanced_settings_title ADVANCED_SETTINGS_TITLE = "Antigravity Auto Resume settings (Advanced edition)";
    // HomeLock.__init__
    lock_path LOCK_PATH = ".lock";
    // HomeLock.__enter__
    identity_lock IDENTITY_LOCK = "id-%s.lock";
    // Paths, file readers and URI builders
    state_dir STATE_DIR = "config";
    logs_dir LOGS_DIR = "logs";
    accounts_dir ACCOUNTS_DIR = "accounts";
    advanced_dir ADVANCED_DIR = "advanced";
    app_dir APP_DIR = "app";
    db_journal DB_JOURNAL = "state.sqlite-journal";
    db_wal DB_WAL = "state.sqlite-wal";
    db_shm DB_SHM = "state.sqlite-shm";
    db_restoring DB_RESTORING = "state.sqlite.restoring";
    aside ASIDE = "settings.unreadable-";
    unsaved UNSAVED = "update-unsaved-";
    reopen REOPEN = "reopen-after-update-";
    reopen_stem REOPEN_STEM = "reopen-after-update";
    unsaved_stem UNSAVED_STEM = "update-unsaved";
    stop_tag STOP_TAG = "::stop::";
    wake_tag WAKE_TAG = "::wake::";
    demo_tag DEMO_TAG = "::demo::";
    // cancel_uri
    cancel_uri CANCEL_URI = "%s:cancel?i=%s";
    // open_uri
    open_uri OPEN_URI = "%s:open?page=%s";
    // open_uri
    open_page OPEN_PAGE = "%s:open?page=%s";
    // power_stop_uri
    stop_uri STOP_URI = "%s:power-stop?n=%s";
    open_flag OPEN_FLAG = "c";
    app_bin APP_BIN = "bin";
    settings_file_prefix SETTINGS_FILE_PREFIX = "settings.";
    compatibility_prefix COMPATIBILITY_PREFIX = "compatibility.";
    cache_prefix CACHE_PREFIX = "compat-cache.";
    failure_seen_prefix FAILURE_SEEN_PREFIX = "failure-seen.";
    status_prefix STATUS_PREFIX = "status.";
    power_action_prefix POWER_ACTION_PREFIX = "power-action.";
    split_chains_prefix SPLIT_CHAINS_PREFIX = "split-chains.";
    once_prefix ONCE_PREFIX = "once-words.";
    edition_left_prefix EDITION_LEFT_PREFIX = "edition-left.";
    self_check_prefix SELF_CHECK_PREFIX = "selfcheck.";
    strings_cache_prefix STRINGS_CACHE_PREFIX = "strings-cache.";
    power_tasks_prefix POWER_TASKS_PREFIX = "power-tasks.";
    fleet_seen_prefix FLEET_SEEN_PREFIX = "fleet-seen.";
    settings_title_mcp SETTINGS_TITLE_MCP = "Antigravity Auto Resume settings";
    client_label CLIENT_LABEL = "Antigravity Auto Resume - this PC";
    // Release inputs
    download DOWNLOAD = "https://github.com/songyb111-gachon/antigravity-auto-resume-windows/releases/download/v{version}/";
    latest LATEST = "https://github.com/songyb111-gachon/antigravity-auto-resume-windows/releases/latest";
    releases RELEASES = "https://api.github.com/repos/songyb111-gachon/antigravity-auto-resume-windows/releases?per_page=10";
    release_pages RELEASE_PAGES = "https://api.github.com/repos/songyb111-gachon/antigravity-auto-resume-windows/releases?per_page=30&page={page}";
    archive ARCHIVE = "AntigravityAutoResume-v{version}-win-x64.zip";
    advanced_archive ADVANCED_ARCHIVE = "AntigravityAutoResume-Advanced-v{version}-win-x64.zip";
    compat_url COMPAT_URL = "https://raw.githubusercontent.com/songyb111-gachon/antigravity-auto-resume-windows/main/src/antigravity_auto_resume/data/antigravity_compat.json";
    pick_record PICK_RECORD = ".antigravity-auto-resume-pick.json";
    pick_uninstaller PICK_UNINSTALLER = ".antigravity-auto-resume-pick-uninstaller.ps1";
    // Build and bridge
    build_manifest BUILD_MANIFEST = "plugin/plugin.json";
    build_icon BUILD_ICON = "assets/antigravity-auto-resume.ico";
    setup_prefix SETUP_PREFIX = "antigravity-auto-resume-";
    panel_strings PANEL_STRINGS = "<script>window.__ANTIGRAVITY_AUTO_RESUME_STRINGS__=%s;</script>";
    // settings_page
    panel_locale PANEL_LOCALE = "<script>window.__ANTIGRAVITY_AUTO_RESUME_LOCALE__=%s;window.__ANTIGRAVITY_AUTO_RESUME_CATALOGS__=%s;window.__ANTIGRAVITY_AUTO_RESUME_RTL__=%s;window.__ANTIGRAVITY_AUTO_RESUME_SWEEP__=%s;</script>";
    panel_day PANEL_DAY = "<script>window.__ANTIGRAVITY_AUTO_RESUME_DAY__=%s;</script>";
    panel_data PANEL_DATA = "<script>window.__ANTIGRAVITY_AUTO_RESUME__=%s;</script>";
    // The Advanced IPC initialization message uses this client id.
    client_type CLIENT_TYPE = "codex-auto-resume";
    retries RETRIES = "antigravity_auto_resume_retries";
    mcp_exe MCP_EXE = "antigravity-auto-resume-mcp.exe";
    // PE assembly identities, legacy exports and registry value names
    app_manifest_setup APP_MANIFEST_SETUP = "AntigravityAutoResume.Setup";
    short_name SHORT_NAME = "Auto Resume";
    // Advanced reads the published repository path.
    app_compat_path APP_COMPAT_PATH = "advanced/compat/codex_compat_advanced.json";
    payload_manifest PAYLOAD_MANIFEST = "payload/app/plugin/plugin.json";
    url_protocol URL_PROTOCOL = "URL Protocol";
    icon_uri ICON_URI = "IconUri";
    reg_display_name REG_DISPLAY_NAME = "DisplayName";
    reg_display_version REG_DISPLAY_VERSION = "DisplayVersion";
    reg_publisher REG_PUBLISHER = "Publisher";
    reg_install_location REG_INSTALL_LOCATION = "InstallLocation";
    reg_uninstall_string REG_UNINSTALL_STRING = "UninstallString";
    reg_quiet_uninstall_string REG_QUIET_UNINSTALL_STRING = "QuietUninstallString";
    reg_no_modify REG_NO_MODIFY = "NoModify";
    reg_no_repair REG_NO_REPAIR = "NoRepair";
    reg_display_icon REG_DISPLAY_ICON = "DisplayIcon";
    reg_force_observe_only REG_FORCE_OBSERVE_ONLY = "ForceObserveOnly";
    reg_disable_update_check REG_DISABLE_UPDATE_CHECK = "DisableUpdateCheck";
    reg_disable_status_file REG_DISABLE_STATUS_FILE = "DisableStatusFile";
    reg_max_recovery_attempts REG_MAX_RECOVERY_ATTEMPTS = "MaxRecoveryAttempts";
    reg_quiet_hours REG_QUIET_HOURS = "QuietHours";
    reg_disable_power_action REG_DISABLE_POWER_ACTION = "DisablePowerAction";
}
