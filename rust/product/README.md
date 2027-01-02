# Standard desktop integration

The application boundary comes from the nested workspace in `base/src/rust`.
One `Join` remembers the stops, proofs and usage subject for both engine interfaces.
Call `Standard::refresh` outside a look. During a look the gauge uses only the
latest cached reading and the desktop stops.

## Sending

The released relay writes a file and reads a result file. In the boundary
these are `Publish` and `Answering::reply`. Raw pipe writes, direct CLI
starts and hook replies have no counterpart here. There is no queue of
accepted messages to query or withdraw (transport.py:110-112).
A conversation that began in `agy` and was opened in the desktop since is
the desktop's too (source.py:965-970): its stop was read from the desktop's
own history. One that is only listed there has none, so nothing is found.
A request no relay took is withdrawn by our own marker, and the engine is
told that nothing was sent (relay.py: "withdrawn").

The 30 second expiry and 50 second wait come from relay.py:53-54,245-247
and transport.py:150-152. Python checks again under consent (transport.py:115-117)
and dates the request inside it. It bounds neither the age of a previous
look nor what is left of a request. Both bounds in `src/spec.rs` are ours and
tighter: an older look is made again, a request with less than half its life
is made again. Before a release the look-only program has to show on real
conversations that a look takes less than `look_age`, or nothing is sent.

What the core asks of a product before it sends is answered in
`crates/aar-product/src/rules.rs`, `step_identity` and
`safe_relay_cleanup`, each with the evidence beside it. Unanswered, most of
them mean that nothing is sent.

## Settings

The reference table here is `src/antigravity_auto_resume/settings.py`
(lines 130-293, 702-723). Its 71 keys are all present in the raw 75-row
table in `car-policy/src/settings/products.rs:150-345`. There are no
additional Python fields to register. The shared table adds
`allow_agent_created_threads`, `codex_homes`, `home_suggestions` and
`home_suggestions_dismissed`. The Antigravity selection omits all four.
It also renames the hidden `start_with_codex` to `start_with_app` (the
old name in a file is still read, and means the same), treats `codex_exe` as historical and leaves out both `recover_` and
`custom_message_` for `network_transient` and `stream_interrupted`.
Python retains those four hidden fields. The product table has no
extension point for new fields. The documented history reader is a
capability, not another settings row.

## Names

The core consumes literals, including format strings. The table imports
the published rows and adapts their placeholders. The marker, port, mutexes,
registry paths, folders and AppUserModelIDs stay published. Only format
identifiers retain the legacy prefix. The inherited Advanced hook, hook stem
and compatibility path are replaced with product-specific spellings to avoid
selecting another application's files. No standard feature uses those rows.

The comparison used the Python package and scripts. This checkout has no
`src/setup` directory. The product id and panel global follow config and
the panel script. The window template covers the four concrete classes.
Desktop spellings follow antigravity/source.py:24 and binary.py:23.
The agy path and suffix follow antigravity/quota.py:67-86. The core's
package and engine lookup conventions do not locate this app.
The pipe is an unused product-specific name. The reference has no relay
pipe, status service or desktop deep link for these core rows.

`launcher`, `setup_stem` and `setup_prefix` name programs that do not exist
in Python: `antigravity-auto-resume.exe` and the setup beside it.
`handover_alias` is `-Force`, what the published bootstraps of 0.1.0-0.1.4
hand to a setup. `setup_part` points at `setup.json`: what the setup may
replace and from which versions. The [live setup profile](setup/README.md)
is staged with the native plugin programs before the release archive is written.

The local card names its nine rows in `card_labels`, in the published
window's order, and `card_refresh` enables its refresh and update-check
answer. The `relay` row remains visible with unknown for a missing reading,
and `reasons` keeps the two desktop availability reasons on the shared surfaces.

### Required core rows without a published equivalent

These are reserved spellings for the core table. They do not assert a
working feature, installer, endpoint or app identity. A matching substring
in an unrelated Python identifier or a legacy foreign lookup does not
establish an equivalent.

`chat_prefix`, `host_class`, `forms_class`, `beside_class`, `pipe`, `core`, `library`, `host`,
`setup`, `link`, `measure`, `marketplace`, `layout_prefix`, `layout_file`, `usage_export`,
`compat_export`, `paste_prefix`, `archive_name`, `link_stem`, `advanced_stem`, `measure_stem`,
`setup_path`, `exe_path`, `app_family`, `package_prefix`, `app_id`, `app_state`, `numbers`,
`words_cache`, `localproof`, `goaltries`, `env_car_setup_archive_path`, `env_car_setup_version`,
`env_car_setup_filename`, `env_car_setup_edition`, `env_car_setup_archive_name`,
`env_car_setup_archive_length`, `env_car_gui_locked`, `env_car_soak_probe`, `env_car_core_panic`,
`env_codex_ar_render_out`, `env_disable_auto_resume`, `env_car_no_real_ipc`,
`env_car_no_real_toast`, `env_car_no_real_engine`, `env_car_no_real_power`,
`env_car_no_real_launch`, `env_car_no_real_secrets`, `env_car_no_real_network`,
`env_car_no_real_processes`, `env_car_proof_registry_build`, `env_car_proof_registry_hive`,
`env_car_no_real_registry`, `env_legacy_entry`, `env_setup_claimed_home`, `env_setup_claimed_core`,
`env_setup_claimed_token`, `env_dashboard_starts_setup`, `env_updating_page`, `env_test_core`,
`env_test_core_script`, `env_test_core_exe`, `env_codex_app_server_ws_url`, `env_car_metaseed_root`,
`browser_agent`, `app_server_family`, `status_api`, `client_report`, `host_registry`,
`app_nt_prefix`, `env_car_setup_archive_sha256`, `access_class`, `standard_title`, `setup_title`,
`link_title`, `library_title`, `legacy_title`, `legacy_window_title`, `host_title`,
`advanced_title`, `advanced_setup_title`, `hook_title`, `measure_title`, `advanced_library_title`,
`app_publisher`, `app_cli`, `sandbox_group`, `native_hosts`, `words_cache_prefix`, `app_scheme`,
`app_nt_store`, `default_package`, `store_package`, `advanced_url`, `words`, `setup_end`,
`advanced_build_manifest`, `advanced_locale`, `client_type`, `advanced_settings`,
`app_manifest_host`, `env_car_access_reader`, `abi_start`, `abi_stop`, `abi_bridge`,
`abi_next_event`, `abi_post_action`, `abi_free`, `entry_legacy`, `entry_command`,
`env_handover_update`, `env_remove_confirm`, `env_setup_repair`, `dashboard_place`,
`dashboard_place_temp`, `usage_answers`, `default_home`, `homes_lost`, `lacks`
