//! A guard must agree with the child process even under another names table.
use std::{fs, path::Path};

fn check(dir: &Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            check(&path);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let source = fs::read_to_string(&path).unwrap();
            let mut block = false;
            for (i, line) in source.lines().enumerate() {
                let mut code = line.trim_start();
                while block || code.starts_with("/*") {
                    let Some((_, rest)) = code.split_once("*/") else {
                        block = true;
                        code = "";
                        break;
                    };
                    block = false;
                    code = rest.trim_start();
                }
                // The fixture tables declare the constants, they do not use them.
                let code = code.split_once("//").map_or(code, |(prefix, _)| prefix);
                if code.starts_with("env_car_no_") {
                    continue;
                }
                for literal in code.split('"').skip(1).step_by(2) {
                    let guard = literal.starts_with(concat!("CAR_", "NO_REAL_"))
                        || literal == concat!("CAR_", "NO_POWER_ACTION");
                    assert!(
                        !guard || literal.contains(' '),
                        "{}:{} uses a literal guard",
                        path.display(),
                        i + 1
                    );
                }
            }
        }
    }
}

#[test]
fn tests_use_product_guard_names() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for entry in fs::read_dir(crates).unwrap() {
        let tests = entry.unwrap().path().join("tests");
        if tests.is_dir() {
            check(&tests);
        }
    }
}
