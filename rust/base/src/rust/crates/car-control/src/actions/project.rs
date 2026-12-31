use super::*;
use car_policy::classify::projects;
use car_policy::settings::homes;

impl Control {
    /// `set_project_rule(interruption_id, thread_id, always, source=..., actor="gui")`: Always, or Never, for the
    /// project one exact task's conversation is filed under.
    pub fn set_project_rule(
        &self,
        id: &Value,
        thread: &Value,
        always: bool,
        source: Option<&dyn crate::parts::Names>,
        actor: &str,
    ) -> Res<Value> {
        let key = interruption_id(id)?;
        let thread = thread_id(thread)?;
        let row = {
            let store = self.open_current()?;
            bound_record(&store, &key, &thread)?
        };
        let values = self.stored_settings()?;
        let others =
            crate::records::other_homes(self, values.get(homes::FIELD).unwrap_or(&Value::Null));
        let belongs = crate::records::primary_records(self);
        let mut readers: Vec<(Str, Option<Box<dyn crate::parts::Names>>)> = Vec::new();
        let mut seen: Vec<((String, String), Value)> = Vec::new();
        let mut project_of = |row: &Row| -> Value {
            let home_key = text_of(row, "home_key").unwrap_or_default().to_owned();
            let thread_of = text_of(row, "thread_id").unwrap_or_default().to_owned();
            let home = others
                .iter()
                .find(|(each, _)| *each == home_key)
                .map(|(_, found)| found.1.clone());
            let mark = (home_key, thread_of.clone());
            if let Some((_, found)) = seen.iter().find(|(each, _)| *each == mark) {
                return found.clone();
            }
            // A record of a folder nobody names has no reader: the main folder's would answer for another conversation.
            let mut reader = source.filter(|_| home.is_some() || belongs(row));
            if let (Some(path), Some(base)) = (&home, source) {
                let at = match readers.iter().position(|(each, _)| each == path) {
                    Some(at) => at,
                    None => {
                        let made = path.as_str().and_then(|text| base.elsewhere(text));
                        readers.push((path.clone(), made));
                        readers.len() - 1
                    }
                };
                reader = readers[at].1.as_deref();
            }
            let found = match reader {
                Some(reader) => match reader.project_key(&thread_of) {
                    Some(project) => Value::from(project),
                    None => Value::Null,
                },
                None => Value::Null,
            };
            seen.push((mark, found.clone()));
            found
        };
        let project = project_of(&row);
        if matches!(project, Value::Null) {
            return refuse(
                "the project of that conversation cannot be read",
                "project_unreadable",
            );
        }
        let saved =
            self.edit_settings(|stored| match projects::rule(stored, &project, always) {
                Ok(changes) => Ok(changes),
                Err("ValueError") => refuse(
                    format!("at most {} projects can be listed", projects::MAX_KEYS),
                    "too_many_projects",
                ),
                Err(class) => Err(Failure::Other(class.to_owned())),
            })?;
        let saved = Value::Object(saved);
        let allowed = projects::allows(&saved, &project);
        let mut held = Value::from(0);
        if !allowed {
            let store = self.open_current()?;
            let mut keys: Vec<String> = Vec::new();
            for row in store.pending().map_err(from_store)? {
                if !matches!(get(&row, "hold"), Value::Null) || !among(&row, WAITING) {
                    continue;
                }
                if pyval::eq(&project_of(&row), &project) {
                    keys.push(
                        text_of(&row, "interruption_id")
                            .unwrap_or_default()
                            .to_owned(),
                    );
                }
            }
            let hold = projects::hold_for(&saved, &project).unwrap_or("notify_only");
            held = Value::from(
                store
                    .hold_waiting(&keys, hold, self.host.now(), actor)
                    .map_err(from_store)?,
            );
        }
        Ok(object(vec![
            ("thread_id", Value::from(thread.as_str())),
            ("always", Value::Bool(always)),
            (
                "project_policy",
                pyval::get(&saved, "project_policy")
                    .cloned()
                    .map_err(|class| Failure::Other(class.to_owned()))?,
            ),
            ("allowed", Value::Bool(allowed)),
            ("held", held),
        ]))
    }
}
