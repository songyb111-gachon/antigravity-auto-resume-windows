# Before an Advanced release

- Select an Advanced setup in `aar-bin/Cargo.toml:37-40`. The selected
  `car-bin/src/bin/setup.rs:6` passes Standard to setup. The edition
  check in `car-bin/src/lib.rs:287-292` refuses an Advanced handover.
- Define the supported Advanced update paths. Core `setup_parts.py:212`
  excludes Advanced targets. `product/setup/stage.py:131-149` allows only
  a forced pick back to 0.1.4 from Advanced without handover.
- Check ledger compatibility again after stopping the watcher. The generated
  `bootstrap.ps1` checks beforehand. For the ledger, `Get-StateForm` reads
  only SQLite's user version for compatibility (`base/scripts/bootstrap.ps1:2804-2828`).
  In 0.1.4, Advanced `state/schema.py:166-175,294-305` defines version 10,
  decodes the reader floor from the application ID and checks column prefixes.
  `state/session.py:196-221,243-244` raises `StateError` for a newer ledger
  with too high a floor or missing required columns, a wrong shape after
  migration, or a missing or duplicate meta row.
- Validate the Advanced skill and its name in the staged tree before
  `finish(advanced=True)` writes the package marker and declares the
  edition (`product/setup/stage.py:155-182`).
