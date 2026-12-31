"""apply_names.py on small trees of its own, and the table against the files that repeat it. No network, nothing built.

python -B -m unittest discover -s src/rust/tools -p test_apply_names.py
"""
import contextlib
import io
import json
from pathlib import Path
import re
import shutil
import tempfile
import unittest

import apply_names as names
import second_product

ROOT = Path(__file__).resolve().parents[3]
CRATES = "src/rust/crates"
TABLE = """product! {
    @port 47615;
    slug SLUG = "codex-auto-resume";
    name NAME = "Codex Auto Resume";
    launcher LAUNCHER = "codex-auto-resume.exe";
    env_home ENV_HOME = "CODEX_AUTO_RESUME_HOME";
    log LOG = "auto-resume.log";
    logs LOGS = "logs";
    app_exe APP_EXE = "codex.exe";
    diag DIAG = "codex-auto-resume-{stamp}.json";
    twice TWICE = "CodexAutoResume";
    again AGAIN = "CodexAutoResume";
}
"""


class Tree(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp(prefix="names-"))
        self.addCleanup(shutil.rmtree, self.root, True)
        self.write("car-brand/src/codex.rs", TABLE)
        for crate, deps in (("car-brand", ""), ("car-config", ""), ("car-a", "car-config = {}"), ("car-b", "car-config = {}"),
                            ("car-free", "")):
            self.write(f"{crate}/Cargo.toml", f'[package]\nname = "{crate}"\n[dependencies]\n{deps}\n')
            if crate != "car-brand":
                self.write(f"{crate}/src/lib.rs", "")

    def write(self, name, text):
        path = self.root / CRATES / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(text.encode("utf8"))

    def read(self, name):
        return (self.root / CRATES / name).read_bytes().decode("utf8")

    def run_it(self, *sites, kept=(), check=False, fmt=False):
        sites = [names.Site(f"{CRATES}/{file}", old, new) for file, old, new in sites]
        self.changed, self.homeless, self.loose, self.left = names.run(self.root, sites, list(kept), check, fmt)
        return self

    def becomes(self, before, after, *sites, file="car-a/src/lib.rs", **more):
        self.write(file, before)
        self.run_it(*sites, **more)
        self.assertEqual(after, self.read(file))
        # Always: a second run finds nothing to change and every entry at home.
        self.run_it(*sites, **more)
        self.assertEqual(([], []), (self.changed, self.homeless))

    SITE = ("car-a/src/lib.rs", 'let path = home.push("logs");', "let path = home.push(@logs@);")
    OURS = ("car-a/src/lib.rs", 'start(home, "codex-auto-resume.exe");', "start(home, @launcher@);")


class Places(Tree):
    def test_a_listed_line_on_another_line_number(self):
        self.becomes('// new\nfn f() {\n    let path = home.push("logs"); // why\n}\n',
                     "// new\nfn f() {\n    let path = home.push(car_config::names::LOGS); // why\n}\n", self.SITE)

    def test_a_line_wrapped_anew(self):
        # A word only the list knows: a name of ours would be found without it.
        self.becomes('fn f() {\n    let path = home.push(\n        // the folder\n        "logs",\n    );\n}\n',
                     "fn f() {\n    let path = home.push(\n        // the folder\n        car_config::names::LOGS,\n    );\n}\n",
                     self.SITE)

    def test_a_line_that_moved(self):
        for file in ("car-a/src/part/new.rs", "car-b/src/lib.rs"):
            with self.subTest(file):
                self.setUp()
                self.becomes('fn f() { start(home, "codex-auto-resume.exe"); }\n',
                             "fn f() { start(home, car_config::names::LAUNCHER); }\n", self.OURS, file=file)

    def test_a_common_word_is_not_followed_to_another_file(self):
        self.write("car-b/src/lib.rs", 'fn f() { let path = home.push("logs"); }\n')
        self.run_it(self.SITE)
        self.assertEqual(1, len(self.homeless))
        self.assertIn('"logs"', self.read("car-b/src/lib.rs"))

    def test_an_entry_without_a_home_is_said(self):
        self.write("car-a/src/lib.rs", "fn f() {}\n")
        self.run_it(self.OURS)
        self.assertEqual([self.OURS[1]], [site.old for site in self.homeless])

    def test_the_row_in_a_changed_line_is_known(self):
        self.write("car-a/src/lib.rs", "fn f() { begin(car_config::names::LAUNCHER); }\n")
        self.run_it(self.OURS)
        self.assertEqual(([], 1), (self.homeless, len(self.loose)))

    def test_each_crate_gets_the_form_it_can_reach(self):
        old = 'fn f() { start(home, "codex-auto-resume.exe"); }\n'
        for crate, form in (("car-config", "crate::names::LAUNCHER"), ("car-free", 'include!("../../car-brand/src/product.in").launcher')):
            with self.subTest(crate):
                self.setUp()
                self.becomes(old, old.replace('"codex-auto-resume.exe"', form), file=f"{crate}/src/lib.rs")


class Unlisted(Tree):
    def fn(self, before, after, **more):
        self.becomes(f"fn f() {{ {before} }}\n", f"fn f() {{ {after} }}\n", **more)

    def test_a_whole_text(self):
        self.fn('go("codex-auto-resume");', "go(car_config::names::SLUG);")

    def test_a_name_within_a_text(self):
        self.fn('say("usage: codex-auto-resume x");', 'say(concat!("usage: ", car_config::product_text!(slug), " x"));')

    def test_a_longer_word_is_not_a_name(self):
        self.write("car-a/src/lib.rs", 'fn f() { say("codex-auto-resumes"); }\n')
        self.run_it()
        self.assertEqual(([], 1), (self.changed, len(self.left)))

    def test_a_format_keeps_its_variables(self):
        self.fn('format!("codex-auto-resume-{stamp}.json");', "format!(car_config::product_text!(diag), stamp = stamp);")
        self.fn('format!("codex-auto-resume: {why} {}", x);',
                'format!(concat!(car_config::product_text!(slug), ": {why} {}"), x, why = why);')

    def test_a_pattern_takes_only_a_path(self):
        self.fn('match x { "codex-auto-resume" => 1, _ => 2 }', "match x { car_config::names::SLUG => 1, _ => 2 }")
        self.write("car-free/src/lib.rs", 'fn f() { match x { "codex-auto-resume" => 1, _ => 2 } }\n')
        self.run_it()
        self.assertEqual(1, len(self.left))

    def test_two_rows_of_one_text_need_an_entry(self):
        self.write("car-a/src/lib.rs", 'fn f() { go("CodexAutoResume"); }\n')
        self.run_it()
        self.assertEqual(["CodexAutoResume"], [each.value for each in self.left])

    def test_a_joined_folder(self):
        self.fn('home.join("logs");', "home.join(car_config::names::LOGS);")

    def test_tests_and_comments_stay(self):
        text = '// "codex-auto-resume"\n#[cfg(test)]\nmod tests { const A: &str = "codex-auto-resume"; }\n'
        self.write("car-a/src/lib.rs", text)
        self.run_it()
        self.assertEqual(([], [], text), (self.changed, self.left, self.read("car-a/src/lib.rs")))

    def test_what_is_kept_stays_and_the_rest_is_said(self):
        self.write("car-a/src/lib.rs", 'fn f() { go("codex-auto-resume"); go(b"CODEX_AR_NEW"); go("codex.exe"); }\n')
        self.run_it(kept=[(f"{CRATES}/car-a/**", "codex-auto-resume", "why")])
        self.assertEqual([], self.changed)
        self.assertEqual({"CODEX_AR_NEW", "codex.exe"}, {each.value for each in self.left})

    def test_check_writes_nothing(self):
        text = 'fn f() { go("codex-auto-resume"); }\n'
        self.write("car-a/src/lib.rs", text)
        self.run_it(check=True)
        self.assertEqual(([f"{CRATES}/car-a/src/lib.rs"], text), (self.changed, self.read("car-a/src/lib.rs")))

    def test_a_long_file_has_the_added_lines_counted_once(self):
        # 98 columns; the row's name is longer, so rustfmt breaks the line.
        body = f'fn f() {{\n    go({"a" * 60}, "codex-auto-resume.exe");\n}}\n'
        lines = self.root / names.LINES
        lines.parent.mkdir(parents=True)
        lines.write_text('{"kept.rs": 3}', "utf8")
        self.write("car-a/src/long.rs", "// a line\n" * names.LONG_LINES + body)
        self.write("car-a/src/lib.rs", body)
        for _ in range(2):
            self.run_it(fmt=True)
            grown = len(self.read("car-a/src/lib.rs").splitlines()) - len(body.splitlines())
            self.assertGreater(grown, 0)
            self.assertEqual({"kept.rs": 3, f"{CRATES}/car-a/src/long.rs": grown}, json.loads(lines.read_text("utf8")))

    def test_rustfmt_shapes_only_what_changed(self):
        self.write("car-a/src/lib.rs", 'fn f(){go("codex-auto-resume");}\n')
        self.write("car-b/src/lib.rs", "fn f(){}\n")
        self.run_it(fmt=True)
        self.assertEqual("fn f() {\n    go(car_config::names::SLUG);\n}\n", self.read("car-a/src/lib.rs"))
        self.assertEqual("fn f(){}\n", self.read("car-b/src/lib.rs"))


class Lists(unittest.TestCase):
    """The checked-in lists against the table."""

    def test_an_entry_puts_in_what_it_takes_out(self):
        # The texts of the old line are those of the new one, read with the table: an entry can rename nothing.
        table = names.Table((ROOT / names.TABLE).read_text("utf8"))
        port = re.search(r"@port (\d+);", (ROOT / names.TABLE).read_text("utf8"))[1]
        for site in names.read_sites(names.HERE / "names/sites.tsv"):
            values = [port if m[2] == "port" else table.value[m[2]] for m in names.MARK.finditer(site.new)]
            old = "".join(w.key if w.value is None else w.value for w in names.words(site.old))
            for value in values:
                self.assertIn(re.sub(r"\s", "", value), re.sub(r"\s", "", old), site)

    def test_a_kept_text_has_a_reason(self):
        rows = names.read_kept(names.HERE / "names/kept.tsv")
        self.assertEqual(len(rows), len({row[:2] for row in map(tuple, rows)}))

    def test_a_bad_list_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "sites.tsv"
            path.write_text(f'a.rs\t{json.dumps("go(1);")}\t{json.dumps("go(2);")}\n', "utf8")
            with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
                names.read_sites(path)

    def test_the_table_is_the_snapshot(self):
        text = (ROOT / names.TABLE).read_text("utf8")
        rows = [("port", re.search(r"@port (\d+);", text)[1])]
        for field, constant, spelling in names.ROW.findall(text):
            self.assertEqual(field.upper(), constant)
            rows.append((field, json.loads(spelling)))
        lines = (ROOT / CRATES / "car-brand/tests/data/codex.tsv").read_text("utf8").splitlines()
        self.assertEqual(rows, [(field, json.loads(value)) for field, value in (line.split("\t") for line in lines)])

    def test_the_release_files_agree(self):
        table = names.Table((ROOT / names.TABLE).read_text("utf8")).value
        release = json.loads((ROOT / "scripts/release.json").read_text("utf8"))
        for field in ("download", "latest", "releases", "release_pages", "archive"):
            self.assertEqual(table[field], release[field])
        self.assertEqual(table["advanced_archive"], release["advanced"]["archive"])
        self.assertEqual(table["repo"], f"{release['owner']}/{release['repo']}")


class Programs(unittest.TestCase):
    """What second_product.py sees in a built program."""

    def test_a_name_in_bytes_or_in_wide_text_is_seen(self):
        for name in ("Local\\CodexAutoResume.Install", ".codex-auto-resume", "CODEX_AR_NEW"):
            for data in (name.encode(), b"\0" + name.encode("utf-16-le")):
                self.assertEqual([name], second_product.left_in(b"\xff\0" + data + b"\0\0", []))

    def test_what_is_allowed_hides_nothing_beside_it(self):
        data = b"window.__CODEX_AUTO_RESUME_DAY__ codex_auto_resume.pdb hook/codex-auto-resume-hook.exe codex-auto-resume-setup"
        self.assertEqual(1, len(second_product.left_in(data, ["codex-auto-resume-hook.exe"])))
        self.assertEqual(1, len(second_product.left_in(b"the marker [codex-auto-resume: alone", [])))


if __name__ == "__main__":
    unittest.main()
