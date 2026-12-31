//! The advanced edition's own roles of `codex-auto-resume.exe` (car-bin's role registry, P7-DESIGN 2.4): the first
//! word, then the reference's entry point over the product's world (car-adv `product`).

use std::io::Read;

use car_bin::Role;
use car_bin::cli::{Io, Machine};

/// This edition's roles, looked at before the standard ones.
pub const ROLES: &[Role] = &[
    Role {
        word: "courier",
        run: courier,
    },
    Role {
        word: "hook",
        run: hook,
    },
];

/// `courier --home <home> [--feed | --test <channel> | --pair | --serve | --check]`: `courier/__main__.py` `main(argv)`
/// over the product's world. Nothing is printed; the exit code is the round's.
pub fn courier(_machine: &Machine, argv: &[String], _io: &mut Io, _stdin: &mut dyn Read) -> i32 {
    car_adv::product::courier::main(argv)
}

/// `hook --home <home>`: `hook/handler.py` `main(argv)`, the Stop hook's answer on standard output (the block only where
/// one was granted) and always 0. Standard input is read on the handler's own thread within its budget, so the role
/// takes the process's own stream (car-bin does not hold it locked).
pub fn hook(_machine: &Machine, argv: &[String], io: &mut Io, _stdin: &mut dyn Read) -> i32 {
    let code = car_adv::product::hook::main(argv, Box::new(std::io::stdin()), io.out);
    let _ = io.out.flush();
    code
}
