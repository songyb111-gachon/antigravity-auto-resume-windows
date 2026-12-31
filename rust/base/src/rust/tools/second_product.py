"""Build the shipped programs under another product's names and look for ours in them.

python -B src/rust/tools/second_product.py NAMES_FILE [--build] [--jobs N] [--target DIR]

NAMES_FILE is a table in the form of car-brand/src/codex.rs. Without --build the four program crates are only checked by
the compiler. With it they are built (debug), and every text in the programs that still spells a name like
codex-auto-resume, in bytes or in UTF-16, is listed unless ALLOWED or the names file has it. Answers 1 when one is left.
"""
import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

import apply_names

RUST = Path(__file__).resolve().parents[1]
PACKAGES = ("car-window", "car-tray", "car-installer", "car-bin")
PROGRAMS = ("codex-auto-resume", "codex-auto-resume-setup", "codex-auto-resume-mcp", "codex-auto-resume-link",
            "CodexAutoResume", "CodexAutoResumeSettings", "car-setup-carrier")
# Not "Codex Auto Resume" with spaces: the catalogs say it in every language, and their words are chosen elsewhere. That
# no code spells it is what apply_names.py --check answers.
SPELLED = re.compile(r"codex[-_]?auto[-_]?resume|CODEX_AR_", re.I)
# What a program may hold, and why. The names file's own values may be there as well.
ALLOWED = (
    r"(?:codex_auto_resume(?:_\w+)?|CodexAutoResume(?:Settings)?)\.pdb",     # cargo's name of the debug file
    r"__CODEX_AUTO_RESUME",             # the shared panel script; the page is made with the product's (panel_names.rs)
    r"\[codex-auto-resume:(?=\[)",      # the four products' markers side by side (car-machine app/ids.rs)
)


def environment(names, target):
    config = tomllib.loads((RUST / ".cargo/config.toml").read_text("utf8"))
    flags = config["target"]["x86_64-pc-windows-msvc"]["rustflags"]
    # RUSTFLAGS takes the place of the table in the configuration, so its flags are repeated here.
    env = dict(os.environ, CAR_PRODUCT_NAMES=names.as_posix(), RUSTFLAGS=" ".join([*flags, "--cfg car_product_file"]))
    if target:
        env["CARGO_TARGET_DIR"] = str(target)
    return env


def texts(data):
    """Every printable run, as bytes and as UTF-16 on either alignment."""
    for run in re.finditer(rb"[\x20-\x7e]{6,}", data):
        yield run[0].decode("ascii")
    for run in re.finditer(rb"(?:[\x20-\x7e]\x00){6,}", data):
        yield run[0].decode("utf-16-le")


def around(text, found):
    """The part of a long run (constants lie end to end) that shows which text it is."""
    return text[max(0, found.start() - 50):found.end() + 50]


def left_in(data, own):
    allowed = re.compile("|".join([*ALLOWED, *(re.escape(value) for value in own)]))
    left = set()
    for text in texts(data):
        text = allowed.sub("~", text)
        left.update(around(text, found) for found in SPELLED.finditer(text))
    return sorted(left)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("names", type=Path)
    parser.add_argument("--build", action="store_true")
    parser.add_argument("--jobs", default="3")
    parser.add_argument("--target", type=Path)
    args = parser.parse_args(argv)
    names = args.names.resolve(strict=True)
    env = environment(names, args.target and args.target.resolve())
    command = ["cargo", "build" if args.build else "check", "--offline", "--locked", "-j", args.jobs]
    done = subprocess.run([*command, *(part for package in PACKAGES for part in ("-p", package))], cwd=RUST, env=env)
    if done.returncode or not args.build:
        return done.returncode
    folder = Path(env.get("CARGO_TARGET_DIR", RUST / "target")) / "debug"
    rows = apply_names.ROW.findall(names.read_text("utf8"))
    own = [value for value in (apply_names.meaning(spelling) for _, _, spelling in rows) if SPELLED.search(value)]
    count = 0
    for program in PROGRAMS:
        left = left_in((folder / f"{program}.exe").read_bytes(), own)
        count += len(left)
        print(f"{program}.exe: {len(left)} texts still spell Codex's names")
        for text in left:
            print("   ", text)
    return 1 if count else 0


if __name__ == "__main__":
    sys.exit(main())
