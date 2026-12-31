use super::*;

/// `read(path)`: the settings, or Unreadable for a file that is there and cannot be read now, holds no JSON, or is
/// too large. Only a missing file gives the defaults.
pub fn read(os: &dyn Os, path: &Path) -> Result<Map, SettingsError> {
    read_stamped(os, path).map(|(values, _)| values)
}

/// The identity compared at a tick. None records a missing file, never a failed lookup.
pub type Stamp = Option<(std::time::SystemTime, u64)>;

fn unavailable(error: std::io::Error) -> SettingsError {
    SettingsError::Unreadable {
        reason: os_error_class(&error).to_owned(),
        transient: true,
    }
}

fn version(meta: &std::fs::Metadata) -> Result<Stamp, SettingsError> {
    if !meta.is_file() {
        return Err(unavailable(std::io::ErrorKind::PermissionDenied.into()));
    }
    Ok(Some((meta.modified().map_err(unavailable)?, meta.len())))
}

/// Inspect the name without following a link. Only a missing name is absence, even if
/// some other Windows errors also map to Python's FileNotFoundError.
pub fn stamp(path: &Path) -> Result<Stamp, SettingsError> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(unavailable(error)),
        // A link is never followed. One that leads nowhere holds nobody's settings: there is no file, as in v0.6.26, and
        // a save takes its place; one that leads somewhere may hold a person's choice this cannot read.
        Ok(meta) if meta.file_type().is_symlink() => match std::fs::metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            _ => Err(unavailable(std::io::ErrorKind::PermissionDenied.into())),
        },
        Ok(meta) => version(&meta),
    }
}

/// Keep the stamp and bytes of one open file together, including at startup.
pub fn read_stamped(os: &dyn Os, path: &Path) -> Result<(Map, Stamp), SettingsError> {
    read_open(os, path, false, |path| car_machine::pyfile::open(path))
}

/// Power requires a readable list before ordinary field coercion can replace it with defaults.
pub fn read_for_power(os: &dyn Os, path: &Path) -> Result<Map, SettingsError> {
    read_checked(os, path, true, true, None, |p| car_machine::pyfile::open(p)).map(|(map, _)| map)
}

pub(super) fn read_open(
    os: &dyn Os,
    path: &Path,
    editing: bool,
    open: impl FnOnce(&Path) -> std::io::Result<std::fs::File>,
) -> Result<(Map, Stamp), SettingsError> {
    read_checked(os, path, editing, false, None, open)
}

fn read_checked(
    os: &dyn Os,
    path: &Path,
    editing: bool,
    power: bool,
    history: Option<&mut Map>,
    open: impl FnOnce(&Path) -> std::io::Result<std::fs::File>,
) -> Result<(Map, Stamp), SettingsError> {
    if stamp(path)?.is_none() {
        return Ok((defaults(), None));
    }
    if os.is_symlink(path) {
        return Err(unavailable(std::io::ErrorKind::PermissionDenied.into()));
    }
    // A failure after a successful lookup (even a disappearance) is retried next tick.
    let file = open(path).map_err(unavailable)?;
    let meta = file.metadata().map_err(unavailable)?;
    let stamp = version(&meta)?;
    let bytes = bounded_bytes(file, meta.len())?;
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Err(SettingsError::Unreadable {
            reason: "UnicodeDecodeError".into(),
            transient: false,
        });
    };
    let raw = match car_machine::compat::loads(text) {
        Ok(raw) => raw,
        Err(car_machine::compat::LoadsError::Value) => {
            return Err(SettingsError::Unreadable {
                reason: "JSONDecodeError".into(),
                transient: false,
            });
        }
        Err(car_machine::compat::LoadsError::IntTooLong) => {
            return Err(SettingsError::Unreadable {
                reason: "ValueError".into(),
                transient: false,
            });
        }
        // F4 (AUDIT-v0628): a file nested past the JSON depth is an unreadable file, as any other damaged one - where
        // v0.6.26 let a RecursionError out of `read`, so `load` raised and the watcher could not start on it.
        Err(car_machine::compat::LoadsError::Recursion) => {
            return Err(SettingsError::Unreadable {
                reason: "RecursionError".into(),
                transient: false,
            });
        }
    };
    if power
        && !matches!(&raw, Value::Object(map) if map.get(homes::FIELD).is_none_or(|v| homes::well_formed(os,v)))
    {
        return Err(unavailable(std::io::ErrorKind::InvalidData.into()));
    }
    if editing
        && let Value::Object(map) = &raw
        && let Some(Value::Int(v)) = map.get("config_version")
        && !v.to_string().starts_with('-')
        && v.as_i64().is_none_or(|n| n > CONFIG_VERSION)
    {
        return Err(SettingsError::refused(
            "the settings file is from a newer version".to_owned(),
        ));
    }
    if let Some(stored) = history
        && let Value::Object(raw) = &raw
    {
        // Preserve even obsolete switches that the current schema never writes.
        for field in FIELDS {
            if products::THIS.usage(field) != products::Use::Active
                && let Some(value) = raw.get(field.name)
            {
                stored.insert(Str::lit(field.name), value.clone());
            }
        }
    }
    let values = coerce(os, &Value::Object(migrate(&raw)));
    Ok((values, stamp))
}

// Inactive fields belong to the file only. Returning them from read or kept would also
// make them available to engine selection and continuation policy.
fn historical(raw: &Map) -> impl Iterator<Item = (&'static Field, &Value)> {
    FIELDS
        .iter()
        .filter(|field| products::THIS.usage(field) == products::Use::Historical)
        .filter_map(|field| raw.get(field.name).map(|value| (field, value)))
}

/// Only products with inactive fields need a separate map for the file.
pub(super) fn for_file(os: &dyn Os, raw: &Value, live: &Map) -> Option<Map> {
    if !FIELDS
        .iter()
        .any(|f| products::THIS.usage(f) != products::Use::Active)
    {
        return None;
    }
    let mut stored = live.clone();
    if let Value::Object(raw) = raw {
        stored.extend(historical(raw).map(|(field, value)| {
            let value = storable(coerce_field(os, field, value), field.default.value());
            (Str::lit(field.name), value)
        }));
    }
    Some(stored)
}

/// What the file already holds of the inactive fields, as it is written there: the caller holds the save lock. An
/// incomplete read must never discard a previous choice.
pub(super) fn history(os: &dyn Os, path: &Path, backed_up: bool) -> Result<Map, SettingsError> {
    let mut prior = Map::new();
    match read_checked(os, path, !backed_up, false, Some(&mut prior), |p| {
        car_machine::pyfile::open(p)
    }) {
        Ok(_) => {}
        // Only an explicit reset with a complete backup may replace damaged settings.
        Err(SettingsError::Unreadable {
            transient: false, ..
        }) if backed_up => {}
        Err(error) => return Err(error),
    }
    Ok(prior)
}

fn bounded_bytes(reader: impl std::io::Read, size: u64) -> Result<Vec<u8>, SettingsError> {
    use std::io::Read;
    let too_large = || SettingsError::Unreadable {
        reason: "too_large".into(),
        transient: false,
    };
    if size > MAX_SETTINGS_BYTES {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    reader
        .take(MAX_SETTINGS_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(unavailable)?;
    if bytes.len() as u64 > MAX_SETTINGS_BYTES {
        return Err(too_large());
    }
    Ok(bytes)
}

#[cfg(test)]
mod read_tests {
    use super::*;

    #[test]
    fn lacks_preserves_inactive_fields_only_on_disk() {
        let product = include!("../../../car-brand/src/product.in");
        if product.id != "antigravity" {
            return;
        }
        let path = std::env::temp_dir().join(format!("car-lacks-{}.json", std::process::id()));
        let raw = r#"{"config_version":1,"codex_exe":"old","codex_homes":[{"alias":"Saved","path":"D:/saved"}],"home_suggestions":false,"home_suggestions_dismissed":["old"],"allow_agent_created_threads":true}"#;
        std::fs::write(&path, raw).unwrap();
        let edit = car_machine::compat::loads(r#"{"recover_timeout":false}"#).unwrap();
        let active = update(&Plain, &path, &edit).unwrap();
        let bytes = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let Value::Object(ref saved) = car_machine::compat::loads(&bytes).unwrap() else {
            panic!()
        };
        let Value::Object(ref original) = car_machine::compat::loads(raw).unwrap() else {
            panic!()
        };
        assert_eq!(saved.get("recover_timeout"), Some(&Value::Bool(false)));
        for (name, value) in original {
            if name.as_str() != Some("config_version") {
                assert!(!active.contains_key(name));
                assert_eq!(saved.get(name), Some(value), "{name:?}");
            }
        }
    }

    struct Plain;
    impl Os for Plain {
        fn is_symlink(&self, _: &Path) -> bool {
            false
        }
        fn is_junction(&self, _: &Path) -> bool {
            false
        }
        fn normcase(&self, text: &[u16]) -> Vec<u16> {
            text.to_vec()
        }
        fn abspath(&self, text: &[u16]) -> Vec<u16> {
            text.to_vec()
        }
        fn resolve(&self, text: &[u16]) -> Result<Vec<u16>, &'static str> {
            Ok(text.to_vec())
        }
    }

    #[test]
    fn the_stamp_is_the_opened_versions_even_when_the_name_now_points_elsewhere() {
        let root =
            std::env::temp_dir().join(format!("car-v0629-fixr4-version-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("settings.json");
        let old = root.join("original");
        std::fs::write(&path, br#"{"recover_timeout":true}"#).unwrap();
        let before = std::fs::metadata(&path).unwrap();
        let (values, stamp) = read_open(&Plain, &path, false, |path| {
            let opened = std::fs::File::open(path)?;
            std::fs::rename(path, &old)?;
            std::fs::write(path, br#"{"recover_timeout":false}"#)?;
            Ok(opened)
        })
        .unwrap();
        let next = read_stamped(&Plain, &path).unwrap();
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(values.get("recover_timeout"), Some(&Value::Bool(true)));
        assert_eq!(stamp, Some((before.modified().unwrap(), before.len())));
        assert_ne!(stamp, next.1);
        assert_eq!(next.0.get("recover_timeout"), Some(&Value::Bool(false)));
    }

    #[test]
    fn growth_after_the_handle_check_stops_at_the_first_byte_over() {
        use std::io::Read;
        let mut growing = std::io::repeat(b' ').take(MAX_SETTINGS_BYTES + 100);
        assert!(
            matches!(bounded_bytes(&mut growing, 2), Err(SettingsError::Unreadable {reason, transient:false}) if reason=="too_large")
        );
        assert_eq!(growing.limit(), 99);
    }

    #[test]
    fn a_larger_replacement_is_refused_on_the_handle() {
        let path =
            std::env::temp_dir().join(format!("car-v0629-fixr4-read-{}.json", std::process::id()));
        std::fs::write(&path, "{}").unwrap();
        let answer = read_open(&Plain, &path, false, |path| {
            let mut data = br#"{"observe_only":false}"#.to_vec();
            data.resize(MAX_SETTINGS_BYTES as usize + 1, b' ');
            std::fs::write(path, data)?;
            car_machine::pyfile::open(path)
        });
        std::fs::remove_file(&path).unwrap();
        assert!(
            matches!(answer, Err(SettingsError::Unreadable {ref reason, transient:false}) if reason=="too_large")
        );
    }
}
