"""How a pass of scripts/build/make_motion.py goes: which plans it draws, and how many at once.

    python -X utf8 scripts/build/make_motion.py                 # the plans whose picture or inputs moved; the rest kept
    python -X utf8 scripts/build/make_motion.py --all --jobs 4  # every plan, four at once, each in a process of its own

Which plans: those named, in the order named; with --all every one (make_motion.ALL_PLANS); with --fidelity alone the
README's two (it draws nothing); otherwise every plan whose picture is stale (`stale`). A plan is current when its
picture and what it is made from are what assets/motion.json records - by the very records tests/test_motion_fidelity.py
MadeTests hold a made picture to (its bytes, its inputs, its size within the cap, the window held to the stills) and
by the manifest writer's own keys and digests (make_motion.image_key, input_key, picture_digest, render_input) - so a
plan kept is one the suite calls current. tests/test_motion_pass.py holds the two to each other.

How many at once: JOBS_DEFAULT (four) unless `--jobs N` says otherwise; `--jobs 1` draws in this process, as the generator
always drew. With more, plans are drawn at once,
each in a process of its own (`WORKER`), into its own scratch folder and beside its own output, which it puts in place
whole (make_motion.draw_one); the window is compiled and held to its stills once, before any starts. The manifest is
written once, at the end, from every plan's result in the plans' own order - so it is the same bytes whichever order
they finished in, and however many ran at once - and not at all when a plan failed: the pictures that were drawn are
then stale, and the next pass draws them again.

No picture is made from this file (make_motion.CODE does not list it): which plans are drawn, and in which process,
changes no byte of any of them.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
from typing import NamedTuple

ROOT = Path(__file__).resolve().parents[2]
for _path in (str(ROOT / "src"), str(ROOT / "scripts" / "build")):
    if _path not in sys.path:
        sys.path.insert(0, _path)

import make_motion  # noqa: E402

NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
# `make_motion.py --worker <plan> --exe <exe or -> --work <folder>`: one plan, drawn in a process of its own; what it
# drew is the last line it prints, after RESULT.
WORKER = "--worker"
RESULT = "CAR-MOTION:"
# The most plans drawn at once: there are eight, and each wants a processor of its own.
JOBS_AT_MOST = 8
# How many by default. The main session's proof on 2026-12-14 (dev 80056a717, every picture byte for byte the committed
# one, the manifest the same bytes either way): --all took 920 s with one job and 782 s with four, the two README
# plans then drawn side by side; the card, popup and logo plans end within the first 100 s of them.
JOBS_DEFAULT = 4
# The longest one plan may take in a process of its own, in seconds: a README picture took about 5 minutes alone.
PLAN_LIMIT = 2 * 3600
FLAGS = ("--all", "--dry-run", "--fidelity")


class Options(NamedTuple):
    names: tuple
    all: bool
    dry_run: bool
    fidelity: bool
    jobs: int
    help: bool


def jobs_at_once(text) -> int:
    """`--jobs N`, read: a whole number from 1 to JOBS_AT_MOST, or SystemExit saying what it may be."""
    try:
        value = int(text)
    except (TypeError, ValueError):
        value = 0
    if not 1 <= value <= JOBS_AT_MOST:
        raise SystemExit("--jobs takes a whole number from 1 to %d, not %r" % (JOBS_AT_MOST, text))
    return value


def parse(argv) -> Options:
    """The command line: plan names (or paths) and the flags this pass knows. A flag it does not know stops it -
    any `--x` with no plan named once drew the README's two (`--help` among them)."""
    names, flags, jobs, wanted_help = [], set(), JOBS_DEFAULT, False
    items = list(argv)
    at = 0
    while at < len(items):
        item = items[at]
        if item in ("-h", "--help"):
            wanted_help = True
        elif item == "--jobs":
            if at + 1 >= len(items):
                raise SystemExit("--jobs takes a whole number from 1 to %d" % JOBS_AT_MOST)
            jobs = jobs_at_once(items[at + 1])
            at += 1
        elif item.startswith("--jobs="):
            jobs = jobs_at_once(item.split("=", 1)[1])
        elif item in FLAGS:
            flags.add(item)
        elif item.startswith("-"):
            raise SystemExit("make_motion.py does not know %s: it takes plan names, %s, --jobs N and --help"
                             % (item, ", ".join(FLAGS)))
        else:
            names.append(item)
        at += 1
    return Options(tuple(names), "--all" in flags, "--dry-run" in flags, "--fidelity" in flags, jobs, wanted_help)


# ---------------------------------------------------------------------------------------------------- which plans
def stale(plan: dict, manifest: dict) -> str | None:
    """Why `plan`'s picture must be drawn again, or None when it is current: when the picture is there and is the
    bytes assets/motion.json records, recorded within the plan's cap, made from what the working tree holds now
    (make_motion.render_input) and, for a window's, from a window that was held to the stills - each what
    tests/test_motion_fidelity.py MadeTests asks of a made picture, by the manifest writer's own keys and digests."""
    output = ROOT / plan["output"]
    key = make_motion.image_key(plan)
    if not output.is_file():
        return "%s is not there" % key
    recorded = (manifest.get("images") or {}).get(key)
    if recorded is None:
        return "assets/motion.json has no record of %s" % key
    if recorded.get("sha256") != make_motion.picture_digest(output):
        return "%s is not the picture assets/motion.json records" % key
    cap = (plan.get("budget") or {}).get("cap")
    if not isinstance(recorded.get("bytes"), int) or (cap is not None and recorded["bytes"] > cap):
        return "its recorded size is not within the plan's cap"
    if "window" in plan:
        fidelity = manifest.get("fidelity") or {}
        if not (fidelity and all(result.get("passed") for name, result in fidelity.items() if name != "window")):
            return "the window it was made from was not held to the stills"
    if (manifest.get("inputs") or {}).get(make_motion.input_key(plan)) != make_motion.render_input(plan):
        return "what it is made from moved"
    return None


def chosen(options: Options, manifest: dict | None = None) -> tuple:
    """([(name as given, plan)] to draw, in order; [(plan name, why it is kept)]). Named plans, every plan with
    --all, the README's two for --fidelity alone; otherwise every plan that is `stale`."""
    if options.names:
        sources = list(options.names)
    elif options.all:
        sources = list(make_motion.ALL_PLANS)
    elif options.fidelity:
        sources = list(make_motion.PLAN_NAMES)
    else:
        sources = None
    entries, seen = [], {}
    for source in (sources if sources is not None else make_motion.ALL_PLANS):
        plan = make_motion.load(source)
        if plan["name"] in seen:
            continue
        for other in seen.values():
            if make_motion.image_key(other) == make_motion.image_key(plan):
                raise SystemExit("%s and %s both draw %s" % (other["name"], plan["name"], plan["output"]))
        seen[plan["name"]] = plan
        entries.append((source, plan))
    if sources is not None:
        return entries, []
    manifest = make_motion.read_manifest() if manifest is None else manifest
    todo, kept = [], []
    for source, plan in entries:
        why = stale(plan, manifest)
        if why is None:
            kept.append((plan["name"], "current: its picture and what it is made from are what assets/motion.json "
                                       "records"))
        else:
            todo.append((source, plan, why))
    for _source, plan, why in todo:
        print("stale    %-11s %s" % (plan["name"], why))
    return [(source, plan) for source, plan, _why in todo], kept


# ---------------------------------------------------------------------------------------------------- how many at once
def worker_command(source: str, exe, work) -> list:
    """The command line that draws one plan in a process of its own (`worker_main`)."""
    return [sys.executable, "-X", "utf8", str(ROOT / "scripts" / "build" / "make_motion.py"), WORKER, str(source),
            "--exe", "-" if exe is None else str(exe), "--work", str(work)]


def worker_main(argv) -> int:
    """`--worker <plan> --exe <exe or -> --work <folder>`: one plan drawn in this process (make_motion.draw_one);
    what drawing it said is the last line printed, after RESULT."""
    if len(argv) != 5 or argv[1] != "--exe" or argv[3] != "--work":
        raise SystemExit("--worker takes <plan> --exe <exe or -> --work <folder>, not %r" % (argv,))
    plan = make_motion.load(argv[0])
    said = make_motion.draw_one(plan, None if argv[2] == "-" else Path(argv[2]), Path(argv[4]))
    print(RESULT + json.dumps(said, ensure_ascii=True, sort_keys=True))
    return 0


class Workers:
    """Plans drawn each in a process of its own, with no console, in a Windows job of the run's that ends them
    with it however it ends (make_screenshots.kill_on_close_job). `draw(source, plan)` returns what the plan's
    process said it drew, or raises."""

    def __init__(self, exe, work):
        import make_screenshots as shots
        self.shots, self.exe, self.work = shots, exe, work
        self.host = None
        self.started, self.gate, self.stopping = [], threading.Lock(), threading.Event()
        self.contained = shots.kill_on_close_job()

    def draw(self, source, plan) -> dict:
        with self.gate:
            if self.stopping.is_set():
                raise RuntimeError("not started: the run was stopped")
            options = dict(stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8",
                           errors="replace", cwd=str(ROOT))
            if self.host is not None:
                import surface_render
                options["env"] = dict(os.environ, **{surface_render.HOST: str(self.host)})
            command = worker_command(source, self.exe, self.work)
            if self.contained is None:
                process = subprocess.Popen(command, creationflags=NO_WINDOW, **options)
            else:
                process = self.shots.start_in_job(self.contained, command, **options)
            self.started.append(process)
        try:
            out, err = process.communicate(timeout=PLAN_LIMIT)
        except subprocess.TimeoutExpired:
            process.kill()
            process.communicate()
            raise
        lines = out.splitlines()
        for line in lines:
            if not line.startswith(RESULT):
                print("%-11s %s" % (plan["name"], line))
        said = [line for line in lines if line.startswith(RESULT)]
        if process.returncode != 0 or not said:
            raise RuntimeError("exit %s\n%s" % (process.returncode, err.strip()))
        return json.loads(said[-1][len(RESULT):])

    def stop(self) -> None:
        with self.gate:
            self.stopping.set()
            for process in self.started:
                if process.poll() is None:
                    process.kill()

    def close(self) -> None:
        if self.contained is not None:
            self.shots.close_job(self.contained)
            self.contained = None


def draw_plans(entries: list, jobs: int, here, there, stop=None) -> dict:
    """{plan name: what drawing it said} of every plan in `entries` ([(name as given, plan)]): with one job each in
    this process, in order (`here(source, plan)`); with more, `jobs` at a time, each by `there(source, plan)` (a
    process of its own). A plan that fails fails the pass, once every plan started has ended: SystemExit. A pass
    that is stopped (Ctrl+C) calls `stop()` first, which ends what `there` started, and starts nothing more."""
    if jobs <= 1 or len(entries) <= 1:
        return {plan["name"]: here(source, plan) for source, plan in entries}
    from concurrent.futures import ThreadPoolExecutor
    from concurrent.futures import FIRST_COMPLETED, wait
    drawn, failed = {}, []
    pool = ThreadPoolExecutor(max_workers=jobs)
    try:
        begun = time.monotonic()
        running = {pool.submit(there, source, plan): plan for source, plan in entries}
        while running:
            # Looked at least once a second, so a Ctrl+C is acted on within one (make_screenshots.finishing).
            finished, _rest = wait(set(running), timeout=1, return_when=FIRST_COMPLETED)
            for future in finished:
                plan = running.pop(future)
                try:
                    drawn[plan["name"]] = future.result()
                except Exception as error:              # noqa: BLE001 - reported, and the pass fails
                    failed.append(plan["name"])
                    print("failed   %-11s %s" % (plan["name"], error))
                    continue
                print("done     %-11s after %.1f s" % (plan["name"], time.monotonic() - begun))
    except BaseException:
        if stop is not None:
            stop()
        raise
    finally:
        pool.shutdown(wait=True, cancel_futures=True)
    if failed:
        raise SystemExit("%d plan(s) failed (%s); assets/motion.json is as it was"
                         % (len(failed), ", ".join(failed)))
    return drawn


def prepare_surfaces(plans):
    """Build the host once before launching workers that draw its surfaces."""
    import surface_render
    if any(plan.get("popup") or plan.get("tip") or plan.get("card") for plan in plans):
        return surface_render.executable()
    return None


# ---------------------------------------------------------------------------------------------------- the pass
def stills_problem(plans) -> str | None:
    """Why the window's plans cannot be drawn now, or None: the stills at another scale, or not of this window."""
    if not any("window" in plan for plan in plans):
        return None
    import make_screenshots as shots
    recorded = json.loads(shots.MANIFEST.read_text(encoding="utf-8"))
    if shots.stills_dpi_problem(recorded):
        return shots.stills_dpi_problem(recorded)
    if recorded["inputs"].get("<window sources>") != shots.window_digest():
        return "the window's stills are stale: run scripts/build/make_screenshots.py first"
    return None


def main(argv) -> int:
    argv = list(argv)
    if argv[:1] == [WORKER]:
        return worker_main(argv[1:])
    options = parse(argv)
    if options.help:
        print(make_motion.__doc__)
        return 0
    entries, kept = chosen(options)
    for name, why in kept:
        print("kept     %-11s %s" % (name, why))
    plans = [plan for _source, plan in entries]
    if options.dry_run:
        for plan in plans:
            print("%s -> %s" % (plan["name"], plan.get("output")))
            print(make_motion.describe_logo(plan) if plan.get("kind") == "logo" else make_motion.describe(plan))
        return 0
    if not plans:
        print("nothing to draw: every picture is what assets/motion.json records (--all draws them anyway)")
        return 0
    problem = stills_problem(plans)
    if problem:
        raise SystemExit(problem)
    import make_screenshots as shots
    import motion_fidelity
    import motion_window
    # A card on its own has no window: no stills to be fresh, no window to hold to them.
    windowed = any("window" in plan for plan in plans)
    manifest = make_motion.read_manifest()
    with tempfile.TemporaryDirectory() as name:
        work = Path(name)
        exe = motion_window.compile_window(work) if windowed else None
        locales = sorted({locale for plan in plans if "window" in plan for locale in plan.get("forms", {})})
        forms = {locale: {"answers": motion_window.answers(locale)} for locale in locales}
        results = motion_fidelity.check(exe, work, locales, forms) if windowed else {}
        if windowed:
            manifest["fidelity"] = dict(results, window=shots.window_digest())
        failed = sorted(key for key, result in results.items() if not result["passed"])
        for key in sorted(results):
            result = results[key]
            print("fidelity %-18s %s  exact %.4f%%  worst %d  outside %d  light %d"
                  % (key, "pass" if result["passed"] else "FAIL", 100 * result["exact"], result["worst"],
                     result["outside"], result["light"]))
        if failed or options.fidelity:
            # The check's own record: what was held, and how it went.
            if windowed:
                make_motion.write_manifest(manifest)
            if failed:
                raise SystemExit("the window drawn offscreen is not the captured one on %s" % ", ".join(failed))
            return 0
        print("drawing  %d plan(s), %d at a time: %s" % (len(plans), min(options.jobs, len(plans)),
                                                         ", ".join(plan["name"] for plan in plans)))
        workers = None
        if options.jobs > 1 and len(plans) > 1:
            host = prepare_surfaces(plans)
            workers = Workers(exe, work)
            workers.host = host
        try:
            drawn = draw_plans(entries, options.jobs,
                               lambda _source, plan: make_motion.draw_one(plan, exe, work),
                               workers.draw if workers is not None else None,
                               workers.stop if workers is not None else None)
        finally:
            if workers is not None:
                workers.close()
    # Once, at the end, in the plans' own order: the same bytes however many ran at once.
    for plan in plans:
        said = drawn[plan["name"]]
        manifest["inputs"][make_motion.input_key(plan)] = make_motion.render_input(plan)
        manifest["images"][make_motion.image_key(plan)] = make_motion.image_record(plan, said)
        print("%s  %d bytes, %d frames, %.2f s%s" % (make_motion.image_key(plan), said["bytes"], said["frames"],
                                                     said["ms"] / 1000.0,
                                                     "  OVER THE TARGET" if said["over_target"] else ""))
    make_motion.write_manifest(manifest)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
