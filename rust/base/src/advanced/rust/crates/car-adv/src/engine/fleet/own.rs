//! Which file of the shared folder is this PC's own (bug hunt H8-11): one it is known to have written, never one that
//! only carries its name - another PC may have been given the same.

use std::path::{Path, PathBuf};

use car_machine::json::Value;

use super::{
    Access, Bound, FORMAT, FleetView, LIMIT, OptionKey, Raised, field, installed, linked,
    loads_strict, lock, path_text, word,
};

impl FleetView {
    /// The time of the write that went through last, kept whatever its pass came to after it: a pass that is given up
    /// while it reads the others' files has written all the same, and the next one may fail before it writes.
    pub(super) fn keep_written(&self, bound: &Bound) -> Result<(), Raised> {
        let Some(at) = lock(&self.inner.pass).wrote else {
            return Ok(());
        };
        bound.read(|scoped| {
            scoped.stamp(
                &word(OptionKey::FleetWroteAt.as_str()),
                &Value::Int(at.into()),
            )
        })?;
        let mut pass = lock(&self.inner.pass);
        if pass.wrote == Some(at) {
            (pass.wrote, pass.left) = (None, Some(Value::Null));
        }
        Ok(())
    }
}

/// `_ours(target, alias, wrote_before)`: whether the file at `target` may be replaced.
pub fn ours(target: &Path, alias: &str, wrote_before: &Value) -> Result<bool, Access> {
    if linked(target) {
        return Ok(false);
    }
    let calls = installed();
    let text = path_text(target);
    let found = calls.lstat(&text)?;
    // a stat with no st_size (a test's stand-in) raises AttributeError there, as no OSError
    let Some(size) = found.size else {
        return Err(Access::Other);
    };
    if !found.is_reg() || size > LIMIT {
        return Ok(false);
    }
    let raw = calls.read(&text, LIMIT)?;
    let Some(held) = loads_strict(&raw, false) else {
        return Ok(false);
    };
    if !matches!(held, Value::Object(_))
        || *field(&held, "format") != word(FORMAT)
        || *field(&held, "alias") != word(alias)
    {
        return Ok(false);
    }
    // The second it was written is what every version keeps of the file it wrote last, and what a pass is begun with: a
    // pass given up, or cut off, after its write is known by that. No second known is no proof: v0.6.26 took such a file
    // for its own.
    let at = crate::control::meter::number(field(&held, "written_at"))
        .filter(|at| at.is_finite())
        .map(|at| (at.trunc() as i64).max(1));
    let known = |kept: &Value| matches!(kept, Value::Int(kept) if kept.as_i64().is_some() && kept.as_i64() == at);
    Ok(match wrote_before {
        Value::Array(kept) => kept.iter().any(known),
        kept => known(kept),
    })
}

/// `remove_old_name(folder, alias)` with nothing known of what this PC wrote: no file is proved its own, none goes.
pub fn remove_old_name(folder: &str, alias: &str) -> bool {
    remove_if_owned(folder, alias, &Value::Null)
}
/// This PC's file under the name it had, gone - only one it is known to have written (`ours`).
pub fn remove_if_owned(folder: &str, alias: &str, before: &Value) -> bool {
    let target = PathBuf::from(car_machine::winpath::join(folder, &format!("{alias}.json")));
    match ours(&target, alias, before) {
        Ok(true) => installed().unlink(&path_text(&target)).is_ok(),
        _ => false,
    }
}
