//! Operational settings read with the same transaction as the claim.
use super::*;

/// `_read_settings(connection)`: the one settings row, checked. An older watcher's state has no
/// `observe_only`, and nothing there is only observed.
pub(crate) fn read_settings(connection: &Connection) -> Result<Row> {
    Ok(read_settings_facts(connection)?.into_row())
}

/// The four independently validated operational settings. `armed_at` keeps its original numeric kind.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsFacts {
    pub enabled: bool,
    pub armed_at: Value,
    pub poll_seconds: i64,
    pub observe_only: bool,
}

impl SettingsFacts {
    pub fn into_row(self) -> Row {
        let mut settings = Row::new();
        settings.insert(Str::lit("enabled"), Value::Bool(self.enabled));
        settings.insert(Str::lit("armed_at"), self.armed_at);
        settings.insert(
            Str::lit("poll_seconds"),
            crate::value::int(self.poll_seconds),
        );
        settings.insert(Str::lit("observe_only"), Value::Bool(self.observe_only));
        settings
    }
}

pub(crate) fn read_settings_facts(connection: &Connection) -> Result<SettingsFacts> {
    let found = crate::value::rows_kept(connection, "SELECT * FROM settings", &[])?;
    let [row] = found.as_slice() else {
        return Err(Error::store("Invalid settings"));
    };
    if !crate::value::py_eq(get(row, "singleton"), &crate::value::int(1)) {
        return Err(Error::store("Invalid settings"));
    }
    let enabled = flag(get(row, "enabled"), "enabled")?;
    timestamp(get(row, "armed_at"), "armed_at", false)?;
    let armed_at = get(row, "armed_at").clone();
    let poll = crate::validate::integer(get(row, "poll_seconds"), "poll_seconds")?;
    if !(5..=3600).contains(&poll)
        || (enabled && crate::value::py_eq(&armed_at, &crate::value::int(0)))
    {
        return Err(Error::store("Invalid settings"));
    }
    let observe_only = flag(
        row.get("observe_only").unwrap_or(&crate::value::int(0)),
        "observe_only",
    )?;
    Ok(SettingsFacts {
        enabled,
        armed_at,
        poll_seconds: poll,
        observe_only,
    })
}
