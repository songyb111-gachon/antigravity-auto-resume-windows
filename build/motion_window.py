"""The Dashboard in a motion picture: frames drawn by the window itself, offscreen, from canned answers.

The window has a render mode (gui/WindowRender.cs). Given a job - the replies its reads get, and a list of frames,
each a state (page, Settings section, scroll, a control's hover or pressed face, a drop-down's unsaved value, its
open list) and the moment of the lights - it builds itself as the layout audit builds it, never shown and not a
top-level window, puts itself in each state, waits until it holds still as a capture waits, and draws itself into a
bitmap; only what changed since the frame before is written, as raw RGB, with frames.json beside it (the client size,
each frame's rectangle, the bounds of the controls a pointer goes to, every read nobody answered).

The replies are the bridge's own, asked here of the generator's pinned scratch installation
(make_screenshots.pinned_installation: the same records, the same clock, the same stand-in registry and engine the
wire goldens and the envelope are asked of), one set per language the picture shows, with what a Save in the picture
stored (`forms` in the plan). Every command the window sends that is not among them - each one that would change
something - is refused, so the render mode can neither write nor start anything. v0.6.26 (audit-apng M7): among them is
what the pinned installation answers to Retry now on each waiting task, asked of it after every read, so a frame that
says the answer came (`answered`) shows the note the window writes for that answer; the render only reads it.

This compiles its own copy of the window (gui/window.sources, gui/app.manifest) into a scratch folder, and runs it
there with CREATE_NO_WINDOW. Every job is drawn at the stills' pinned scale (make_screenshots.PINNED_SCALE, 150 %), not
at this machine's: the window's render mode takes the job's `scale` (v0.6.20). Nothing is shown on the screen and
nothing of the real installation is read.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
for _path in (str(ROOT / "src"), str(ROOT / "build")):
    if _path not in sys.path:
        sys.path.insert(0, _path)

import motion_plan  # noqa: E402

NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
CSC = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
# Reads the pictured pages make beyond the envelope's: the power action's card on Settings > General, and the
# Diagnostics page's State folder, its plugin copy and (v0.6.17) whether the watcher runs inside another app.
EXTRA_READS = (("power-action", None), ("state-access", None), ("host-app", None))
# How many lines a turn of the wheel scrolls in a picture (WindowRender.RenderWheelLines): Windows' default.
WHEEL_LINES = 3
# The longest a render job may take, in seconds.
RENDER_LIMIT = 30 * 60
# The product's icon, as assets/ and an installation's folder name it.
ICON_NAME = "antigravity-auto-resume.ico"


def _said(raw: bytes) -> str:
    """What csc wrote, as text, as build/make_setup.py reads it: UTF-8 when it is, else the console's code page (csc
    writes cp949 on a Korean Windows), never raising - a compile error's message is what this exists to show."""
    try:
        return raw.decode("utf-8")
    except UnicodeDecodeError:
        return raw.decode("mbcs" if os.name == "nt" else "latin-1", errors="replace")


def compile_window(folder: Path) -> Path:
    """The window built from the working tree into `folder`, with its manifest (DPI awareness) and its icon as the
    release has them - the icon embedded, and beside the exe, where the window loads it from (SettingsForm reads
    BaseDirectory\\antigravity-auto-resume.ico): without the file a dialog's title bar in a picture shows Windows' default
    form icon where the product's own stands."""
    import make_screenshots
    Path(folder).mkdir(parents=True, exist_ok=True)
    exe = Path(folder) / "AntigravityAutoResumeSettings.exe"
    icon = ROOT / "assets" / ICON_NAME
    arguments = [str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/optimize+", "/out:" + str(exe),
                 "/win32manifest:" + str(ROOT / "gui" / "app.manifest"), "/win32icon:" + str(icon),
                 "/reference:System.dll", "/reference:System.Drawing.dll", "/reference:System.Windows.Forms.dll"]
    arguments += [str(ROOT / name) for name in make_screenshots.window_sources()]
    done = subprocess.run(arguments, capture_output=True, timeout=600, creationflags=NO_WINDOW)
    if done.returncode != 0 or not exe.is_file():
        raise RuntimeError("the window did not compile:\n" + _said(done.stdout or b"") + _said(done.stderr or b""))
    shutil.copyfile(icon, Path(folder) / ICON_NAME)
    return exe


def answers(locale: str, stored: dict | None = None, paused: bool = False) -> list:
    """[{command, argument, reply}]: the bridge's replies to every read the pictured pages make, in `locale`, from
    the pinned scratch installation with `stored` written over its settings (what a Save in the picture stored) - and,
    with `paused`, recovery paused through the bridge as a press on Pause recovery pauses it, so that every reply says
    what a paused installation says. The Timeline of each waiting task is among them (the dialog it opens)."""
    import make_screenshots as shots
    from antigravity_auto_resume import config, l10n
    out = []
    previous = os.environ.get(l10n.ENV_LANG)
    with tempfile.TemporaryDirectory() as name:
        workspace = Path(name)
        # Resolve both spellings while the temporary folder still exists on Windows.
        spellings = shots.workspace_spellings(workspace)
        with shots.pinned_installation(workspace) as surface:
            home = workspace / "home"
            if stored:
                path = home / "config" / "settings.json"
                values = json.loads(path.read_text(encoding="utf-8"))
                values.update(stored)
                path.write_text(json.dumps(values, indent=2), encoding="utf-8")
            if os.name == "nt":
                shots.owner_only(config.Paths(home).state_dir)
            os.environ[l10n.ENV_LANG] = locale
            try:
                if paused:
                    switched = shots.ask(surface, "enabled", {"enabled": False})
                    if not switched.get("ok"):
                        raise RuntimeError("the pinned installation could not be paused: %r" % switched)
                replies = {}
                for command, argument in shots.WINDOW_READS + EXTRA_READS:
                    replies[command] = shots.ask(surface, command, argument)
                    out.append({"command": command, "argument": None if argument is None else
                                json.dumps(argument, separators=(",", ":")), "reply": replies[command]})
                # What the Timeline button asks for the task chosen: one answer for each task the Pending list shows.
                for row in (replies["dashboard"] or {}).get("pending") or []:
                    argument = {"interruption_id": row["interruption_id"]}
                    out.append({"command": "timeline", "argument": json.dumps(argument, separators=(",", ":")),
                                "reply": shots.ask(surface, "timeline", argument)})
                preview = shots.preview_request((replies["describe"] or {}).get("schema") or [],
                                                (replies["settings"] or {}).get("settings") or {})
                if preview is not None:
                    out.append({"command": preview[0], "argument": None, "reply": shots.ask(surface, *preview)})
                # v0.6.26 (audit-apng M7): what Retry now on each waiting task gets - asked last, after every read, of
                # the scratch installation, whose watcher is not running (its wake event is its own state folder's). An
                # answer it refuses is left out: the render then draws no note, and says so.
                for row in (replies["dashboard"] or {}).get("pending") or []:
                    argument = {"interruption_id": row["interruption_id"]}
                    reply = shots.ask(surface, "retry-now", argument)
                    if reply.get("ok"):
                        out.append({"command": "retry-now", "argument": json.dumps(argument, separators=(",", ":")),
                                    "reply": reply})
            finally:
                if previous is None:
                    os.environ.pop(l10n.ENV_LANG, None)
                else:
                    os.environ[l10n.ENV_LANG] = previous
    failed = [item["command"] for item in out if not item["reply"].get("ok")]
    if failed:
        raise RuntimeError("the pinned installation could not answer %s" % failed)
    return shots._canonical(out, spellings)


def frame_state(frame: motion_plan.Frame, index: int, light_step: int = 0, clock_step: int = 0) -> dict:
    """What the render mode is told for one frame: its window state and the moment of its lights - the last tick of
    the light's own timer (`light_step` ms, HaloDot's) at or before the frame, as on a screen: a frame the pointer or a
    glide draws between two ticks shows the light as the last tick left it, and does not move it. Without a step the
    light is at the frame's own moment. With `clock_step` (the plan's `clock_step_ms`), also `clock`: how far, in ms,
    the window's own clock has gone on from the pinned moment (motion_plan.clock_at), which every countdown and age it
    shows is read at (WindowRender.RenderClock). While the status light sweeps (v0.6.24), also `sweep`: how far into it the
frame is, in ms (motion_plan.sweep_ms) - the sweep and the line under the headline drawn at that moment
(WindowRender.RenderSweep). v0.6.26 (audit-apng M6): and `moment`, the frame's own moment on the picture's clock, in ms,
which every glide of the window is drawn at (Transition.RenderMs): a hover, a press, the current tab, the busy look, the
light's colour, each from the frame it began at."""
    state = motion_plan.thawed(frame.window)
    state["index"] = index
    state["moment"] = frame.t
    # The light's sweep (v0.6.24) as how far into it the frame is, in ms; gone once it is over.
    state.pop("sweep", None)
    swept = motion_plan.sweep_ms(frame)
    if swept is not None:
        state["sweep"] = swept
    state["light"] = (frame.t // light_step) * light_step if light_step else frame.t
    if clock_step:
        state["clock"] = motion_plan.clock_at(frame.t, clock_step)
    return state


def shown_now(state: dict) -> float:
    """The moment, in seconds since 1970, the window reads a frame's countdowns and ages at: the pinned moment its
    answers were seeded at (make_screenshots.ENVELOPE_NOW, ANTIGRAVITY_AR_STILL_NOW) and the frame's `clock` past it
    (DashboardData.Now in the render mode)."""
    import make_screenshots
    return make_screenshots.ENVELOPE_NOW + state.get("clock", 0) / 1000.0


def chrome(plan: dict) -> dict:
    """The colours of the title bar Windows draws round a dialog over the window, read from the window's own still: its
    title bar's colour, black for the title and the buttons (an active window's), and the border a shade darker than
    the bar. {} for a plan with no window."""
    if "window" not in plan:
        return {}
    import make_screenshots
    width, _height, rgb, _alpha = make_screenshots.read_png(ROOT / plan["window"]["still"])
    at = (8 * width + width // 2) * 3
    bar = tuple(rgb[at:at + 3])
    return {"caption": list(bar), "ink": [0, 0, 0], "line": [int(channel * 0.65) for channel in bar]}


def frame_edge() -> dict:
    """What a render job adds so its frames carry the window's own outer edge (gui/WindowRender.cs CornerStill): while
    the Dashboard cuts its own squircle corner (brand.WINDOW_SQUIRCLE, v0.6.24), the stills are cut with its corner and
    hairline (make_screenshots.still_job), so every frame drawn to be held to them, or laid in their chrome, is cut the
    same way at the stills' pinned resolution. Otherwise nothing: the frames are the bare client area, as before."""
    from antigravity_auto_resume import brand
    import make_screenshots
    return {"edge_dpi": make_screenshots.PINNED_DPI} if brand.WINDOW_SQUIRCLE else {}


def job(plan: dict, frames: list, out: Path, forms: dict | None = None) -> dict:
    """The render job for `frames` of `plan`: one entry per frame that needs the window drawn, in order."""
    targets = sorted(name for name in motion_plan.pointer_targets(frames) if not name.startswith("card."))
    targets += sorted({value for frame in frames for key, value in frame.window if key in ("hover", "pressed")
                       and isinstance(value, str)} - set(targets))
    if forms is None:
        forms = {locale: {"answers": answers(locale, stored)} for locale, stored in plan.get("forms", {}).items()}
    canvas = plan.get("canvas") or {}
    # The window as the picture frames it, with its title bar: what a dialog is centred on (the window's own still is
    # as big, motion_compose.WindowChrome).
    import make_screenshots
    return {"out": str(out), "theme": canvas.get("theme", "light"), "design": canvas.get("design", "soft"),
            "scale": make_screenshots.PINNED_SCALE, **frame_edge(),
            "forms": forms, "targets": targets, "outer": list(canvas.get("size") or []), "chrome": chrome(plan),
            "frames": [frame_state(frame, index, int(plan.get("light_step_ms") or 0), int(plan.get("clock_step_ms") or 0))
                       for index, frame in enumerate(frames)]}


def render(exe: Path, job_data: dict, folder: Path) -> dict:
    """Runs the window's render mode on `job_data` (written into `folder`), and returns its frames.json - raising
    when it failed or any read it made went unanswered."""
    import make_screenshots as shots
    folder = Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / "job.json"
    path.write_text(json.dumps(job_data, ensure_ascii=False), encoding="utf-8")
    environment = dict(os.environ, ANTIGRAVITY_AR_RENDER_PLAN=str(path), ANTIGRAVITY_AR_STILL_READY="Local\\AntigravityAutoResume.Render",
                       ANTIGRAVITY_AR_STILL_NOW=repr(shots.ENVELOPE_NOW), ANTIGRAVITY_AR_STILL_CLOCK=repr(shots.WINDOW_CLOCK),
                       ANTIGRAVITY_AR_STILL_LIGHT="0", CODEX_HOME=str(folder / "no-codex"),
                       LOCALAPPDATA=str(folder / "no-local"))
    from antigravity_auto_resume import config
    for override in (config.ENV_HOME, config.ENV_CODEX_EXE):
        environment.pop(override, None)
    done = subprocess.run([str(exe)], env=environment, timeout=RENDER_LIMIT, creationflags=NO_WINDOW,
                          capture_output=True)
    result = Path(job_data["out"]) / "frames.json"
    if not result.is_file():
        raise RuntimeError("the render mode wrote no frames.json (exit %d)" % done.returncode)
    read = json.loads(result.read_text(encoding="utf-8"))
    if read.get("error") or done.returncode != 0:
        raise RuntimeError("the render mode failed (exit %d): %s" % (done.returncode, read.get("error")))
    return read


def veils(result: dict) -> dict:
    """{frame index: (alpha, (r, g, b))} for each frame that lays a dialog's veil over the window (the render mode's
    `veil`, v0.6.26): what the compositor dims the window's partly covered edge by (motion_compose.WindowChrome.frame)."""
    out = {}
    for entry in result.get("frames") or []:
        veil = entry.get("veil")
        if veil:
            out[int(entry["index"])] = (int(veil[0]), tuple(int(channel) for channel in veil[1:4]))
    return out


def pictures(result: dict, folder: Path):
    """(frame index, client RGB, bounds) for each frame the render mode drew, the client picture rebuilt whole from
    each frame's changed rectangle."""
    width, height = result["client"]
    picture = None
    for entry in result["frames"]:
        left, top, wide, tall = entry["box"]
        if picture is None:
            if (left, top, wide, tall) != (0, 0, width, height):
                raise RuntimeError("the render's first frame is not whole")
            picture = bytearray((Path(folder) / entry["file"]).read_bytes())
        elif entry["file"]:
            patch = (Path(folder) / entry["file"]).read_bytes()
            for row in range(tall):
                at = ((top + row) * width + left) * 3
                picture[at:at + wide * 3] = patch[row * wide * 3:(row + 1) * wide * 3]
        yield int(entry["index"]), bytes(picture), entry.get("bounds") or {}
