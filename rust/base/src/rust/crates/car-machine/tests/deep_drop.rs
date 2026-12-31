//! Each overflow kills only its own process. Serialize the million-level fixtures.
use car_machine::compat::{LoadsError, loads};
use car_machine::json::{Int, Map, Str, Value};
use std::os::windows::process::CommandExt;
use std::sync::Mutex;

fn isolated(name: &str, case: fn()) {
    const CHILD: &str = "CAR_VALUE_DROP_CASE";
    static SERIAL: Mutex<()> = Mutex::new(());
    if std::env::var(CHILD).as_deref() == Ok(name) {
        std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(case)
            .unwrap()
            .join()
            .unwrap();
        return;
    }
    let _guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--test-threads=1"])
        .env(CHILD, name)
        .creation_flags(0x0800_0000)
        .output()
        .unwrap();
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "{}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

macro_rules! small_stack {
    ($name:ident, $body:block) => {
        #[test]
        fn $name() {
            isolated(stringify!($name), || $body);
        }
    };
}

const LEVELS: usize = 1_000_000;

/// `LEVELS` containers inside each other, built from the inside out (no recursion).
fn deep(kind: u8) -> Value {
    let mut value = Value::Int(Int::from(7));
    for level in 0..LEVELS {
        let as_list = match kind {
            0 => true,
            1 => false,
            _ => level % 2 == 0,
        };
        value = if as_list {
            Value::Array(vec![Value::Null, value])
        } else {
            let mut map = Map::new();
            map.insert(Str::lit("a"), value);
            map.insert(Str::lit("z"), Value::Array(Vec::new()));
            Value::Object(map)
        };
    }
    value
}

small_stack!(ordinary_scope_exit, {
    for kind in 0..3 {
        let _owned = deep(kind);
    }
});

small_stack!(explicit_drop, {
    for kind in 0..3 {
        drop(deep(kind));
    }
});

small_stack!(replace_child, {
    for kind in 0..3 {
        let mut row = [deep(kind)];
        row[0] = Value::Null;
        assert_eq!(row[0], Value::Null);
    }
});

small_stack!(partial_tree, {
    for kind in 0..3 {
        let mut map = Map::new();
        map.insert(Str::lit("key"), Value::Array(vec![deep(kind)]));
        let mut map = Value::Object(map).into_object().unwrap();
        let mut items = map.shift_remove("key").unwrap().into_array().unwrap();
        let _taken = std::mem::take(&mut items);
        assert!(map.is_empty() && items.is_empty());
    }
});

small_stack!(unwind, {
    for kind in 0..3 {
        let tree = deep(kind);
        let error = std::panic::catch_unwind(move || {
            let _owned = tree;
            panic!("with a tree");
        })
        .unwrap_err();
        assert_eq!(error.downcast_ref::<&str>(), Some(&"with a tree"));
    }
});

small_stack!(malformed_after_deep_child, {
    for (open, close) in [("[", "]"), (r#"{"a":"#, "}"), (r#"[{"a":"#, "}]")] {
        let levels = 13000 / close.len();
        let child = format!("{}0{}", open.repeat(levels), close.repeat(levels));
        assert!(loads(&child).is_ok());
        assert!(matches!(
            loads(&format!("[{child},?]")),
            Err(LoadsError::Value)
        ));
    }
});

small_stack!(deep_siblings, {
    let _siblings = Value::Array(vec![deep(0), deep(1), deep(2)]);
});

small_stack!(broad_and_empty, {
    let mut map = Map::new();
    for i in 0..100_000 {
        map.insert(i.to_string().into(), Value::from(i));
    }
    let _tree = Value::Array(vec![
        Value::Object(map),
        Value::Array(Vec::new()),
        Value::Object(Map::new()),
        Value::Array((0..1_000_000).map(Value::from).collect()),
    ]);
});

small_stack!(clone_and_equality_across_threshold, {
    for levels in [255, 256, 257] {
        let mut tree = Value::from(1);
        for _ in 0..levels {
            tree = Value::Array(vec![tree]);
        }
        let mut copy = tree.clone();
        assert!(copy == tree);
        let mut leaf = &mut copy;
        while let Value::Array(items) = leaf {
            leaf = &mut items[0];
        }
        *leaf = Value::Null;
        assert!(copy != tree);
    }
});

small_stack!(
    a_million_levels_are_cloned_compared_and_dropped_on_a_thread_of_one_mebibyte,
    {
        let mut answers = Vec::new();
        for kind in 0..3 {
            let value = deep(kind);
            let copy = value.clone();
            let same = value == copy;
            let mut changed = copy.clone();
            // The innermost 7 becomes 8: equal no more, found only at the bottom.
            let mut at = &mut changed;
            loop {
                at = match at {
                    Value::Array(items) => &mut items[1],
                    Value::Object(map) => &mut map[0],
                    _ => break,
                };
            }
            *at = Value::Int(Int::from(8));
            let differs = value != changed;
            drop(value);
            drop(copy);
            drop(changed);
            answers.push((same, differs));
        }

        assert_eq!(answers, vec![(true, true); 3]);
    }
);
