# Antigravity installation

The core program must pass `aar_setup::roles()` with its other extra roles
to `car_bin::roles::main_for_app` (car-bin/src/roles.rs:346). Use the same
Antigravity parts as the watcher. Setup uses those parts for its app check
and for the plugin store beside the desktop data folder. The only public
output of a plugin command is one lowercase word. Success requires exit 0 and
`ok`, `skipped` for a foreign occupant during uninstall, or `saved` when
the publisher reports a retained copy. Refusals exit 1 and incorrect arguments exit 2.

## Building the plugin inputs

From `rust`, give `python -B product/setup/stage.py BIN_DIR NEW_DIR` the
directory of trusted Cargo outputs from the same build as the core.
Add `--advanced` for its Advanced edition. The release builder is responsible
for the build, PE checks, edition and archive verification. The input
directory must contain all three Windows programs from `antigravity-plugin`.

| Cargo output | Archive path under payload/app/antigravity-plugin |
| --- | --- |
| relay.exe | sidecars/relay/relay.exe |
| on_stop.exe | scripts/on_stop.exe |
| mcp.exe | mcp/run_mcp.exe |

Merge `NEW_DIR/archive` into the release tree once, rejecting duplicate
paths. This supplies the plugin inputs, skills, installation scripts and
bootstrap. The rest of the product comes from the main release builder.
The two inert Python entries satisfy scripts/bootstrap.ps1:1942-1944.
Neither is installed into the plugin folder. The complete archive step adds
the Advanced package marker in app/src and sets the same edition in the handover.

For a builder calling the core directly, `stage.profile(bins, work, advanced)`
returns names pointing at a private copy of setup.json with its inputs.
Use its setup_part in the selected names for product_release.stage_product.
Call `stage.finish(tree, advanced)` once on that whole tree, before writing
the ZIP and its sidecar. It returns the edition's archive name. This path
already includes the payload, adapter and scripts. Never merge an additional
copy. The Advanced inputs must come from an Advanced build. A Standard
setup executable refuses an Advanced handover (car-bin/src/lib.rs:287-292).
The source profile cannot obtain Cargo outputs by itself. setup_parts.py:46-68
requires every file beneath the profile directory. No core change is needed
with staging. A direct build would need an optional mapping of validated
payload names to built bytes in `payload`, passed from product_release.py:238.
The latter's table reader at line 33 expects flat rows. This product's
names.rs includes and overrides the published table, so stage.py reads both.

## Recovery

The incoming archive supplies the core for preflight and undo. The installed
core publishes its own copy after the application files are in place. Removal
uses the core that verified ownership. The shared installer removes program
files only after the plugin step. A retry without a core can finish if a
plain path check finds the plugin absent from the configured store. If the
path remains or cannot be checked, use the archive's uninstaller.

The installation mutex belongs to the shared installer. Before the first
rename the plugin publisher writes a plan and saves its identity in
`plugin-history/setup.json` under the verified product home. The core records
a fresh ID in the migration journal before calling the adapter. The adapter
passes that same ID to publication and to its compensation. A refusal before
publication and a repair that changed nothing need no rollback. The ID
prevents either from using the last successful installation's backup.
After a swap, even if the publisher never returned, restore settles the
journal and stages the exact previous tree under the same publisher lock.
It checks the live and saved files first. On a fresh installation it withdraws
only the unchanged plugin it put there. Setup retains the publisher's history
outside the application trees that migration moves.

An identical publication retires the previous receipt. Removal also
retires it. A receipt for a different store is set aside without opening
its target. Setup waits up to five minutes for a plugin command. A restarted installer
restores the previous application folders before undoing publication with
the recorded ID. A subsequent copy gets a fresh ID. The next installer
sweep removes the interrupted native trees left under their -new names.

The adapter leaves Antigravity settings alone. Uninstall leaves foreign
files and other installations' plugins in place. It removes this home's
plugin by manifest name and relay binding, even with edits. Setup checks
the saved tree again after the move. Edited copies remain in
`plugin-history` outside the two-copy rotation. Python 0.1.4 had no such
history. Even `-Purge` leaves it there. The shared installer removes known
data folders, leaves unknown ones and deletes only an empty home
(install.ps1:2846,2987-2993). Its next ownership check ignores this folder
(install.ps1:660).

## Remaining installer differences

* A hand-run older archive in 0.1.4 asked for `-Force` to replace a newer
  plugin (scripts/plugin_setup.py:150-152). The shared installer does
  not ask. The plugin follows the selected app version in either direction.
  Replacement still requires a readable version and an unchanged stamp
  or published original bound to this home. An explicit handover accepts
  `-Force` as edition consent (car-bin/src/lib.rs:188 and
  car-installer/src/start.rs:124). Edition changes still require consent
  before the swap (install.ps1:3308).
* The signed app check rejects ambiguous running copies and a data folder
  alone, both accepted in scripts/plugin_setup.py:722-747. Neither
  identifies one signed program.
* The generated updater allows the same-edition Advanced return to 0.1.4
  with explicit confirmation and a compatible ledger. Other Advanced picks
  remain filtered by the shared setup policy. The return uses the published
  Python launcher names and passes the confirmed pick's Force switch through.
  Required files must be nonempty with exact casing so the name validated
  is the one extracted. A same-edition upgrade keeps the optional Python
  runtime for a return to the Advanced installer.
* The shared state check reads the SQLite header only. It accepts our
  published layout 6, the watcher's marked layout 7 and an empty file.
  Unknown layouts stop both setup and repair before publication.
* Installed repair checks the plugin before changing it, then publishes
  before setup with --keep-state. A later repair undoes a pending repair
  first. A pending installation requires running the installer again.
  Only an early refusal from install.ps1 offers Try again in the window.
  The bootstrap's own refusal is printed with [!].

With isolated test homes run `python -B product/setup/test_stage.py`.
It exercises extracted file operations and the installed repair entry with
stand-ins, and checks the generated lines against the installer and Dashboard
models without opening a window.

The Dashboard runs the installed `app/scripts/bootstrap.ps1 -Repair`
without a download. The same-version and same-edition checks precede
publication, and an incomplete installation or version change asks for
the installer again.

## Published updater checks

From rust with the build environment and scratch homes in place, run
`python -B crates/aar-bin/tests/archive.py`. It passes both complete dry
ZIPs through functions from the local v0.1.4 tag. Only the dry manifests
simulate 0.1.5. The GUI headers have no code.

Run `python -B crates/aar-bin/tests/upgrade.py standard` and repeat with
`advanced`. Add `--cuts` for the partial copy and the compensated failure,
or `--resume native` or `--resume legacy` for a restart after publication.
The tests use the checkout's version for the plugin publisher, which checks
its compiled templates byte for byte. The old runtime and launchers are
inert. Only extracted file steps, test readers and plugin functions run.
The tests pass command lines as data between the two ownership checks.
They do not start either application or register anything with Windows.
