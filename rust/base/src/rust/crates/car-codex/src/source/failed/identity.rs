use super::*;

impl LocalSource {
    /// `identity(thread_id)`: human-facing labels for one thread, never used to *find* one. Only `threads.name` is
    /// read as a title: `title`, `preview` and `first_user_message` hold the raw first prompt (up to 67 KB seen), so
    /// they are never touched; `name` is capped and single-line-checked anyway. A missing column is no error.
    pub fn identity(&self, thread_id: &str) -> Result<Map> {
        if !is_uuid(thread_id) {
            return Ok(blank_identity());
        }
        blank_unread(
            self.with_db("state", About::Thread(thread_id), |connection| {
                let columns = sql::columns(connection, "threads")?;
                identity_in(connection, &columns, thread_id)
            }),
        )
    }

    /// `identity` of each of `threads`, the state database opened once for all of them rather than once each: what a
    /// list of recoveries asks (car-control's `described`, every refresh of an open Dashboard - v0.6.26 opened it twice
    /// for each saved recovery, about 13 ms and 140 file operations). Nothing is kept between two calls. One whose
    /// `identity` would be an error is left out.
    pub fn identities<'a>(
        &self,
        threads: impl IntoIterator<Item = &'a str>,
    ) -> std::collections::BTreeMap<&'a str, Map> {
        let mut found = std::collections::BTreeMap::new();
        let mut wanted = std::collections::BTreeSet::new();
        for thread in threads {
            if is_uuid(thread) {
                wanted.insert(thread);
            } else {
                found.insert(thread, blank_identity());
            }
        }
        if wanted.is_empty() {
            return found;
        }
        let read = self.with_db("state", About::DatabaseOnly, |connection| {
            let columns = sql::columns(connection, "threads")?;
            for thread in &wanted {
                if let Ok(labels) = blank_unread(identity_in(connection, &columns, thread)) {
                    found.insert(*thread, labels);
                }
            }
            Ok(blank_identity())
        });
        // A database none of them can be read from names none of them.
        if read.is_err()
            && let Ok(blank) = blank_unread(read)
        {
            found.extend(wanted.into_iter().map(|thread| (thread, blank.clone())));
        }
        found
    }

    /// `project_key(thread_id)`: the key of the project a conversation is filed under (`projects::key_for`), or None:
    /// its project id or else its folder, digested here - the key is all that leaves, and nothing is found by it (B8).
    /// Asked only when Settings let some projects resume and not others; the two columns the labels read.
    pub fn project_key(&self, thread_id: &str) -> Result<Option<String>> {
        if !is_uuid(thread_id) {
            return Ok(None);
        }
        let found = self.with_db("state", About::Thread(thread_id), |connection| {
            let columns = sql::columns(connection, "threads")?;
            let wanted: Vec<&str> = ["project_id", "cwd"]
                .into_iter()
                .filter(|name| columns.iter().any(|each| each == name))
                .collect();
            if wanted.is_empty() {
                return Ok(None);
            }
            Ok(sql::first(
                connection,
                &format!("SELECT {} FROM threads WHERE id=?", wanted.join(",")),
                &[Param::Text(thread_id)],
            )?)
        });
        let row = match found {
            Err(Error::Source(_) | Error::Sqlite | Error::Os | Error::Python("ValueError")) => {
                return Ok(None);
            }
            Err(other) => return Err(other),
            Ok(row) => row,
        };
        let Some(row) = row else {
            return Ok(None);
        };
        let project = if row.has("project_id") {
            row.value("project_id")
        } else {
            Value::Null
        };
        let cwd = if row.has("cwd") {
            row.value("cwd")
        } else {
            Value::Null
        };
        Ok(projects::key_for(&project, &cwd))
    }

    /// `task_facts(thread_id, fingerprint, tokens)`: what the two guards of v0.6.11 read of a conversation
    /// (`guards`), and only what they ask: "print", the digest of its model, approval mode and folder's git HEAD
    /// (`workspace.rs`), and "tokens", Codex's own count where `tokens_used` is a numeric column - each None where it
    /// cannot be read. Each column only if it is there (B5); only the digest and the count leave, and neither guard is
    /// on at the defaults.
    pub fn task_facts(&self, thread_id: &str, fingerprint: bool, tokens: bool) -> Result<Map> {
        let mut found = obj(vec![("print", Value::Null), ("tokens", Value::Null)]);
        if !is_uuid(thread_id) || !(fingerprint || tokens) {
            return Ok(found);
        }
        let read = self.with_db("state", About::Thread(thread_id), |connection| {
            let columns = sql::column_types(connection, "threads")?;
            let has = |name: &str| columns.iter().any(|(each, _)| each == name);
            let mut wanted: Vec<&str> = ["cwd", "model", "approval_mode"]
                .into_iter()
                .filter(|name| fingerprint && has(name))
                .collect();
            let counted = tokens
                && columns
                    .iter()
                    .find(|(each, _)| each == "tokens_used")
                    .is_some_and(|(_, declared)| declared.contains("INT"));
            if counted {
                wanted.push("tokens_used");
            }
            if wanted.is_empty() {
                return Ok(None);
            }
            Ok(sql::first(
                connection,
                &format!("SELECT {} FROM threads WHERE id=?", wanted.join(",")),
                &[Param::Text(thread_id)],
            )?
            .map(|row| (row, counted)))
        });
        let (row, counted) = match read {
            Err(Error::Source(_) | Error::Sqlite | Error::Os | Error::Python("ValueError")) => {
                return Ok(found);
            }
            Err(other) => return Err(other),
            Ok(None) => return Ok(found),
            Ok(Some(pair)) => pair,
        };
        if counted {
            found.insert(
                Str::from("tokens"),
                guards::tokens(&row.value("tokens_used")).map_or(Value::Null, Value::from),
            );
        }
        if fingerprint {
            let text = |name: &str| match row.get(name) {
                Cell::Text(each) if row.has(name) => Value::from(each.as_str()),
                _ => Value::Null,
            };
            let (cwd, model, approval) = (text("cwd"), text("model"), text("approval_mode"));
            let head = match &cwd {
                Value::Str(folder) if !folder.is_empty() => {
                    workspace::head_digest(folder.as_str().unwrap_or(""))
                }
                _ => workspace::UNREADABLE.to_owned(),
            };
            let print = guards::fingerprint(&model, &approval, &Value::from(head.as_str()))?;
            found.insert(Str::from("print"), Value::from(print));
        }
        Ok(found)
    }
}

/// No label: what a conversation that cannot be named answers.
fn blank_identity() -> Map {
    obj(vec![
        ("name", Value::Null),
        ("project", Value::Null),
        ("cwd_basename", Value::Null),
    ])
}

/// What could not be read names nothing; any other error stays one.
fn blank_unread(found: Result<Map>) -> Result<Map> {
    match found {
        Err(Error::Source(_) | Error::Sqlite | Error::Os | Error::Python("ValueError")) => {
            Ok(blank_identity())
        }
        other => other,
    }
}

/// One conversation's labels, read on an open state database whose `threads` has `columns`.
fn identity_in(connection: &Connection, columns: &[String], thread_id: &str) -> Result<Map> {
    let wanted: Vec<&str> = ["name", "cwd", "project_id"]
        .into_iter()
        .filter(|name| columns.iter().any(|each| each == name))
        .collect();
    if wanted.is_empty() {
        return Ok(blank_identity());
    }
    let row = sql::first(
        connection,
        &format!("SELECT {} FROM threads WHERE id=?", wanted.join(",")),
        &[Param::Text(thread_id)],
    )?;
    let Some(row) = row else {
        return Ok(blank_identity());
    };
    let mut project = Value::Null;
    let project_id = row.get("project_id");
    if *project_id != Cell::Null {
        let has_projects = sql::first(
            connection,
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='projects'",
            &[],
        )?;
        if has_projects.is_some() {
            let columns = sql::columns(connection, "projects")?;
            if !["id", "name"]
                .iter()
                .all(|wanted| columns.iter().any(|name| name == wanted))
            {
                return Err(Error::Sqlite);
            }
            let named = sql::first(
                connection,
                "SELECT name FROM projects WHERE id=?",
                &[project_id.param()],
            )?;
            if let Some(named) = named {
                project = label(&named.value("name")).map_or(Value::Null, Value::from);
            }
        }
    }
    let cwd = row.get("cwd");
    let mut base = Value::Null;
    if let Cell::Text(cwd) = cwd
        && !car_machine::pytext::strip(cwd).is_empty()
    {
        // SQLite stores Windows extended paths; the prefix is not part of a name.
        let plain = cwd.strip_prefix("\\\\?\\").unwrap_or(cwd);
        base = label(&Value::from(name_of(plain).as_str())).map_or(Value::Null, Value::from);
    }
    let name = row.value("name");
    Ok(obj(vec![
        ("name", label(&name).map_or(Value::Null, Value::from)),
        ("project", project),
        ("cwd_basename", base),
    ]))
}
