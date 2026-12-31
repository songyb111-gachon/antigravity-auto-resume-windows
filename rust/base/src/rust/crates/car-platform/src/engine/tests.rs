use std::path::PathBuf;
use std::time::Duration;

use super::*;
use crate::spawn::{Spawn, Starter, SystemStarter};

/// A scratch folder of this account's alone - the temporary one may be open to more - with an `engine.exe` in it, and
/// then open to what `grants` gives (icacls' own words).
struct Scratch(PathBuf);
impl Scratch {
    fn new(grants: &[&str]) -> Scratch {
        let token = crate::random::token_hex(8).unwrap();
        let folder = std::env::temp_dir().join(format!("car-engine-{token}"));
        std::fs::create_dir(&folder).unwrap();
        assert!(crate::restart::private_folder(
            &folder,
            &user_sid().unwrap()
        ));
        give(&folder, grants);
        std::fs::write(folder.join("engine.exe"), "as it was read").unwrap();
        Scratch(folder)
    }
    fn engine(&self) -> String {
        self.0.join("engine.exe").to_string_lossy().into_owned()
    }
    /// What another account that may change the folder does: another program put in the engine's place.
    fn swapped(&self) -> bool {
        let other = self.0.join("other.exe");
        std::fs::write(&other, "another program").unwrap();
        std::fs::rename(&other, self.0.join("engine.exe")).is_ok()
    }
}
/// `grants` on `folder`.
fn give(folder: &Path, grants: &[&str]) {
    let icacls = crate::setup::system_directory().unwrap().join("icacls.exe");
    for grant in grants {
        let words = [
            &icacls.to_string_lossy(),
            &folder.to_string_lossy(),
            "/grant",
            grant,
        ];
        let done = SystemStarter.run(&Spawn::new(words), Duration::from_secs(60));
        assert_eq!(done.unwrap(), 0, "{grant}");
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
const EVERYONE_CHANGES: &str = "*S-1-1-0:(OI)(CI)(M)";

#[test]
fn an_engine_others_can_change_is_read_again_and_held_until_it_is_started() {
    let scratch = Scratch::new(&[EVERYONE_CHANGES]);
    let engine = scratch.engine();
    assert!(!private_image(Path::new(&engine)));
    let read = std::cell::Cell::new(0);
    let ready = held(&engine, false, &|path| {
        read.set(read.get() + 1);
        // Even while its signature is being read.
        assert!(!scratch.swapped());
        std::fs::read_to_string(path).unwrap() == "as it was read"
    });
    let ready = ready.unwrap();
    assert_eq!(read.get(), 1);
    assert!(!scratch.swapped());
    assert!(std::fs::write(&engine, "another program").is_err());
    assert!(std::fs::remove_file(&engine).is_err());
    assert!(std::fs::rename(&scratch.0, scratch.0.with_extension("moved")).is_err());
    assert_eq!(std::fs::read_to_string(&engine).unwrap(), "as it was read");
    drop(ready);
    // Started: its file is its own again. What is put there now is asked of before the next start, and is no engine.
    assert!(scratch.swapped());
    let refused = held(&engine, false, &|path| {
        std::fs::read_to_string(path).unwrap() == "as it was read"
    });
    let Err(SpawnError::Os(refused)) = refused else {
        panic!("the other program was let through");
    };
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
    // One who has it open to write it is not started beside.
    let writing = File::options().write(true).open(&engine).unwrap();
    assert!(held(&engine, false, &|_| true).is_err());
    drop(writing);
}

#[test]
fn an_engine_nobody_else_can_change_is_neither_read_nor_held() {
    // As the official folder is here: another account may read it. One that may only add folders beside it, too.
    for grants in [&["*S-1-1-0:(OI)(CI)(RX)"][..], &["*S-1-1-0:(AD)"]] {
        let scratch = Scratch::new(grants);
        let ready = held(&scratch.engine(), false, &|_| {
            panic!("its signature was read")
        });
        assert!(ready.unwrap().0.is_none());
        assert!(scratch.swapped());
    }
    // What cannot be told is started as it was.
    for name in ["engine.exe", r"X:\no such folder\engine.exe"] {
        assert!(
            held(name, false, &|_| panic!("{name}"))
                .unwrap()
                .0
                .is_none()
        );
    }
}

#[test]
fn a_folder_others_can_put_another_in_the_place_of_is_looked_for_up_to_the_root() {
    let everyone = |rights: &str| format!("*S-1-1-0:({rights})");
    // What all may do to the folder two above the engine's and to the one above it, and whether that is enough to have
    // another folder where the engine's was.
    let cases = [
        ("RX", "RX", false),
        ("AD", "RX", false),
        ("RX", "DE", false),
        ("AD", "DE", true),
        ("DC", "RX", true),
        ("RX", "DC", true),
        ("WDAC", "RX", true),
        ("RX", "WO", true),
    ];
    for (upper, lower, others) in cases {
        let scratch = Scratch::new(&[&everyone(upper)]);
        let (above, folder) = (scratch.0.join("above"), scratch.0.join(r"above\bin"));
        std::fs::create_dir_all(&folder).unwrap();
        for each in [&folder, &above] {
            assert!(crate::restart::private_folder(each, &user_sid().unwrap()));
        }
        give(&above, &[&everyone(lower)]);
        let engine = folder.join("engine.exe");
        std::fs::write(&engine, "as it was read").unwrap();
        let read = std::cell::Cell::new(false);
        let ready = held(&engine.to_string_lossy(), false, &|_| {
            read.set(true);
            true
        });
        assert_eq!(read.get(), others, "{upper} above {lower}");
        let moved = std::fs::rename(&above, scratch.0.join("moved")).is_ok();
        assert_eq!(moved, !others, "{upper} above {lower}: moved");
        drop(ready);
    }
}

#[test]
fn who_can_change_a_file_is_judged_by_the_rights_that_are_left() {
    const OWN: &str = "S-1-5-21-1-2-3-1001";
    const USERS: &str = "S-1-5-11";
    let ace = |kind, sid: &str, mask| Ace {
        kind,
        conditional: false,
        inherit_only: false,
        sid: sid.into(),
        mask,
    };
    let security = |entries: Vec<Ace>| Security {
        owner: OWN.into(),
        level: SECURITY_MANDATORY_MEDIUM_RID,
        entries: Some(entries),
    };
    let (allows, refuses) = (Kind::Allows, Kind::Refuses);
    let modify = 0x0013_01BF;
    let judge = |entries| others_have(&security(entries), OWN, FILE);
    assert!(judge(vec![ace(allows, USERS, modify)]));
    assert!(judge(vec![ace(allows, USERS, GENERIC_WRITE.0)]));
    assert!(
        judge(vec![ace(allows, "S-1-15-2-1", modify)]),
        "an app of lower rights"
    );
    assert!(!judge(vec![ace(allows, USERS, 0x0012_00A9)]));
    for own in [
        OWN,
        "S-1-5-18",
        "S-1-5-32-544",
        TRUSTED_INSTALLER,
        "S-1-5-5-0-77",
    ] {
        assert!(!judge(vec![ace(allows, own, 0x001F_01FF)]), "{own}");
    }
    // Refused first, to them or to all; refused after it was given, or to another, it is not.
    assert!(!judge(vec![
        ace(refuses, USERS, modify),
        ace(allows, USERS, modify)
    ]));
    assert!(!judge(vec![
        ace(refuses, EVERYONE, modify),
        ace(allows, USERS, modify)
    ]));
    assert!(judge(vec![
        ace(allows, USERS, modify),
        ace(refuses, USERS, modify)
    ]));
    assert!(judge(vec![
        ace(refuses, OWN, modify),
        ace(allows, USERS, modify)
    ]));
    let below = Ace {
        inherit_only: true,
        ..ace(allows, USERS, modify)
    };
    assert!(!judge(vec![below]), "only of what is made in it");
    let other = |owner: &str, level| Security {
        owner: owner.into(),
        level,
        entries: Some(vec![]),
    };
    assert!(
        others_have(&other("S-1-5-21-1-2-3-1002", 0x2000), OWN, FILE),
        "its owner"
    );
    assert!(others_have(&other(OWN, 0x1000), OWN, FILE), "a low label");
    assert!(!others_have(&other(TRUSTED_INSTALLER, 0x2000), OWN, FILE));
    let unknown = Security {
        entries: None,
        ..other(OWN, 0x2000)
    };
    assert!(others_have(&unknown, OWN, FILE), "a list not to be judged");
}

#[test]
fn the_usual_folders_above_an_engine_are_nobody_elses() {
    const OWN: &str = "S-1-5-21-1-2-3-1001";
    const SIGNED_IN: &str = "S-1-5-11";
    const USERS: &str = "S-1-5-32-545";
    const APP: &str = "S-1-15-3-1-2-3-4-5-6-7";
    let (read, modify, all) = (0x0012_00A9, 0x0013_01BF, 0x001F_01FF);
    let place = |owner: &str, allowed: &[(&str, u32)]| {
        let entries = allowed.iter().map(|(sid, mask)| Ace {
            kind: Kind::Allows,
            conditional: false,
            inherit_only: false,
            sid: (*sid).into(),
            mask: *mask,
        });
        Some(Security {
            owner: owner.into(),
            level: SECURITY_MANDATORY_MEDIUM_RID,
            entries: Some(entries.collect()),
        })
    };
    let windows = |allowed: &[(&str, u32)]| place(TRUSTED_INSTALLER, allowed);
    let own = |allowed: &[(&str, u32)]| place(OWN, allowed);
    let judge = |above: &[Option<Security>]| others_can_put_another(above, OWN);
    // `C:\`, where who signed in may make folders, and another drive's root, which they may change.
    let system = windows(&[(USERS, read), (SIGNED_IN, ADD_FOLDER)]);
    let other = place("S-1-5-18", &[(USERS, read), (SIGNED_IN, modify)]);
    let programs = windows(&[(USERS, read), ("S-1-15-2-1", read)]);
    assert!(!judge(&[programs, system.clone()]));
    let local = own(&[(OWN, all), (APP, all)]);
    let (profile, users) = (own(&[(OWN, all)]), windows(&[(USERS, read)]));
    assert!(!judge(&[local, profile, users, system.clone()]));
    let mine = || own(&[(OWN, all)]);
    for root in [system, other] {
        assert!(!judge(std::slice::from_ref(&root)));
        assert!(!judge(&[mine(), root.clone()]));
        // A folder somebody made at the root and gave nobody: who signed in may rename it, and make another.
        let made = own(&[(OWN, all), (SIGNED_IN, modify)]);
        assert!(judge(&[mine(), made, root]));
    }
    // Every program's capability is not every program.
    assert!(judge(&[own(&[("S-1-15-2-1", all)])]));
    // What cannot be read is not counted.
    assert!(!judge(&[None, mine()]));
}
