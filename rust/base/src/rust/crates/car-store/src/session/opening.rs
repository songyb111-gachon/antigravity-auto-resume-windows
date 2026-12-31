//! Open and validate before rebuilding the derived owner index.
use super::*;
impl Store {
    pub(super) fn opening(&mut self, migrate_allowed: bool, check: bool) -> Result<()> {
        if self.links.is_name_surrogate(&self.state_dir) || self.links.is_name_surrogate(&self.path)
        {
            return Err(Error::store("State paths must not be symbolic links"));
        }
        if std::fs::create_dir_all(&self.state_dir).is_err() || !self.state_dir.is_dir() {
            return Err(Error::store("Cannot open valid auto-resume state"));
        }
        if !self.path.exists() {
            crate::schema::create_state(self)?;
        }
        let connection = connect(&self.path)?;
        execute(&connection, "PRAGMA trusted_schema=OFF", &[])?;
        execute(&connection, "PRAGMA foreign_keys=ON", &[])?;
        execute(&connection, "PRAGMA synchronous=FULL", &[])?;
        let version = integer(&connection, "PRAGMA user_version", &[])?;
        self.connection = Some(connection);
        if version > SCHEMA_VERSION && readable_from(self.connection(), version)? > SCHEMA_VERSION {
            return Err(newer());
        }
        let reduced = crate::pick::reduced(self, version);
        if !migrate_allowed && (reduced || (1..SCHEMA_VERSION).contains(&version)) {
            return Err(pending());
        }
        if reduced {
            self.close();
            crate::pick::restore(self).map_err(|_| pending())?;
            return self.opening(false, check);
        }
        if (1..SCHEMA_VERSION).contains(&version) {
            self.forensic_copy(version)?;
        }
        let marking = migrate_allowed && version == SCHEMA_VERSION && !marked(self.connection())?;
        let writing = version < SCHEMA_VERSION || marking;
        let mode = if writing {
            Begin::Immediate
        } else {
            Begin::Deferred
        };
        let clock = &self.clock;
        let mut migrated_from = None;
        let mut record_sql = None;
        let connection = self.open_connection()?;
        let retry = begin(connection, mode, |connection| {
            let version = integer(connection, "PRAGMA user_version", &[])?;
            let found = tables(connection)?;
            if found.is_empty() && version == 0 {
                return Err(Error::store(
                    "Existing state is empty or uninitialized; refusing to reset",
                ));
            } else if version > SCHEMA_VERSION {
                if readable_from(connection, version)? > SCHEMA_VERSION {
                    return Err(newer());
                }
                if !table_set(TABLES_V4).is_subset(&found) {
                    return Err(Error::store("Unsupported or malformed state schema"));
                }
            } else if (1..SCHEMA_VERSION).contains(&version) {
                if !migrate_allowed {
                    return Err(pending());
                }
                migrated_from = Some(version);
                migrate_for(connection, version, clock.as_ref(), self.indexed)?;
            } else if version != SCHEMA_VERSION || found != table_set(TABLES_V4) {
                return Err(Error::store("Unsupported or malformed state schema"));
            }
            let current = integer(connection, "PRAGMA user_version", &[])?;
            let newer = current > SCHEMA_VERSION;
            validate_schema(connection, newer)?;
            let records = if newer {
                record_select()
            } else {
                "SELECT * FROM interruptions".to_string()
            };
            if newer {
                record_sql = Some(records.clone());
            }
            if writing && current == SCHEMA_VERSION && !marked(connection)? {
                write_mark(connection)?;
            }
            read_settings(connection)?;
            if check || migrated_from.is_some() {
                if integer_text(connection, "PRAGMA quick_check")? != "ok" {
                    return Err(Error::store("State integrity check failed"));
                }
                let threads = "SELECT thread_id, enabled, tier FROM threads";
                checked(connection, threads, &[], |row| {
                    uuid(get(&row, "thread_id"), "thread_id")?;
                    flag(get(&row, "enabled"), "thread enabled")?;
                    validated_tier(get(&row, "tier")).map(drop)
                })?;
                // A row at a time: a watcher and every look at its state open it, several times a tick, and all of a
                // history at once is 7 KB a record.
                checked(connection, &records, &[], |row| {
                    validated_record(row).map(drop)
                })?;
                let notices = if newer {
                    notice_select()
                } else {
                    "SELECT * FROM notices".to_string()
                };
                checked(connection, &notices, &[], |row| {
                    validated_notice(row).map(drop)
                })?;
            }
            crate::reservations::rebuild(self, connection, writing)
        })?;
        if retry {
            self.transaction(|db| crate::reservations::rebuild(self, db, true).map(drop))?;
        }
        self.migrated_from = migrated_from;
        if let Some(sql) = record_sql {
            self.record_sql = sql;
        }
        Ok(())
    }
}
