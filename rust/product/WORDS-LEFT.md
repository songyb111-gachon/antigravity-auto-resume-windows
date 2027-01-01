# Words left in the standard programs

The observed rows came from scratch processes. The remaining rows are compiled text or source-only tests. A string in an image does not prove its branch runs. The checks used debug images, UTF-8 and both UTF-16LE alignments. No foreign title or matching sentence was found in wide text. The text column keeps placeholders, folds help wrapping and marks a line break with ↵.

C is `antigravity-auto-resume.exe`, D is `aar_core.dll`, H is `AntigravityAutoResume.exe`, W is `AntigravityAutoResumeSettings.exe`, and P is the console stand-in `python.exe`. The setup, link and MCP launchers and `pythonw.exe` yielded no additional user sentences. A launcher can relay text from C. The windowless stand-in suppresses the refusal at `car-legacy/src/lib.rs:652`.

Core paths start at `base/src/rust/crates`. Product paths start at `rust`. Python paths start at `src/antigravity_auto_resume`. Each English catalog row represents its translations. Identical text shares a row. Source paths, SQL, internal enum names, model names and the public JSON keys inherited from 0.1.4 are not sentences.

The command probes also covered status, doctor, pending, logs, a disabled one-tick run, diagnostics, and help for compat, run and diagnostics. The desktop renderer replaces the engine probes. No setup operation, GUI, installed watcher, or real send was exercised.

## The panel change

`car-words/build_support.rs:45–57` overlays the product and exempts left-out keys from a wording check. It does not delete them. All 22 overlaid catalogs were present in C, D, H and W. The page sends the whole selected catalog at `car-control/src/mcp/panel.rs:606–609` and a second selection at `:366–382,622`. Text available to page source is distinguished here from text shown by a control.

The smallest panel fix is a product key filter on both serializations, using the published panel key set, with identity for products without one. The page builder has no product filtering hook. Changing our JS after delivery cannot remove embedded bytes. A product overlay can change a value but cannot delete a key. Do not remove every left-out key from the global catalog. Detection still needs `check.home_unreadable`.

The 115 entries in `product/words/left-out.txt` include 17 also in the Python English catalog. The merged English catalog has 1,462 keys against Python’s 1,342. It adds 120 keys, including 22 outside that list. Two common values differ, `check.desktop` uses the shared quota placeholder and `msg.not_installed_hint` omits the Python prerequisite claim. Filtering all 115 alone cannot reproduce the reference page. Recheck the serialized content and length against `crates/aar-product/golden/MCP-DIFFERENCES.md:76`.

For the binaries, build the product’s own catalogs without irrelevant defaults in `car-words/build.rs:38–55`. This is separate from filtering the panel. Keep live keys required by other consumers, with product wording if needed.

## Observed command output

| Text | Image | When | Source | Python 0.1.4 | Smallest change |
|---|---|---|---|---|---|
| antigravity-auto-resume: this python.exe is the compatibility entry of a Antigravity Auto Resume installation; it runs only the command lines earlier versions used, and &#96;--invalid&#96; is not one (NotInstalled). Nothing was run. | P | Invalid legacy arguments, stderr. pythonw stays silent | car-legacy/src/lib.rs:660 | No stand-in | Core wording “of this {name} installation” |
| handle a antigravity-auto-resume: URI (used by the notification button) | C | --help, activate | car-bin/src/parsers_gen.rs:13 | Same, cli.py:94 | Use “handle the {slug}: URI” |
| --agy-exe AGY_EXE  Antigravity executable | C | --help, quota option | car-bin/src/argparse/offered.rs:76 | explicit agy.exe, which the quota is read with, then the search order (cli.py:40) | Add a product help row for this argument |
| no-codex | C | setup-answers, no verified desktop. Installer protocol | car-bin/src/roles.rs:68,84 | No such CLI command | Change the producer and setup reader together to a product-neutral token |
| --to {2,3,4}    the schema to write: 4 is what v0.6.11 to v0.6.14 read, 3 what v0.6.0 to v0.6.10 read, 2 what v0.5.x reads | C | --quiet downgrade-state --help | car-bin/src/parsers_gen.rs:157 | Includes 5 and v0.6.15-beta to v0.6.26 (cli.py:102). Also uses the predecessor’s release numbers. | Product-specific schema choices and help. Verify downgrade support before offering 5 |

## Watcher log and notices

| Text | Image | When | Source | Python 0.1.4 | Smallest change |
|---|---|---|---|---|---|
| reserved interruption; submitting continuation via codex queue | CD | INFO template queue_submission_started | car-config/src/logbook_gen.rs:10 | reserved interruption; submitting continuation via Antigravity relay | Give logbook::template and SKIP_WORDS a product table |
| Codex queue exited without a confirmed receipt (exit code {detail}); delivery unknown, held for reconciliation | CD | INFO template queue_receipt_exit_nonzero | car-config/src/logbook_gen.rs:11 | Antigravity relay exited without a confirmed receipt (exit code {detail}); delivery unknown, held for reconciliation | Give logbook::template and SKIP_WORDS a product table |
| Codex queue exited successfully without a receipt; delivery unknown, held for reconciliation | CD | INFO template queue_receipt_empty_stdout | car-config/src/logbook_gen.rs:12 | Antigravity relay exited successfully without a receipt; delivery unknown, held for reconciliation | Give logbook::template and SKIP_WORDS a product table |
| Codex queue returned an unrecognized receipt; delivery unknown, held for reconciliation | CD | INFO template queue_receipt_unrecognized_stdout | car-config/src/logbook_gen.rs:13 | Antigravity relay returned an unrecognized receipt; delivery unknown, held for reconciliation | Give logbook::template and SKIP_WORDS a product table |
| ChatGPT app or its Codex server not running; waiting | CD | INFO template waiting_for_app / desktop_app_unavailable | car-config/src/logbook_gen.rs:21 | Antigravity Desktop or its relay not running; waiting | Give logbook::template and SKIP_WORDS a product table |
| ChatGPT app is running, but its Codex server could not be matched; waiting | CD | INFO template waiting_for_app / app_server_unmatched | car-config/src/logbook_gen.rs:22 | desktop app is running, but its relay could not be matched; waiting | Give logbook::template and SKIP_WORDS a product table |
| ChatGPT app is running a different Codex engine from the one set in Settings; waiting until they match | CD | INFO template waiting_for_app / app_server_unmatched:named_engine | car-config/src/logbook_gen.rs:23 | desktop app is running a different engine from the one set in Settings; waiting until they match | Give logbook::template and SKIP_WORDS a product table |
| notLoaded ↵ waiting until user opens this thread in ChatGPT app | CD | INFO template waiting_for_loaded_thread / notLoaded | car-config/src/logbook_gen.rs:24 | notLoaded ↵ waiting until Antigravity Desktop relay is on | Give logbook::template and SKIP_WORDS a product table |
| open in another Codex session (a terminal or VS Code); waiting until Codex holds it | CD | INFO template waiting_for_loaded_thread / held_by_other_session | car-config/src/logbook_gen.rs:26 | open in a terminal; waiting until it is closed there | Give logbook::template and SKIP_WORDS a product table |
| a newer Codex wrote this conversation than the engine here; waiting until Codex is updated | CD | INFO template waiting_for_loaded_thread / version_newer_than_engine | car-config/src/logbook_gen.rs:27 | a newer version wrote this conversation than the one here; waiting until Antigravity is updated | Give logbook::template and SKIP_WORDS a product table |
| usage could not be read: Codex answered in a way this version does not know; waiting without queueing | CD | INFO template waiting_for_usage / usage_probe_broken_answer | car-config/src/logbook_gen.rs:31 | usage could not be read: Antigravity answered in a way this version does not know; waiting without queueing | Give logbook::template and SKIP_WORDS a product table |
| usage could not be read: Codex refused the usage request; waiting without queueing | CD | INFO template waiting_for_usage / usage_probe_broken_request | car-config/src/logbook_gen.rs:32 | usage could not be read: Antigravity refused the usage request; waiting without queueing | Give logbook::template and SKIP_WORDS a product table |
| usage could not be read: Codex's usage helper did not answer; waiting without queueing | CD | INFO template waiting_for_usage / usage_probe_broken_start | car-config/src/logbook_gen.rs:33 | usage could not be read: Antigravity's usage helper did not answer; waiting without queueing | Give logbook::template and SKIP_WORDS a product table |
| Codex local state unavailable; detection skipped, no submission | CD | INFO template detection_unavailable_no_submission | car-config/src/logbook_gen.rs:51 | Antigravity local state unavailable; detection skipped, no submission | Give logbook::template and SKIP_WORDS a product table |
| Codex knows no conversation by its id | CD | INFO template unknown_conversation | car-config/src/logbook_gen.rs:88 | No matching key | Give logbook::template and SKIP_WORDS a product table |
| another engine or process holds this Codex home ({word}); refusing to run (pid {pid}) | CD | Home lock refused | car-watcher/src/watchloop.rs:286 | another engine or process holds this Desktop home (%s); refusing to run (pid %s) | Use the adapter name or Desktop home |
| initialising Codex adapter | CD | Failure before first engine tick | car-watcher/src/watchloop.rs:710 | initialising Antigravity adapter | Use the adapter name or Desktop home |
| notification card: opening Codex failed ({}) | CD | Card open action, failure or result | car-surface/src/notifier.rs:825 | Same Codex wording in notifier.py:526–530 | Use the action target’s app name |
| thread {thread_id}: Codex opened from a notification card | CD | Card open action, failure or result | car-surface/src/notifier.rs:833 | Same Codex wording in notifier.py:526–530 | Use the action target’s app name |
| notification card: Codex could not be opened | CD | Card open action, failure or result | car-surface/src/notifier.rs:835 | Same Codex wording in notifier.py:526–530 | Use the action target’s app name |
| {n} running in Codex | H | Running count fallback if tray.running is missing | car-tray/src/words.rs:109 | {n} running | Read tray.running or use a neutral fallback |
| a record counts for this version only when the product's engine reports before and after it - or the version installed now - name this version and no other | CD | Dashboard report, also the unadapted bridge export | car-control/src/ownreport/document.rs:18 | a record counts for this version only when the product's compatibility log lines before and after it - or the Antigravity Desktop version installed now - name this version and no other | Use product rows in both check and assemble. CLI corrected in aar-bin/src/diagnostics.rs:139 |
| Written on this PC from its own records and sent nowhere: counts, states and times, with no conversation text, identifiers, paths or names. progress_items are null: the Dashboard does not read Codex's history. | CD | Dashboard report, also the unadapted bridge export | car-control/src/ownreport/document.rs:20 | Written on this PC from its own records and sent nowhere: counts, states and times, with no conversation text, identifiers, paths or names. progress_items are null: the Dashboard does not read Antigravity's conversation files. | Use product rows in both check and assemble. CLI corrected in aar-bin/src/diagnostics.rs:139 |

## Machine names still blocking the image check

The scanner in `crates/aar-bin/tests/names.py:14` allows only the refusal pair and the two ordered marker sequences in C and D. Each of the three Advanced format identifiers is inherited from the published table. Changing the identifiers unilaterally would change the file contract. The scanner also checks the inherited plugin path uncovered in the downgrade ownership probe.

| Text | Image | When | Source | Python 0.1.4 | Smallest change |
|---|---|---|---|---|---|
| env_codex_ar_render_plan | C | Table key during MCP panel creation. No display. | car-control/src/mcp/panel_names.rs:11 | No table walk | Enumerate only tool rows at compile time |
| env_codex_ar_render_out | C | Table key during MCP panel creation. No display. | car-control/src/mcp/panel_names.rs:11 | No table walk | Enumerate only tool rows at compile time |
| env_codex_ar_still_ready | C | Table key during MCP panel creation. No display. | car-control/src/mcp/panel_names.rs:11 | No table walk | Enumerate only tool rows at compile time |
| env_codex_ar_still_host | C | Table key during MCP panel creation. No display. | car-control/src/mcp/panel_names.rs:11 | No table walk | Enumerate only tool rows at compile time |
| env_codex_ar_uninstall_pid | C | Table key during MCP panel creation. No display. | car-control/src/mcp/panel_names.rs:11 | No table walk | Enumerate only tool rows at compile time |
| env_codex_ar_uninstall_folder | C | Table key during MCP panel creation. No display. | car-control/src/mcp/panel_names.rs:11 | No table walk | Enumerate only tool rows at compile time |
| __CODEX_AUTO_RESUME | C | Replacement prefix in panel builder. No display. | car-control/src/mcp/panel_names.rs:6 | Uses the Antigravity global | Select an already branded script at build time |
| codex-auto-resume-compat-cache/1 | CDW | Published Advanced format identifier. No standard display. | crates/product-names/src/antigravity.rs:97 | Standard uses desktop data and own-report formats | Keep the wire spelling in Advanced only. Exclude unused rows from the standard image |
| codex-auto-resume-compat-report/1 | CDW | Published Advanced format identifier. No standard display. | crates/product-names/src/antigravity.rs:99 | Standard uses desktop data and own-report formats | Keep the wire spelling in Advanced only. Exclude unused rows from the standard image |
| codex-auto-resume-compat-advanced/1 | CDW | Published Advanced format identifier. No standard display. | crates/product-names/src/antigravity.rs:107 | Standard uses desktop data and own-report formats | Keep the wire spelling in Advanced only. Exclude unused rows from the standard image |
| app/.codex-plugin/plugin.json | C | Direct downgrade ownership probe. File lookup only. | car-bin/src/edition.rs:172 | Product manifest plugin/plugin.json | Use MANIFEST_PATH |

## Compiled help and shared fallbacks

These include log fragments, predicates and filtered installer milestones. The old engine messages are compiled into both C and D through shared code. They describe the wrong engine if a fallback selects them. The Antigravity adapter does not implement multi-home recovery.

| Text | Image | When | Source | Python 0.1.4 | Smallest change |
|---|---|---|---|---|---|
| Local-only Codex usage-limit auto-resume for loaded Windows ChatGPT app threads. | C | Parser template replaced in actual help | car-bin/src/parsers_gen.rs:13 | Local usage-limit recovery for Antigravity Desktop conversations on Windows. | Generate per product before linking, see argparse/offered.rs:56 |
| show enablement, watcher, autostart, engine and record counts | C | Parser template replaced in actual help | car-bin/src/parsers_gen.rs:13 | Same, cli.py:54 | Generate per product before linking, see argparse/offered.rs:56 |
| verify official engine, desktop app pairing and adapters (read-only) | C | Parser template replaced in actual help | car-bin/src/parsers_gen.rs:13 | check Desktop history, relay and watcher (read-only) | Generate per product before linking, see argparse/offered.rs:56 |
| what the Codex Compatibility Registry says about this engine | C | Parser template replaced in actual help | car-bin/src/parsers_gen.rs:13 | what the compatibility data says about this Antigravity Desktop, with its relay | Generate per product before linking, see argparse/offered.rs:56 |
| --codex-exe CODEX_EXE  explicit official codex.exe (default: discovered under %LOCALAPPDATA%\OpenAI\Codex\bin) | C | Parser template replaced in actual help | car-bin/src/parsers_gen.rs:13 | --agy-exe, cli.py:40 | Generate per product before linking, see argparse/offered.rs:56 |
| --codex-home CODEX_HOME  Codex state directory (default: CODEX_HOME or %USERPROFILE%\.codex) | C | Parser template replaced in actual help | car-bin/src/parsers_gen.rs:13 | --antigravity-home, cli.py:42 | Generate per product before linking, see argparse/offered.rs:56 |
| check now (runs codex --version and codex queue --help) instead of reading the watcher's report; nothing is written | C | Parser template replaced in actual help | car-bin/src/parsers_gen.rs:128 | check now; every reading here is taken now and writes nothing, so this changes nothing | Generate per product before linking, see argparse/offered.rs:56 |
| validate a registry document and, if it passes, make it the local cache (the offline way to do what the Diagnostics refresh does) | C | Parser template replaced in actual help | car-bin/src/parsers_gen.rs:128 | validate a compatibility data file and, if it passes, make it the refreshed copy (the offline way to do what the Diagnostics refresh does) | Generate per product before linking, see argparse/offered.rs:56 |
| a Codex home was removed from Settings; {cancelled} waiting recover{} cancelled, and it is watched until what was sent there settles | CD | Extra folder retirement, lock or tick | car-watcher/src/homes.rs:338 | Single Desktop home | Compile only for the engine adapter |
| other Codex homes | CD | Extra folder retirement, lock or tick | car-watcher/src/homes.rs:376 | Single Desktop home | Compile only for the engine adapter |
| another Codex home is watched beside the default one | CD | Extra folder retirement, lock or tick | car-watcher/src/homes.rs:458 | Single Desktop home | Compile only for the engine adapter |
| tick of another Codex home | CD | Extra folder retirement, lock or tick | car-watcher/src/homes.rs:503 | Single Desktop home | Compile only for the engine adapter |
| watch of another Codex home | CD | Extra folder retirement, lock or tick | car-watcher/src/homes.rs:544 | Single Desktop home | Compile only for the engine adapter |
| a removed Codex home has nothing in flight any more; its lock is let go | CD | Retired folder drained | car-watcher/src/homes/retiring.rs:195 | Single Desktop home | Compile only for the engine adapter |
| The default Codex home is never removed | CD | Removing primary folder | car-store/src/folders.rs:197 | No removal command | Compile only for the engine adapter |
| A continuation sent to another Codex home may still be in its queue; let it settle first | C | Downgrade with work in another folder | car-store/src/downgrade.rs:318 | No extra Desktop homes | Compile only for the engine adapter |
| invalid value for codex_homes: at most {MAX_EXTRA} homes, each a local folder and an alias of 1 to {ALIAS_MAX} characters, no two alike | CD | Multi-home settings validation | car-policy/src/settings/homes.rs:226 | No extra Desktop homes | Compile only for the engine adapter |
| invalid value for codex_homes: | CD | Multi-home settings validation | car-policy/src/settings/homes.rs:245 | No extra Desktop homes | Compile only for the engine adapter |
| the default Codex home | CD | Multi-home settings validation | car-policy/src/settings/homes.rs:259 | No extra Desktop homes | Compile only for the engine adapter |
| the folder holds no Codex state (state_&lt;N>.sqlite) | CD | Folder validation | car-policy/src/settings/vocab_gen.rs:59 | No state_&lt;N>.sqlite requirement | Compile only for the engine adapter |
| Codex's reader | CD | Wrong reader refusal | car-watcher/src/parts/codex.rs:41 | Antigravity history | Compile only for the engine adapter |
| not started: this Codex ends what its plugins start | C | Job ends and no alternative start route | car-control/src/codexstart.rs:354 | Start apart, control/watcher.py:367 | Use the product name in the job refusal |
| LOCALAPPDATA is not set; cannot locate the official Codex binary | CD | Engine discovery refusal | car-config/src/codex.rs:156 | Only agy discovery for quota. Missing explicit path says “Configured agy.exe does not exist” | Compile only for the engine adapter |
| Configured codex.exe does not exist | CD | Engine discovery refusal | car-config/src/codex.rs:297 | Only agy discovery for quota. Missing explicit path says “Configured agy.exe does not exist” | Compile only for the engine adapter |
| No official Codex desktop engine found under %LOCALAPPDATA%\OpenAI\Codex\bin, and the ChatGPT app runs none signed by OpenAI | CD | Engine discovery refusal | car-config/src/codex.rs:330 | Only agy discovery for quota. Missing explicit path says “Configured agy.exe does not exist” | Compile only for the engine adapter |
| {} official codex.exe builds pass the engine checks, so which one to drive is ambiguous; pass --codex-exe explicitly | CD | Engine discovery refusal | car-config/src/codex.rs:342 | Only agy discovery for quota. Missing explicit path says “Configured agy.exe does not exist” | Compile only for the engine adapter |
| No official codex.exe passed the engine checks ({}); the official location or OpenAI's signature, &#96;codex --version&#96; and &#96;codex queue&#96; offering --thread and --message are required | CD | Engine discovery refusal | car-config/src/codex.rs:350 | Only agy discovery for quota. Missing explicit path says “Configured agy.exe does not exist” | Compile only for the engine adapter |
| No Codex history database yet | CD | History database probe | car-codex/src/errors.rs:26 | Desktop history, not created yet or unreadable | Compile only for the engine adapter |
| Codex local state unavailable or unsupported | CD | History database probe | car-codex/src/errors.rs:47 | Desktop history, not created yet or unreadable | Compile only for the engine adapter |
| No Codex {kind} database with the required schema | CD | Database validation | car-codex/src/source/batch.rs:68 | Desktop summaries reader | Compile only for the engine adapter |
| Codex database path is outside configured home | CD | Database validation | car-codex/src/source/batch.rs:109 | Desktop summaries reader | Compile only for the engine adapter |
| Codex layout: {} main, {} helper, engines {} under the main, {} under a helper, {} elsewhere{}; {} | CD | Process layout check | car-codex/src/layout.rs:511 | Desktop relay observation, no layout test | Compile only for the engine adapter |
| Codex {named} runs in a layout this version has not been tested on | CD | Process layout check | car-codex/src/layout.rs:536 | Desktop relay observation, no layout test | Compile only for the engine adapter |
| the first looks since this product was updated from {} pair no Codex server, where that version paired one | CD | Process layout check | car-codex/src/layout.rs:560 | Desktop relay observation, no layout test | Compile only for the engine adapter |
| compatibility: the ChatGPT app runs, and no Codex server of its could be matched | CD | Pairing check | car-codex/src/compat/evaluator.rs:314 | Desktop version and relay | Compile only for the engine adapter |
| the Codex engine found earlier is gone or was replaced; looking for it again | CD | Engine changed on disk or in use | car-watcher/src/enginemoved.rs:75 | No engine selection | Compile only for the engine adapter |
| the ChatGPT app runs its Codex server from another official Codex engine than the one found earlier; looking for it again | CD | Engine changed on disk or in use | car-watcher/src/enginemoved.rs:78 | No engine selection | Compile only for the engine adapter |
| is compatible: its local checks pass (&#96;codex queue&#96; no longer offers --thread/--message; Codex's app server offers thread/queue/add, so continuations go through it), and the registry data in force does not verify this build | CD | Engine selection INFO, suffix of line 229 or pairing explanation | car-watcher/src/cliengine.rs:28 | compatibility: {word} for Desktop {version} ({source}) | Compile only for the engine adapter |
| passes its local checks (Codex's app server offers thread/queue/add; &#96;codex queue&#96; no longer offers --thread/--message) | CD | Engine selection INFO, suffix of line 229 or pairing explanation | car-watcher/src/cliengine.rs:30 | compatibility: {word} for Desktop {version} ({source}) | Compile only for the engine adapter |
| is verified: its local checks pass, and the registry data in force verifies this build | CD | Engine selection INFO, suffix of line 229 or pairing explanation | car-watcher/src/cliengine.rs:38 | compatibility: {word} for Desktop {version} ({source}) | Compile only for the engine adapter |
| is compatible: its local checks pass (&#96;codex queue&#96; still offers --thread/--message), and the registry data in force does not verify this build | CD | Engine selection INFO, suffix of line 229 or pairing explanation | car-watcher/src/cliengine.rs:42 | compatibility: {word} for Desktop {version} ({source}) | Compile only for the engine adapter |
| passes its local checks, but the registry data in force marks it incompatible; nothing is sent while that data is in force | CD | Engine selection INFO, suffix of line 229 or pairing explanation | car-watcher/src/cliengine.rs:45 | compatibility: {word} for Desktop {version} ({source}) | Compile only for the engine adapter |
| is checked: its local checks pass, and the registry data in force records the maintainer's checks passing on this build; no real recovery has verified it yet | CD | Engine selection INFO, suffix of line 229 or pairing explanation | car-watcher/src/cliengine.rs:48 | compatibility: {word} for Desktop {version} ({source}) | Compile only for the engine adapter |
| passes its local checks (&#96;codex queue&#96; still offers --thread/--message) | CD | Engine selection INFO, suffix of line 229 or pairing explanation | car-watcher/src/cliengine.rs:51 | compatibility: {word} for Desktop {version} ({source}) | Compile only for the engine adapter |
| the ChatGPT app was asked which Codex server it runs; where more than one official Codex engine passes the engine checks, the one it runs is the one driven | CD | Engine selection INFO, suffix of line 229 or pairing explanation | car-watcher/src/cliengine.rs:56 | compatibility: {word} for Desktop {version} ({source}) | Compile only for the engine adapter |
| accepted because &#96;codex queue&#96; still offers | CD | Historic engine log matcher | car-control/src/ownreport/evidence.rs:38 | Desktop compatibility line | Compile only for the engine adapter |
| {APP_LABEL:&lt;17}: main pid {pid}, {SERVER_LABEL} app-server pid {server} | C | Shared doctor pairing branch | car-bin/src/cli/probes.rs:194 | Desktop relay, relay identity, Antigravity app | Compile only for the engine adapter |
| not running or not paired with the configured engine | C | Shared doctor pairing branch | car-bin/src/cli/probes.rs:212 | Desktop relay, relay identity, Antigravity app | Compile only for the engine adapter |
| the engine changed since the last check | C | Shared compat branch | car-bin/src/cli.rs:977 | Desktop version source | Compile only for the engine adapter |
| looking for an engine | C | Unjoined engine refusal | car-bin/src/seam/app.rs:35 | No engine selection | Compile only for the engine adapter |
| the state is newer than the installed engine; not starting again | D | Watcher handoff after schema change | car-watcher/src/launcher.rs:471 | Watcher launcher, no separate Codex engine | Use “watcher” for the installed program |
| the state is newer than this engine, and there is no watcher program to start the installed copy with; not starting again | D | Watcher handoff after schema change | car-watcher/src/launcher.rs:479 | Watcher launcher, no separate Codex engine | Use “watcher” for the installed program |
| the state is newer than this engine; starting the installed copy once | D | Watcher handoff after schema change | car-watcher/src/launcher.rs:486 | Watcher launcher, no separate Codex engine | Use “watcher” for the installed program |
| the list of Codex homes changed; try again | CD | Concurrent home edit | car-control/src/commands.rs:63 | Single home | Gate on homes support |
| no installed antigravity-auto-resume engine found; not starting | D | Missing installed copy | car-watcher/src/launcher.rs:538 | Watcher launcher | Use “watcher” |
| usage: antigravity-auto-resume engine-trusted PATH | C | Internal installer trust probe, wrong arity | car-bin/src/roles.rs:104 | No public CLI role | Rename the private role in both callers |
| [ok] Found Codex | W | Installer milestones filtered by progress.rs:25 | car-installer/src/progress.rs:37 | Plugin copy or removal, no marketplace | Select the progress table at build time |
| [ok] Bundled Python | W | Installer milestones filtered by progress.rs:25 | car-installer/src/progress.rs:43 | Plugin copy or removal, no marketplace | Select the progress table at build time |
| Registering the Codex plugin | W | Installer milestones filtered by progress.rs:25 | car-installer/src/progress.rs:45 | Plugin copy or removal, no marketplace | Select the progress table at build time |
| Asking Codex which plugins it has | W | Installer milestones filtered by progress.rs:25 | car-installer/src/progress.rs:81 | Plugin copy or removal, no marketplace | Select the progress table at build time |
| Removing the Codex plugin | W | Installer milestones filtered by progress.rs:25 | car-installer/src/progress.rs:82 | Plugin copy or removal, no marketplace | Select the progress table at build time |
| The Codex plugin is not installed | W | Installer milestones filtered by progress.rs:25 | car-installer/src/progress.rs:83 | Plugin copy or removal, no marketplace | Select the progress table at build time |
| Removing the marketplace | W | Installer milestones filtered by progress.rs:25 | car-installer/src/progress.rs:84 | Plugin copy or removal, no marketplace | Select the progress table at build time |
| [!]  Codex did not answer within | W | Uninstall output matcher | car-installer/src/lines.rs:118 | No plugin enumeration | Build only for Codex |
| Codex plugin control layer for antigravity-auto-resume. | C | Internal setup parser description | car-bin/src/parsers_gen.rs:167 | No plugin_setup role | Use product description |
| convert the state for an older release (v0.6.0 to v0.6.14) | C | Setup downgrade help | car-bin/src/parsers_gen.rs:167 | CLI has schemas 2–5 | Select the actual target versions |
| usage: plugin_setup downgrade-state [-h] --to {3,4} [--stop-watcher] | C | Setup downgrade parser | car-bin/src/parsers_gen.rs:305 | CLI has schemas 2–5 | Share the supported schema list with the CLI |
| imported registry data #{} (cache {}) | C | Compatibility fallback, superseded by product commands | car-bin/src/cli/compat.rs:35 | Compatibility data import or Desktop details (commands/status.py:264) | Link the product renderer only |
| refused: {}; the existing cache was left as it was | C | Compatibility fallback, superseded by product commands | car-bin/src/cli/compat.rs:42 | Compatibility data import or Desktop details (commands/status.py:264) | Link the product renderer only |
| engine version   : {} | C | Compatibility fallback, superseded by product commands, Fallback version probe | car-bin/src/cli/compat.rs:89, car-bin/src/cli/probes.rs:64 | Compatibility data import or Desktop details (commands/status.py:264) | Link the product renderer only |
| registry data    : {} (bundled {} #{}, cache {}{}) | C | Compatibility fallback, superseded by product commands | car-bin/src/cli/compat.rs:102 | Compatibility data import or Desktop details (commands/status.py:264) | Link the product renderer only |
| engine version   : {} ({}) | C | Fallback version probe | car-bin/src/cli/probes.rs:59,129 | Antigravity app and version | Use the product renderer only |
| running, but its server could not be matched | C | Pairing fallback | car-bin/src/cli/app_words.rs:25 | Desktop relay | Use the product renderer only |
| the server uses a different engine | C | Pairing fallback | car-bin/src/cli/app_words.rs:30 | Desktop relay | Use the product renderer only |
| Start the watcher if it is not running. Nothing is recovered while it is stopped, so this is the fix when the status says it is not running. It starts the same process the installer starts and decides nothing about any interruption. Started from here it runs inside {app}. Where {app} ends what its plugins start, as {app} 26.915 was measured to, it stops when {app} closes, if not sooner; the reply reads that from the job each time and says so. A watcher that outlives {app} is one started from {product} in the Start menu once {app} has closed, or at Windows sign-in. | C | Inactive plugin-only start description (words.rs:7) | car-control/src/mcp/words.rs:90 | Keeps running after Antigravity closes, subject to the Windows job answer | Build only the selected start description |

## Catalog entries and the MCP page

The 115 left-out keys are listed here and in the Advanced section, including labels that make sense only beside a missing feature. Generic labels can still be valid elsewhere. An identical Python catalog entry does not mean Python shows it.

| Text | Image | When | Source | Python 0.1.4 | Smallest change |
|---|---|---|---|---|---|
| Cloud tasks the app knows: {count}. They run on OpenAI's servers, so none of them can be recovered yet. | CDHW | MCP page, check.cloud | car-words/locales/en.json:1210 | Same catalog entry | Omit from panel data |
| Cloud tasks the app knows: none. | CDHW | MCP page, check.cloud_none | car-words/locales/en.json:1211 | Same catalog entry | Omit from panel data |
| Codex {version}, compatibility: {tier}, engine {found}. | CDHW | MCP page, check.codex | car-words/locales/en.json:1222 | No such key | Omit from panel data |
| - the app writes to this one now | CDHW | MCP page, check.home_current | car-words/locales/en.json:1207 | Same catalog entry | Omit from panel data |
| The default Codex home | CDHW | MCP page, check.home_default | car-words/locales/en.json:1204 | No such key | Omit from panel data |
| Another Codex home ({n}) | CDHW | MCP page, check.home_other | car-words/locales/en.json:1205 | No such key | Omit from panel data |
| {home}: its state written {state}, its history written {history}{current} | CDHW | MCP page, check.home_row | car-words/locales/en.json:1206 | Same catalog entry | Omit from panel data |
| {home}: cannot be read | CDHW | MCP page, check.home_unreadable | car-words/locales/en.json:1208 | Same catalog entry | Keep for detection, omit from panel |
| Codex homes the watcher knows | CDHW | MCP page, check.homes_title | car-words/locales/en.json:1203 | No such key | Omit from panel data |
| Most likely: no turn failed on this PC. A cloud task runs on OpenAI's servers and is not recorded here, so it cannot be recovered yet. | CDHW | MCP page, check.summary.cloud | car-words/locales/en.json:1187 | Same catalog entry | Omit from panel data |
| The refreshed data has expired: its restrictions still apply, but nothing it checks or verifies is trusted until it is refreshed again. | CDHW | MCP page, compat.cache.expired | car-words/locales/en.json:76 | No such key | Omit from panel data |
| The refreshed data needs a newer version of Antigravity Auto Resume, so the data bundled with this version applies. | CDHW | MCP page, compat.cache.from_newer_product | car-words/locales/en.json:77 | No such key | Omit from panel data |
| The refreshed data is dated after this computer's clock: its restrictions apply, but nothing it checks or verifies is trusted until the clock is right. | CDHW | MCP page, compat.cache.from_the_future | car-words/locales/en.json:78 | No such key | Omit from panel data |
| The refreshed data on this computer could not be used, so the data bundled with this version applies. | CDHW | MCP page, compat.cache.rejected | car-words/locales/en.json:79 | No such key | Omit from panel data |
| The refreshed data is older than the data bundled with this version, which applies instead. | CDHW | MCP page, compat.cache.superseded | car-words/locales/en.json:80 | No such key | Omit from panel data |
| Recovering an empty response | CDHW | MCP page, compat.capability.empty_response_recovery | car-words/locales/en.json:81 | No such key | Omit from panel data |
| Finding and running Codex | CDHW | MCP page, compat.capability.engine_present | car-words/locales/en.json:82 | No such key | Omit from panel data |
| Resuming the exact conversation | CDHW | MCP page, compat.capability.exact_thread_recovery | car-words/locales/en.json:83 | No such key | Omit from panel data |
| Continuing toward a goal | CDHW | MCP page, compat.capability.goal_continuation | car-words/locales/en.json:84 | No such key | Omit from panel data |
| Telling whether a conversation is open | CDHW | MCP page, compat.capability.loaded_state_detection | car-words/locales/en.json:85 | No such key | Omit from panel data |
| Recovering a conversation that is not open | CDHW | MCP page, compat.capability.not_loaded_recovery | car-words/locales/en.json:86 | No such key | Omit from panel data |
| Seeing how a recovery ended | CDHW | MCP page, compat.capability.outcome_observation | car-words/locales/en.json:87 | No such key | Omit from panel data |
| Knowing Codex's own record is up to date | CDHW | MCP page, compat.capability.projection_freshness | car-words/locales/en.json:88 | No such key | Omit from panel data |
| Withdrawing a queued message | CDHW | MCP page, compat.capability.queue_withdraw | car-words/locales/en.json:89 | No such key | Omit from panel data |
| Following the turn a recovery starts | CDHW | MCP page, compat.capability.recovery_turn_tracking | car-words/locales/en.json:90 | No such key | Omit from panel data |
| Recovering a sub-agent | CDHW | MCP page, compat.capability.subagent_recovery | car-words/locales/en.json:91 | No such key | Omit from panel data |
| Telling which conversations can resume | CDHW | MCP page, compat.capability.thread_eligibility | car-words/locales/en.json:92 | No such key | Omit from panel data |
| Telling a passing error from a lasting one | CDHW | MCP page, compat.capability.transient_classification | car-words/locales/en.json:93 | No such key | Omit from panel data |
| Noticing a usage limit | CDHW | MCP page, compat.capability.usage_limit_detection | car-words/locales/en.json:94 | No such key | Omit from panel data |
| Asking Codex about usage | CDHW | MCP page, compat.capability.usage_probe | car-words/locales/en.json:95 | No such key | Omit from panel data |
| Reading when a limit resets | CDHW | MCP page, compat.capability.usage_reset_hint | car-words/locales/en.json:96 | No such key | Omit from panel data |
| Evaluated | CDHW | MCP page, compat.checked | car-words/locales/en.json:97 | No such key | Omit from panel data |
| Codex version | CDHW | MCP page, compat.engine | car-words/locales/en.json:99 | No such key | Omit from panel data |
| not found | CDHW | MCP page, compat.engine_none | car-words/locales/en.json:100 | No such key | Omit from panel data |
| Checked: the maintainer's checks pass on this exact Codex version, but no real recovery on it has confirmed this yet. | CDHW | MCP page, compat.meaning.CHECKED | car-words/locales/en.json:128 | No such key | Omit from panel data |
| Compatible: the checks on this computer pass, but the maintainer has neither checked nor verified this exact Codex version. Worked here shows what this computer's own recoveries on it came to. | CDHW | MCP page, compat.meaning.COMPATIBLE | car-words/locales/en.json:123 | No such key | Omit from panel data |
| Failed here: this exact Codex version is checked or verified, but a check on this computer failed, so the cause is most likely this computer rather than the Codex version. | CDHW | MCP page, compat.meaning.FAILED_HERE | car-words/locales/en.json:124 | No such key | Omit from panel data |
| Incompatible: a check on this computer failed on a Codex version nobody has checked, or the compatibility data says it does not work with this Codex version. | CDHW | MCP page, compat.meaning.INCOMPATIBLE | car-words/locales/en.json:125 | No such key | Omit from panel data |
| Unknown: it could not be established, because a check could not run on this computer. | CDHW | MCP page, compat.meaning.UNKNOWN | car-words/locales/en.json:126 | No such key | Omit from panel data |
| Verified: a real recovery on this exact Codex version has confirmed it. | CDHW | MCP page, compat.meaning.VERIFIED | car-words/locales/en.json:127 | No such key | Omit from panel data |
| Overall | CDHW | MCP page, compat.overall | car-words/locales/en.json:129 | No such key | Omit from panel data |
| Codex's database changed. For recoveries already waiting, the app can ask Codex itself for this: {what} | CDHW | MCP page, compat.read.documented | car-words/locales/en.json:120 | No such key | Omit from panel data |
| it is dated after this computer's clock | CDHW | MCP page, compat.refused.future | car-words/locales/en.json:130 | No such key | Omit from panel data |
| it is not valid compatibility data | CDHW | MCP page, compat.refused.invalid | car-words/locales/en.json:131 | Same catalog entry | Omit from panel data |
| it needs a newer version of Antigravity Auto Resume | CDHW | MCP page, compat.refused.newer | car-words/locales/en.json:132 | No such key | Omit from panel data |
| it could not be saved on this computer | CDHW | MCP page, compat.refused.not_saved | car-words/locales/en.json:133 | Same catalog entry | Omit from panel data |
| it is older than the data already in force | CDHW | MCP page, compat.refused.rollback | car-words/locales/en.json:134 | Same catalog entry | Omit from panel data |
| it could not be read | CDHW | MCP page, compat.refused.unreadable | car-words/locales/en.json:135 | Same catalog entry | Omit from panel data |
| Codex's app server (codex queue changed) | CDHW | MCP page, compat.route.app_server | car-words/locales/en.json:118 | No such key | Omit from panel data |
| Send route: how continuations reach Codex. Codex's app server is used only when this version of Codex no longer offers codex queue the way this product drives it; each continuation still carries its marker and counts only when the marker is found. | CDHW | MCP page, compat.route.meaning | car-words/locales/en.json:119 | No such key | Omit from panel data |
| codex queue | CDHW | MCP page, compat.route.queue | car-words/locales/en.json:117 | No such key | Omit from panel data |
| Codex app's server | CDHW | MCP page, compat.server | car-words/locales/en.json:102 | No such key | Omit from panel data |
| matched | CDHW | MCP page, compat.server.matched | car-words/locales/en.json:103 | No such key | Omit from panel data |
| not checked | CDHW | MCP page, compat.server.not_checked | car-words/locales/en.json:105 | No such key | Omit from panel data |
| not matched | CDHW | MCP page, compat.server.not_matched | car-words/locales/en.json:104 | No such key | Omit from panel data |
| The Codex app is running, but this product could not match its server, so recoveries wait and nothing is sent, even where the parts below read as compatible. Restart the Codex app; if this stays, Codex may have changed how it runs: check for an update of this product, or report it. | CDHW | MCP page, compat.server.notice | car-words/locales/en.json:106 | No such key | Omit from panel data |
| No check yet: the watcher checks when it runs. | CDHW | MCP page, compat.status.absent | car-words/locales/en.json:146 | No such key | Omit from panel data |
| Codex has changed since the last check. Stop the watcher and start it again to check the new version. | CDHW | MCP page, compat.status.engine_changed | car-words/locales/en.json:147 | No such key | Omit from panel data |
| The last check could not be read, so nothing in it is relied on. | CDHW | MCP page, compat.status.invalid | car-words/locales/en.json:148 | No such key | Omit from panel data |
| The last check is too old to rely on. The watcher checks again while it runs. | CDHW | MCP page, compat.status.stale | car-words/locales/en.json:149 | No such key | Omit from panel data |
| Codex compatibility | CDHW | MCP page, compat.title | car-words/locales/en.json:150 | No such key | Omit from panel data |
| The watcher is still acting on what it found when it started. Stop it and start it again from this page to check again. | CDHW | MCP page, diag.compat_acting_differs | car-words/locales/en.json:190 | No such key | Omit from panel data |
| Codex engine | CDHW | MCP page, diag.engine, MCP page, overview.engine | car-words/locales/en.json:199, car-words/locales/en.json:495 | No such key | Omit from panel data |
| Codex still has the Advanced edition's copy of this plugin. Its tools already run the Standard edition installed here; its skill's text changes once you close the ChatGPT/Codex app and run the installer again. | CDHW | MCP page, diag.plugin_copy.advanced | car-words/locales/en.json:1004 | No such key | Omit from panel data |
| Codex still has the Standard edition's copy of this plugin. Its tools already run the Advanced edition installed here; its skill's text changes once you close the ChatGPT/Codex app and run the installer again. | CDHW | MCP page, diag.plugin_copy.standard | car-words/locales/en.json:1003 | No such key | Omit from panel data |
| your account; Codex's sandbox (CodexSandboxUsers) can read it - Codex added that | CDHW | MCP page, diag.state_access.codex_sandbox | car-words/locales/en.json:1040 | Same catalog entry | Omit from panel data |
| checked | CDHW | MCP page, engine.checked | car-words/locales/en.json:258 | No such key | Omit from panel data |
| failed on this computer | CDHW | MCP page, engine.failed_here | car-words/locales/en.json:255 | No such key | Omit from panel data |
| not supported | CDHW | MCP page, engine.incompatible | car-words/locales/en.json:253 | No such key | Omit from panel data |
| compatible | CDHW | MCP page, engine.structurally_compatible | car-words/locales/en.json:254 | No such key | Omit from panel data |
| unknown | CDHW | MCP page, engine.unknown | car-words/locales/en.json:256 | No such key | Omit from panel data |
| verified | CDHW | MCP page, engine.verified | car-words/locales/en.json:257 | No such key | Omit from panel data |
| This also recovers turns started by the Codex queue or a goal and uses your allowance. | CDHW | MCP page, help.allow_agent_created_threads | car-words/locales/en.json:702 | No such key | Omit from panel data |
| Add a Codex home... | CDHW | MCP page, homes.add | car-words/locales/en.json:1140 | No such key | Omit from panel data |
| Name for this Codex home | CDHW | MCP page, homes.alias | car-words/locales/en.json:1144 | No such key | Omit from panel data |
| Default | CDHW | MCP page, homes.default | car-words/locales/en.json:1139 | No such key | Omit from panel data |
| Your default Codex home is always watched. Add up to three more; a conversation in one is resumed only while the Codex app was started on that home (CODEX_HOME set before it starts). It applies at once; Save does not change it. | CDHW | MCP page, homes.help | car-words/locales/en.json:1137 | No such key | Omit from panel data |
| Choose a Codex home: a folder with Codex's state in it | CDHW | MCP page, homes.pick | car-words/locales/en.json:1143 | No such key | Omit from panel data |
| Not saved: {reason} | CDHW | MCP page, homes.refused | car-words/locales/en.json:1145 | No such key | Omit from panel data |
| Remove | CDHW | MCP page, homes.remove | car-words/locales/en.json:1142 | No such key | Omit from panel data |
| Rename... | CDHW | MCP page, homes.rename | car-words/locales/en.json:1141 | No such key | Omit from panel data |
| The same folder as another home | CDHW | MCP page, homes.state.duplicate | car-words/locales/en.json:1150 | No such key | Omit from panel data |
| Another watcher has it | CDHW | MCP page, homes.state.lock_busy | car-words/locales/en.json:1147 | No such key | Omit from panel data |
| The Codex app runs on another home | CDHW | MCP page, homes.state.other_home | car-words/locales/en.json:1149 | No such key | Omit from panel data |
| Removing: waiting for what was sent there to settle | CDHW | MCP page, homes.state.retiring | car-words/locales/en.json:1151 | No such key | Omit from panel data |
| Folder unavailable | CDHW | MCP page, homes.state.unavailable | car-words/locales/en.json:1148 | No such key | Omit from panel data |
| Not looked at yet | CDHW | MCP page, homes.state.waiting | car-words/locales/en.json:1152 | No such key | Omit from panel data |
| Watched | CDHW | MCP page, homes.state.watched | car-words/locales/en.json:1146 | No such key | Omit from panel data |
| Add | CDHW | MCP page, homes.suggest.add | car-words/locales/en.json:1155 | No such key | Omit from panel data |
| Codex also uses {path}, but three Codex homes are already added. Remove one to watch it. | CDHW | MCP page, homes.suggest.full | car-words/locales/en.json:1154 | No such key | Omit from panel data |
| Looks only at the CODEX_HOME variable of your Windows account and at the Codex app's own list of where it has run. Nothing is added until you choose Add. | CDHW | MCP page, homes.suggest.help | car-words/locales/en.json:1157 | No such key | Omit from panel data |
| Codex also uses {path}. Watch it too? | CDHW | MCP page, homes.suggest.line | car-words/locales/en.json:1153 | No such key | Omit from panel data |
| Suggest Codex homes found on this PC | CDHW | MCP page, homes.suggest.switch | car-words/locales/en.json:1156 | No such key | Omit from panel data |
| Codex homes | CDHW | MCP page, homes.title | car-words/locales/en.json:1136 | No such key | Omit from panel data |
| Watching a second Codex home was proven on Codex 0.162; on this Codex it is unproven. | CDHW | MCP page, homes.unmeasured | car-words/locales/en.json:1138 | No such key | Omit from panel data |
| Codex did not answer within {minutes} minutes, so its plugin may still be registered there and point at the removed folder. When Codex answers again, remove the plugin in Codex, or run the two commands in the log below. | CDHW | MCP page, installer.done.plugin_left | car-words/locales/en.json:1374 | No such key | Omit from panel data |
| Looking for Codex | CDHW | MCP page, installer.step.codex | car-words/locales/en.json:1316 | No such key | Omit from panel data |
| Waiting for Codex to list its plugins | CDHW | MCP page, installer.step.codex_wait | car-words/locales/en.json:1345 | No such key | Omit from panel data |
| Find Codex | CDHW | MCP page, installer.steps.codex | car-words/locales/en.json:1327 | No such key | Omit from panel data |
| Wait for Codex to list its plugins | CDHW | MCP page, installer.steps.codex_wait | car-words/locales/en.json:1339 | No such key | Omit from panel data |
| Back on the bundled Python | CDHW | MCP page, msg.toast_python_returned | car-words/locales/en.json:1400 | Same catalog entry | Omit from panel data |
| This version of the program no longer offers Python {version}, so the watcher went back to the Python that came with it. | CDHW | MCP page, msg.toast_python_returned_line | car-words/locales/en.json:1402 | Same catalog entry | Omit from panel data |
| The watcher did not start on Python {version}, so it went back to the Python that came with this program. | CDHW | MCP page, msg.toast_python_returned_start | car-words/locales/en.json:1401 | Same catalog entry | Omit from panel data |
| The watcher is still acting on what it found when it started. Stop it and start it again on the Dashboard's Diagnostics page to check again. | CDHW | MCP page, panel.compat_acting_differs | car-words/locales/en.json:515 | No such key | Omit from panel data |
| Codex ends what its plugins start, so this watcher stops when Codex closes, if not sooner. Once Codex has closed, open Antigravity Auto Resume from the Start menu and start it there, or turn on Run at Windows sign-in in the Dashboard so it starts with Windows. | CDHW | MCP page, panel.start_ends_with_codex | car-words/locales/en.json:528 | No such key | Use panel.start_*_antigravity only |
| Windows would not say whether Codex ends what its plugins start, so this watcher may stop when Codex closes. If it does, open Antigravity Auto Resume from the Start menu and start it there, or turn on Run at Windows sign-in in the Dashboard so it starts with Windows. | CDHW | MCP page, panel.start_may_end_with_codex | car-words/locales/en.json:533 | No such key | Use panel.start_*_antigravity only |
| Taken back: Codex did not take the continuation in time. It is sent the ordinary way once nothing ran. | CDHW | MCP page, reason.channel_not_taken | car-words/locales/en.json:580 | No such key | Omit from panel data |
| Codex changed how it runs, so this product cannot tell whether a conversation is open. Nothing is sent. Export Diagnostics and report it. | CDHW | MCP page, selfcheck.held_elsewhere | car-words/locales/en.json:482 | No such key | Omit from panel data |
| Codex no longer shows which conversations are open in the way this product reads. Nothing is sent. Export Diagnostics and report it. | CDHW | MCP page, selfcheck.locks_unread | car-words/locales/en.json:483 | No such key | Omit from panel data |
| Codex keeps its conversations in a database this product does not read, so recovery cannot work here. Nothing is sent. Export Diagnostics and report it. | CDHW | MCP page, selfcheck.stale_database | car-words/locales/en.json:484 | No such key | Omit from panel data |
| Its Codex home was removed in Settings, so it will not be resumed. | CDHW | MCP page, why.home_removed | car-words/locales/en.json:1158 | No such key | Omit from panel data |
| history | CDHW | MCP page, compat.read.history | car-words/locales/en.json:121 | No such key | Omit from panel data |
| queue | CDHW | MCP page, compat.read.queue | car-words/locales/en.json:122 | No such key | Omit from panel data |
| Recover agent-created conversations | CDHW | MCP page, field.allow_agent_created_threads | car-words/locales/en.json:323 | No such key | Omit the unsupported switch |
| Python 3.13 or newer is required to run the auto-resume watcher. | CDHW | MCP page, msg.python_missing | car-words/locales/en.json:423 | Same catalog entry | Catalog key for native runtime |
| The Windows runtime is not installed yet, so there is nothing for the watcher to run. The plugin carries a setup script that downloads the matching release, checks it and installs it: | CDHW | MCP page, msg.not_installed | car-words/locales/en.json:421 | Same catalog entry | Catalog key for native runtime |
| Conversations whose turns Antigravity records under another id | CDHW | MCP page, check.split_title and bridge detection check | product/words/en.json:114 | Same catalog entry | Desktop history renderer in core |
| None. | CDHW | MCP page, check.split_none and bridge detection check | car-words/locales/en.json:1202 | Same catalog entry | Desktop history renderer in core |
| {thread}: its turns are recorded under {other}; the watcher follows them there | CDHW | MCP page, check.split_row and bridge detection check | car-words/locales/en.json:1201 | Same catalog entry | Desktop history renderer in core |
| A Dashboard page and a skill; each feature comes back as you left it | CDHW | MCP page, installer.options.advanced_help_kept | car-words/locales/en.json:1292 | No such key | Use the published catalog for panel data |

## Advanced or test only

The two Advanced log templates are present in the standard table but require Advanced events. Test refers to source assertions outside the nine images.

| Text | Image | When | Source | Python 0.1.4 | Smallest change |
|---|---|---|---|---|---|
| an advanced record was taken back out of Codex's queue; nothing was sent | CD | INFO template plug_record_withdrawn | car-config/src/logbook_gen.rs:61 | an advanced record was taken back before sending; nothing was sent | Give logbook::template and SKIP_WORDS a product table |
| Codex did not give an advanced record back; it is left there, never sent again | CD | INFO template plug_record_withdraw_refused | car-config/src/logbook_gen.rs:62 | Antigravity did not give an advanced record back; it is left there, never sent again | Give logbook::template and SKIP_WORDS a product table |
| All your saved accounts are at their limit | CDHW | MCP page, msg.toast_accounts_exhausted (Advanced account event) | car-words/locales/en.json:1395 | Same catalog entry | Omit from panel data |
| Recovery waits for the earliest reset, as it would with no switch. Nothing is sent until then. | CDHW | MCP page, msg.toast_accounts_exhausted_body (Advanced account event) | car-words/locales/en.json:1396 | Same catalog entry | Omit from panel data |
| The automatic account switch did not finish | CDHW | MCP page, msg.toast_switch_not_finished (Advanced account event) | car-words/locales/en.json:1397 | Same catalog entry | Omit from panel data |
| Codex Auto Resume is installed. | Test | Installer result assertion | car-installer/src/contracts/results.rs:119 | No Codex installer | Keep in core tests |
| Codex Auto Resume is updated. | Test | Installer result assertion | car-installer/src/contracts/results.rs:125 | No Codex installer | Keep in core tests |
| Codex Auto Resume is repaired. | Test | Installer result assertion | car-installer/src/contracts/results.rs:139 | No Codex installer | Keep in core tests |
| The watcher was not running before, so it was left stopped and nothing is being watched yet. Start it with Start watcher on the Dashboard, or open Codex Auto Resume from the Start menu and start it there. | Test | Installer result assertion | car-installer/src/contracts/results.rs:174 | No Codex installer | Keep in core tests |
| Codex Auto Resume is removed. | Test | Installer result assertion | car-installer/src/contracts/results.rs:249 | No Codex installer | Keep in core tests |
| Codex did not answer within 5 minutes, so its plugin may still be registered there and point at the removed folder. When Codex answers again, remove the plugin in Codex, or run the two commands in the log below. | Test | Installer result assertion | car-installer/src/contracts/results.rs:255 | No Codex installer | Keep in core tests |
| Codex in use now: codex-cli 0.163.0 | Test | Report rendering assertion | car-window/src/own_report.rs:212 | Desktop file version | Keep in core tests |
| codex-cli 0.162.0: worked and failed - 3 records, 2 delivered | Test | Report rendering assertion | car-window/src/own_report.rs:214 | Desktop file version | Keep in core tests |
| codex-cli 0.159.0: more records than a report holds | Test | Report rendering assertion | car-window/src/own_report.rs:217 | Desktop file version | Keep in core tests |
| No report could be written: no Codex version is named in this product's log yet. | Test | Report rendering assertion | car-window/src/own_report.rs:233 | Desktop file version | Keep in core tests |
| read Codex's usage once | Test | Rescan assertion | car-window/src/actions/usage.rs:23 | Quota check | Keep in core tests |
| ChatGPT app      : codex.exe | Test | CLI label assertion | car-bin/src/cli/app_words.rs:80 | Desktop, relay and quota labels | Keep in core tests |
| codex engine     : codex | Test | CLI label assertion | car-bin/src/cli/app_words.rs:84 | Desktop, relay and quota labels | Keep in core tests |
| codex home       : | Test | CLI label assertion | car-bin/src/cli/app_words.rs:86 | Desktop, relay and quota labels | Keep in core tests |
