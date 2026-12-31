//! A diagnostic sample only. No transcript reads, retained connections or alternative generations.
use super::*;
use car_platform::files::regular_identity;

pub struct HistorySample {
    history: Stamp,
    files: Vec<(String, (u32, u64), u64)>,
}

impl HistorySample {
    pub fn stalled_since(&self, before: &Self, mut owned: impl FnMut(&str) -> bool) -> bool {
        self.history == before.history
            && self.files.iter().any(|(id, file, size)| {
                before.files.iter().any(|(old_id, old_file, old_size)| {
                    old_id == id && old_file == file && old_size < size
                }) && owned(id)
            })
    }
}

impl LocalSource {
    /// Observe the same newest history as detection, including WAL commits.
    /// Give up on a busy or changing database. With no waiting records use
    /// only five recent rows. The caller must establish a live writer for growth.
    pub fn history_sample<'a>(&self, ids: impl Iterator<Item = &'a str>) -> Option<HistorySample> {
        let [file, state] = newest_pair_within(self, 1024)?;
        let history = Stamp::at(self, &file)?;
        // Avoid opening a WAL database without its existing side files.
        Stamp::at(self, &state)?;
        self.check_file(&file, crate::paths::kind("history")?, Duration::ZERO)
            .ok()??;
        let ids: Vec<String> = ids
            .take(5)
            .filter(|id| is_uuid(id))
            .map(str::to_owned)
            .collect();
        let files = self
            .desktop_files(&state, ids.is_empty(), ids)?
            .into_iter()
            .map(|(id, key, meta)| (id, key, meta.len()))
            .collect::<Vec<_>>();
        if files.is_empty() || Stamp::at(self, &file)? != history {
            return None;
        }
        Some(HistorySample { history, files })
    }

    pub(crate) fn written_without_lock(
        &self,
        thread: &str,
        folder: &str,
        started: u64,
    ) -> Option<bool> {
        use std::os::windows::fs::MetadataExt;
        let [_, Some(state)] = newest_files(self, 1024)? else {
            return None;
        };
        Stamp::at(self, &state)?;
        let files = self.desktop_files(&state, true, vec![thread.to_owned()])?;
        Some(files.iter().any(|(id, _, meta)| {
            meta.last_write_time() >= started
                && std::fs::symlink_metadata(Path::new(folder).join(format!("{id}.lock")))
                    .is_err_and(|err| err.kind() == std::io::ErrorKind::NotFound)
        }))
    }

    fn desktop_files(
        &self,
        state: &str,
        recent: bool,
        mut ids: Vec<String>,
    ) -> Option<Vec<DesktopFile>> {
        let mut files = Vec::new();
        ReadBatch::once(self)
            .read_within(
                Duration::ZERO,
                "state",
                Some(state),
                About::DatabaseOnly,
                |db, _| {
                    if recent {
                        let recent = "SELECT id FROM threads ORDER BY rowid DESC LIMIT 5";
                        for row in sql::query(db, recent, &[])? {
                            if let Some(id) = row.get("id").text().filter(|id| is_uuid(id))
                                && !ids.iter().any(|old| old == id)
                            {
                                ids.push(id.to_owned());
                            }
                        }
                    }
                    let query = "SELECT rollout_path FROM threads WHERE id=? AND archived=0 \
                         AND history_mode='paginated' AND source='vscode' LIMIT 1";
                    for id in ids {
                        let Some(row) = sql::first(db, query, &[Param::Text(&id)])? else {
                            continue;
                        };
                        let raw = row.value("rollout_path");
                        let Some(path) = rollout::confined(self.os(), &self.home, &id, &raw)?
                        else {
                            continue;
                        };
                        let path = Path::new(&path);
                        if let Some(key) = regular_identity(path)
                            && let Ok(meta) = path.metadata()
                            && regular_identity(path) == Some(key)
                        {
                            files.push((id, key, meta));
                        }
                    }
                    Ok(())
                },
            )
            .ok()?;
        Some(files)
    }
}
type DesktopFile = (String, (u32, u64), std::fs::Metadata);
