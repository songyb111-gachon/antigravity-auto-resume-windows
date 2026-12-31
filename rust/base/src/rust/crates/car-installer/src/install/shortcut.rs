use super::*;
#[cfg(test)]
#[path = "finish_tests.rs"]
mod finish_tests;
pub(crate) fn change(root: &Path, change: crate::Shortcut) -> (i32, String) {
    change_with(root, change, &mut launch)
}

fn change_with(root: &Path, change: crate::Shortcut, start: &mut Launch<'_>) -> (i32, String) {
    let core = root.join(car_brand::names::EXE_PATH);
    if !core.is_file() {
        return (1, String::new());
    }
    let mut env: Environment = std::env::vars_os()
        .filter(|(k, _)| !k.eq_ignore_ascii_case(car_brand::names::ENV_PLUGIN_HOME))
        .collect();
    env.push((car_brand::names::ENV_PLUGIN_HOME.into(), root.into()));
    let action = match change {
        crate::Shortcut::Make => "make",
        crate::Shortcut::Remove => "remove",
    };
    let spawn = Spawn::new([core.to_string_lossy().as_ref(), "desktop-shortcut", action])
        .with_program_quoted()
        .with_env(env)
        .with_streams(Stream::Null, Stream::Piped, Stream::Piped);
    let mut text = [Vec::new(), Vec::new()];
    let result = start(&spawn, Wait::Shortcut, &mut |err, bytes| {
        text[usize::from(err)].extend_from_slice(bytes)
    });
    let said = format!(
        "{}\n{}",
        String::from_utf8_lossy(&text[0]),
        String::from_utf8_lossy(&text[1])
    );
    (result.unwrap_or(1), said.trim().to_string())
}

#[test]
fn only_the_installed_core_gets_the_change_and_both_answers_are_heard() {
    let folder = crate::folder::Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-v0629-w4a-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap();
    let root = &folder.path;
    assert_eq!(
        change_with(root, crate::Shortcut::Make, &mut |_, _, _| panic!()).0,
        1
    );
    let bin = root.join("app/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let exe = bin.join(car_brand::names::LAUNCHER);
    std::fs::write(&exe, b"").unwrap();
    for (change, word) in [
        (crate::Shortcut::Make, "make"),
        (crate::Shortcut::Remove, "remove"),
    ] {
        for code in [0, 1, 3] {
            let result = change_with(root, change, &mut |s, wait, write| {
                assert!(wait == Wait::Shortcut);
                assert_eq!(Path::new(&s.argv()[0]), exe);
                assert_eq!(s.argv()[1..], ["desktop-shortcut", word]);
                assert_ne!(s.flags() & 0x08000000, 0);
                assert!(
                    s.env()
                        .unwrap()
                        .contains(&(car_brand::names::ENV_PLUGIN_HOME.into(), root.into()))
                );
                write(false, b"out");
                write(true, b"err");
                Ok(code)
            });
            assert_eq!(result, (code, "out\nerr".to_string()));
        }
    }
}
