use super::*;

fn zip() -> Vec<u8> {
    fixture::ZIP
        .lines()
        .flat_map(|line| line.as_bytes().as_chunks::<2>().0)
        .map(|b| u8::from_str_radix(std::str::from_utf8(b).unwrap(), 16).unwrap())
        .collect()
}
fn verified(data: &[u8]) -> Verified<'_> {
    Verified::check(data, data.len(), &car_platform::paths::sha256_hex(data)).unwrap()
}
fn readable(data: &[u8]) -> bool {
    verified(data)
        .archive()
        .is_ok_and(|a| a.entries().iter().all(|e| e.contents().is_ok()))
}
fn unique() -> String {
    format!(
        "car-v0629-w4a-{}",
        car_platform::random::token_hex(8).unwrap()
    )
}

#[test]
fn unpacking_is_the_plans_first_and_only_announcement() {
    let data = zip();
    let name = unique();
    let temp = std::env::temp_dir();
    let archive = "CodexAutoResume-v0.6.29-win-x64.zip";
    let mut events = vec![];
    let mut hear = |d| events.push(d);
    let mut out = Output {
        confirmation: None,
        send: &|_, _| panic!(),
        hear: Some(&mut hear),
        log: None,
    };
    let c = Carried {
        name: archive,
        bytes: verified(&data),
    };
    assert_eq!(
        c.extract(&temp, &name, &Route::Window, &mut out, |_, _| 0),
        0
    );
    #[cfg(not(car_product_file))]
    {
        let scenes = include_str!("../../../../../../scripts/build/motion/install-scenes.json")
            .parse::<car_ui::render_job::Json>()
            .unwrap();
        let lines = scenes["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e["line"].as_str())
            .filter(|s| s.contains("unpacking "))
            .collect::<Vec<_>>();
        assert_eq!(lines, [scenes["events"][0]["line"].as_str().unwrap()]);
        let prefix = lines[0]
            .split_once(" into ")
            .unwrap()
            .0
            .replace("${archive}", archive)
            .replace("Codex Auto Resume", car_brand::names::NAME);
        let expected = format!("{prefix} into {}", temp.join(name).display());
        assert!(matches!(events.first(),Some(Delivery::Line(line)) if *line==expected));
    }
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e,Delivery::Line(line) if line.contains("unpacking ")))
            .count(),
        1
    );
}

#[test]
fn digest_precedes_the_zip_and_the_checked_bytes_are_unpacked() {
    let mut data = zip();
    let verified = Verified::check(&data, data.len(), fixture::SHA).unwrap();
    let archive = verified.archive().unwrap();
    // The fixed ZIP fixture contains only the original plugin manifest.
    assert_eq!(
        archive.version(),
        if car_brand::names::PAYLOAD_MANIFEST == "payload/app/.codex-plugin/plugin.json" {
            "0.6.29"
        } else {
            ""
        }
    );
    assert_eq!(archive.edition(), crate::Edition::Standard);
    assert_eq!(archive.entries().len(), 5);
    let temp = std::env::temp_dir();
    let name = unique();
    let mut events = vec![];
    let mut hear = |d| events.push(d);
    let mut output = Output {
        confirmation: None,
        send: &|_, _| panic!("unexpected bytes"),
        hear: Some(&mut hear),
        log: None,
    };
    let carrier = Carried {
        name: "sample.zip",
        bytes: verified,
    };
    let code = carrier.extract(&temp, &name, &Route::Window, &mut output, |folder, _| {
        assert_eq!(folder, temp.join(&name));
        assert_eq!(
            std::fs::read(folder.join("Install.cmd")).unwrap(),
            b"@exit /b 19\r\n"
        );
        assert_eq!(
            std::fs::read_to_string(folder.join("tree/notes.rs")).unwrap(),
            include_str!("../notes.rs").replace("\r\n", "\n")
        );
        assert_eq!(std::fs::read(folder.join("random")).unwrap().len(), 1024);
        19
    });
    assert_eq!(code, 19);
    assert!(!temp.join(name).exists());
    assert_eq!(
        events
            .iter()
            .filter_map(|d| if let Delivery::Unpacked(n) = d {
                Some(*n)
            } else {
                None
            })
            .collect::<Vec<_>>(),
        [0., 0.2, 0.4, 0.6, 0.8, 1.]
    );
    assert!(Verified::check(&data, data.len() + 1, fixture::SHA).is_err());
    data[0] ^= 1;
    assert!(Verified::check(&data, data.len(), fixture::SHA).is_err());
}

#[test]
fn every_truncation_wrong_lengths_crc_and_too_many_entries_fail() {
    let data = zip();
    assert!(readable(&data));
    for n in 0..data.len() {
        assert!(!readable(&data[..n]), "{n}")
    }
    let central = data.windows(4).position(|v| v == b"PK\x01\x02").unwrap();
    let end = data.len() - 22;
    for field in [4, 8, 10, 20, 24, 28, 30, 32, 34, 42] {
        let mut bad = data.clone();
        bad[central + field] ^= 0xff;
        assert!(!readable(&bad), "central {field}");
    }
    for field in [4, 8, 10, 12, 16] {
        let mut bad = data.clone();
        bad[end + field..end + field + 4].fill(0xff);
        assert!(!readable(&bad), "end {field}");
    }
    for (at, value) in [(14, 0), (22, 1), (22, 14), (22, u32::MAX - 1)] {
        let mut bad = data.clone();
        for n in [at, central + at + 2] {
            bad[n..n + 4].copy_from_slice(&value.to_le_bytes())
        }
        assert!(!readable(&bad), "local and central {at} {value}");
    }
}

#[test]
fn hooks_remove_the_folder_even_on_bad_paths_and_never_install() {
    let mut data = zip();
    let temp = std::env::temp_dir();
    let name = unique();
    for (i, expected) in [0, NOT_UNPACKED].into_iter().enumerate() {
        if i > 0 {
            for at in 0..data.len() {
                if data[at..].starts_with(b"Install.cmd") {
                    data[at..at + 11].copy_from_slice(b"../file.cmd")
                }
            }
        }
        let mut refused = vec![];
        let mut hear = |d| refused.push(d);
        let mut output = Output {
            confirmation: None,
            send: &|_, _| panic!("unexpected bytes"),
            hear: Some(&mut hear),
            log: None,
        };
        let code = Carried {
            name: "sample.zip",
            bytes: verified(&data),
        }
        .extract(
            &temp,
            &name,
            &Route::Into(name.clone()),
            &mut output,
            |_, _| panic!("hook launched"),
        );
        assert_eq!(code, expected);
        assert!(!temp.join(&name).exists());
    }
}

#[test]
fn a_live_script_keeps_its_folder_and_a_collision_keeps_its_contents() {
    let data = zip();
    let archive = Carried {
        name: "sample.zip",
        bytes: verified(&data),
    };
    let temp = std::env::temp_dir();
    let dir = Folder::fresh(&temp, &unique()).unwrap();
    let mut hear = |_| {};
    let mut out = Output::hearing(&mut hear);
    let name = unique();
    let run = |out: &mut Output<'_>| {
        archive.extract(&dir.path, &name, &Route::Window, out, |_, _| {
            crate::STILL_RUNNING
        })
    };
    assert_eq!(run(&mut out), crate::STILL_RUNNING);
    let file = dir.path.join(&name).join("Install.cmd");
    assert!(file.is_file());
    assert_eq!(run(&mut out), NO_FOLDER);
    assert_eq!(std::fs::read(file).unwrap(), b"@exit /b 19\r\n");
}

#[test]
fn zlib_stream_and_independent_digests() {
    // The recorded fixture always runs. Set the directory to the output
    // of tests/zip_vectors.py <directory> for large, multi-block ZIPs.
    let data = zip();
    assert!(readable(&data));
    let Some(path) = std::env::var_os("CAR_INSTALLER_TEST_VECTORS") else {
        return;
    };
    let root = Path::new(&path);
    let data = std::fs::read(root.join("car-v0629-w4a-stream.zip")).unwrap();
    let text = std::fs::read_to_string(root.join("car-v0629-w4a-stream.sha")).unwrap();
    let mut checks = text.lines();
    let verified = Verified::check(&data, data.len(), checks.next().unwrap()).unwrap();
    let archive = verified.archive().unwrap();
    assert!(archive.entries().len() >= 20);
    for entry in archive.entries() {
        let decoded = entry.contents().unwrap();
        assert_eq!(
            car_platform::paths::sha256_hex(&decoded),
            checks.next().unwrap(),
            "{}",
            entry.name
        );
    }
    assert!(checks.next().is_none());
}

#[test]
fn only_an_interactive_stop_can_wait_or_show_a_message() {
    for arg in [
        None,
        Some(Route::Silent),
        Some(Route::Modules),
        Some(Route::Into("test".into())),
    ] {
        assert_eq!(
            on_stop(arg.as_ref(), || panic!("asked for a console")),
            Stop::Return
        );
    }
    for (count, action) in [
        (0, Stop::Tell),
        (1, Stop::Enter),
        (2, Stop::Return),
        (99, Stop::Return),
    ] {
        assert_eq!(on_stop(Some(&Route::Window), || count), action);
    }
}

#[test]
fn marked_silent_is_still_silent_and_never_a_hook() {
    let mut args = vec!["--outside".to_owned(), "-Silent".into(), "--outside".into()];
    assert!(take_marker(&mut args));
    assert_eq!(args, ["-Silent"]);
    assert_eq!(route(&args), Some(Route::Silent));
    assert!(!take_marker(&mut args));
}
#[test]
fn switches_hooks_and_exit_codes_are_disjoint() {
    let parse = |args: &[&str]| route(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(parse(&[]), Some(Route::Window));
    assert_eq!(
        parse(&["-sIlEnT", "word-3", "-Uninstall"]),
        Some(Route::Silent)
    );
    assert_eq!(
        parse(&["-AllowEditionChange", "-PluginName", "plugin-name"]),
        Some(Route::Window)
    );
    assert_eq!(parse(&["--loaded-modules"]), Some(Route::Modules));
    assert_eq!(
        parse(&["--unpack-into", "plain-2"]),
        Some(Route::Into("plain-2".into()))
    );
    for bad in [
        "-", "--", "a&b", "|", "a b", "a/b", "..", "%TEMP%", "\"", "A_", "한글",
    ] {
        assert!(parse(&[bad, "-Silent"]).is_none());
        assert!(parse(&["--unpack-into", bad]).is_none());
    }
    assert!(!name(&"s".repeat(65)));
    assert!(name(&"s".repeat(64)));
    assert!(parse(&["--loaded-modules", "extra"]).is_none());
    assert!(parse(&["-Unknown"]).is_none());
    assert_eq!(
        [
            UNGUARDED,
            CONFIGURED,
            ARGUMENTS,
            DAMAGED,
            NO_FOLDER,
            NOT_UNPACKED,
            NOT_STARTED,
            crate::CANCELLED
        ],
        [40, 41, 42, 43, 44, 45, 46, 47]
    );
    assert_eq!(
        modules_json(&["a\\b\"c\n".into()]),
        "[\"a\\\\b\\\"c\\u000a\"]\n"
    );
}

#[test]
fn stops_in_order_before_reading_the_resource_or_opening_a_folder() {
    let never = || panic!("archive requested");
    let dll = checked(false, Ok(()), || panic!("checked config"), None, never);
    assert_eq!(dll.err(), Some((40, NO_DLLS.into())));
    let late = checked(
        true,
        Err("dcomp.dll".into()),
        || panic!("checked config"),
        None,
        never,
    );
    let (code, msg) = late.err().unwrap();
    assert_eq!(code, 40);
    assert!(msg.contains("dcomp.dll"));
    let cfg = checked(
        true,
        Ok(()),
        || Some("setup.exe.config".into()),
        None,
        never,
    );
    let (code, msg) = cfg.err().unwrap();
    assert_eq!(code, 41);
    assert!(msg.contains("setup.exe.config"));
    let args = checked(true, Ok(()), || None, None, never);
    assert_eq!(args.err(), Some((42, REFUSED.into())));
    for route in [
        Route::Window,
        Route::Silent,
        Route::Modules,
        Route::Into("test".into()),
    ] {
        let archive = checked(true, Ok(()), || None, Some(&route), || None);
        assert_eq!(archive.err(), Some((43, BAD_DIGEST.into())));
        let bytes = zip();
        let ready = checked(
            true,
            Ok(()),
            || None,
            Some(&route),
            || {
                Some(Carried {
                    name: "test.zip",
                    bytes: verified(&bytes),
                })
            },
        )
        .unwrap();
        assert_eq!(ready.0, &route);
        assert_eq!(ready.1.bytes.archive().unwrap().entries().len(), 5);
    }
}

#[test]
fn only_the_file_beside_the_program_trips_the_config_guard() {
    let dir = Folder::fresh(&std::env::temp_dir(), &unique()).unwrap();
    let exe = dir.path.join("test.exe");
    assert_eq!(config(&exe), None);
    std::fs::write(dir.path.join("test.exe.config"), "").unwrap();
    assert_eq!(config(&exe).as_deref(), Some("test.exe.config"));
    assert_eq!(config(&dir.path.join("other.exe")), None);
}

#[test]
fn disk_log_omits_counts_and_records_the_actual_outcome() {
    let dir = Folder::fresh(&std::env::temp_dir(), &unique()).unwrap();
    let path = dir.path.join(car_brand::names::SETUP_LOG);
    std::fs::write(&path, "old".repeat(999)).unwrap();
    let mut out = Output {
        confirmation: None,
        send: &|_, _| panic!("unexpected bytes"),
        hear: Some(&mut |_| {}),
        log: fresh_log(&dir.path),
    };
    out.line("progress: copy 1/2");
    out.line("한글");
    out.ended(7);
    drop(out);
    let content = std::fs::read_to_string(&path).unwrap();
    assert_eq!(dir.path.read_dir().unwrap().count(), 1);
    assert_eq!(content, "한글\r\nThe installer ended with code 7.\r\n");
}

#[test]
fn each_window_run_leaves_only_its_own_log_with_both_streams_and_the_exit_code() {
    let dir = Folder::fresh(&std::env::temp_dir(), &unique()).unwrap();
    let bytes = zip();
    let carrier = Carried {
        name: "sample.zip",
        bytes: verified(&bytes),
    };
    for _ in 0..2 {
        let mut lines = Vec::new();
        let mut hear = |delivery| {
            if let Delivery::Line(line) = delivery {
                lines.push(line);
            }
        };
        let mut out = Output {
            log: fresh_log(&dir.path),
            ..Output::hearing(&mut hear)
        };
        let code = carrier.extract(
            &dir.path,
            &unique(),
            &Route::Window,
            &mut out,
            crate::install::stand_in::window_script,
        );
        out.ended(code);
        drop(out);
        assert_eq!(code, 7);
        assert!(lines.iter().any(|s| s == "progress: files 1/2"));
        assert_eq!(dir.path.read_dir().unwrap().count(), 1);
        let log = std::fs::read_to_string(dir.path.join(car_brand::names::SETUP_LOG)).unwrap();
        let mut records = log.lines();
        assert!(records.next().unwrap().starts_with(concat!(
            car_brand::product_text!(name),
            " setup: unpacking sample.zip into "
        )));
        assert_eq!(
            records.collect::<Vec<_>>(),
            [
                "said by Install.cmd",
                "args=[-SkipStartup -Silent]",
                "on its error stream",
                "The installer ended with code 7.",
            ]
        );
    }
}

#[test]
fn silent_stops_cannot_ask_for_input_or_show_a_dialog() {
    for args in [
        vec!["-sIlEnT"],
        vec!["-Uninstall", "-Purge", "-Silent"],
        vec!["-Silent", "-SkipStartup"],
        vec!["-Silent", "-Other"],
    ] {
        let choice = route(&args.into_iter().map(String::from).collect::<Vec<_>>());
        assert_eq!(choice, Some(Route::Silent));
        assert_eq!(
            on_stop(choice.as_ref(), || panic!("prompted")),
            Stop::Return
        );
    }
    let source = include_str!("../carrier.rs");
    assert_eq!(source.matches("io::stdin()").count(), 1);
    assert_eq!(source.matches("setup::tell(").count(), 1);
    assert!(source.contains("match on_stop(route.as_ref(), setup::console_processes)"));
    assert!(source.contains("Err((code, text)) => return stop(code, &text)"));
}

#[test]
fn the_linked_manifest_and_setup_paths_require_only_user_rights() {
    let resource = include_bytes!(concat!(env!("OUT_DIR"), "/window.res"));
    let manifest = include_str!("../../setup.manifest")
        .replace(
            "CodexAutoResume.Setup",
            car_brand::names::APP_MANIFEST_SETUP,
        )
        .replace("\r\n", "\n")
        .replace('\n', "\r\n");
    assert_eq!(manifest.matches("requestedExecutionLevel").count(), 1);
    assert!(manifest.contains(r#"<requestedExecutionLevel level="asInvoker" uiAccess="false" />"#));
    assert_eq!(
        resource
            .windows(manifest.len())
            .filter(|&w| w == manifest.as_bytes())
            .count(),
        1
    );

    for source in [
        include_str!("../carrier.rs"),
        include_str!("../install.rs"),
        include_str!("../window.rs"),
        include_str!("../flow.rs"),
        include_str!("../remove.rs"),
        include_str!("../live.rs"),
        include_str!("../handover.rs"),
        include_str!("../dashboard.rs"),
        include_str!("../install/shortcut.rs"),
        include_str!("../live/delivery.rs"),
        include_str!("../live/answers.rs"),
        include_str!("../live/visibility.rs"),
        &include_str!("../start.rs").replace(r#""RunAsInvoker""#, ""),
        include_str!("../look.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap(),
        include_str!("../bin/car-setup-carrier.rs"),
        include_str!("../folder.rs"),
        include_str!("../runner.rs"),
        include_str!("../archive.rs"),
        include_str!("../native.rs"),
    ] {
        let lower = source.to_ascii_lowercase();
        for api in [
            "hklm",
            "localmachine",
            "hkey_local_machine",
            "runas",
            "requireadministrator",
            "reqwest",
            "winhttp",
            "wininet",
            "tcpstream",
            "udpsocket",
            "std::net",
            "regsetvalue",
            "regcreatekey",
            "shellexecute",
            "command::new",
        ] {
            assert!(!lower.contains(api), "{api}");
        }
    }
    let source = include_str!("../install.rs")
        .split("#[cfg(test)]")
        .next()
        .unwrap();
    assert_eq!(source.matches("SystemStarter.launch(").count(), 1);
    assert!(source.contains("Spawn::install_cmd(folder, args)"));
}
