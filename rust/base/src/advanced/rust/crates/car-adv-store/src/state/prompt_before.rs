//! A message that waits for the one before it, and the home both belong to.
use super::prompt_save::{SAME_HOME, digest, saved_home};
use super::{Result, prompts::When, sql};
use car_machine::json::Value;
use rusqlite::Connection;

impl When {
    /// The one before gets this message's home here, where it has none yet. Bound later, by a look in
    /// another home, it would leave this message with nothing to wait for.
    pub(super) fn check_dependency(
        &self,
        db: &Connection,
        thread: &Value,
        position: &Value,
        edit: Option<&Value>,
    ) -> Result<()> {
        if !sql::truthy(&self.depends) {
            return Ok(());
        }
        let home = match edit {
            Some(id) => saved_home(db, id)?,
            None => super::py::text(&self.home).map_or(Value::Null, |p| sql::string(&digest(p))),
        };
        let before = sql::first(
            db,
            &format!(
                "SELECT p.prompt_id FROM prompts p WHERE p.thread_id=?1 AND p.position<?2
                 AND {SAME_HOME} ORDER BY p.position DESC LIMIT 1"
            ),
            &[thread.clone(), position.clone(), home.clone()],
        )?;
        let Some(before) = before else {
            return Err(super::Error::refused(
                crate::vocabulary::Refusal::DependencyUnknown.as_str(),
            ));
        };
        if home != Value::Null && saved_home(db, &before[0])? == Value::Null {
            sql::exec(
                db,
                "INSERT INTO options(capability,choice,value)
                 VALUES ('prompt_queue','home:'||?1||':'||?2,?1)",
                &[before[0].clone(), home],
            )?;
        }
        Ok(())
    }
}
