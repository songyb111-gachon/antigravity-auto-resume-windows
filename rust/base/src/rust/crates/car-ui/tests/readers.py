"""The picture generators' own readers, on what a Rust program answers to their jobs (tests/render_jobs.rs runs this).

`readers.py <host> <dashboard> <folder>` gives the program the window's job through scripts/build/motion_window.py `render`, with replies the
wire goldens and the catalogs hold, and reads the frames with its `pictures`; the stills with scripts/build/make_screenshots.py
`read_png`; and a session of the host's job with scripts/build/surface_render.py `Session`. It opens no
window, and reads nothing of an installation. The last line it prints says how much it read.
"""
from __future__ import annotations

import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[5]
for _path in (str(ROOT / "src"), str(ROOT / "scripts" / "build")):
    sys.path.insert(0, _path)

from codex_auto_resume import l10n  # noqa: E402
import make_screenshots  # noqa: E402
import motion_window  # noqa: E402
import surface_render  # noqa: E402

SCALE = 1.5
LOCALES = ("en", "ko", "ar")
# How far along an edge the window's corner reaches, in DIPs: 14 of radius, and the squircle runs on past it.
CORNER = 21


def replies(locale: str, paused: bool = False) -> list:
    strings = {"ok": True, "locale": locale, "strings": dict(l10n.catalog(locale))}
    results = [{"command": "strings", "argument": None, "reply": strings}]
    for command in ("describe", "settings", "dashboard", "status", "plugin-copy", "state-access", "host-app", "compatibility"):
        golden = ROOT / "tests" / "golden" / "bridge" / (command + ".json")
        reply = json.loads(golden.read_text(encoding="utf-8"))["cases"][0]["reply"]
        if command == "dashboard":
            reply["status"]["enabled"] = not paused
        elif command == "status":
            reply["enabled"] = not paused
        results.append({"command": command, "argument": None, "reply": reply})
    return results


def frames() -> list:
    """A pointer that comes to a button and presses it, the pause it asks for, a page that scrolls, another language."""
    still = {"locale": "en", "page": "overview"}
    over = dict(still, hover="overview.toggle")
    paused = dict(still, variant="paused")
    states = [(0, still), (100, over), (180, over), (400, over), (440, dict(over, pressed="overview.toggle")),
              (520, dict(over, pressed="overview.toggle")), (600, dict(paused, answered="pause")), (900, paused)]
    states += [(1000 + 40 * step, dict(paused, page="diagnostics", scroll={"notches": 1, "glide_ms": 40 * step})) for step in range(5)]
    states += [(1300, dict(still, page="pending")), (1400, dict(still, locale="ko")), (1500, dict(still, locale="ar"))]
    # The lights stand while the button is told from everything else, and go on after.
    return [dict(state, index=index, moment=moment, light=0 if index < 6 else moment)
            for index, (moment, state) in enumerate(states)]


def job(out: Path, theme: str) -> dict:
    forms = {locale: {"answers": replies(locale)} for locale in LOCALES}
    forms["en-paused"] = {"answers": replies("en", paused=True)}
    return {"out": str(out), "theme": theme, "design": "soft", "scale": SCALE, "forms": forms,
            "targets": ["action.pause", "action.resume", "page.pending", "action.export", "nobody"], "outer": [], "chrome": {},
            "still": {"corner": "squircle", "dpi": 144}, "frames": frames() if theme == "light" else frames()[:6]}


def read_window(program: Path, folder: Path, theme: str) -> int:
    asked = job(folder / theme, theme)
    result = motion_window.render(program, asked, folder / (theme + "-job"))
    assert result["misses"] == [], result["misses"]
    assert result["dpi_scale"] == SCALE
    assert motion_window.veils(result) == {}
    width, height = result["client"]
    read = {index: (rgb, bounds) for index, rgb, bounds in motion_window.pictures(result, folder / theme)}
    assert sorted(read) == [frame["index"] for frame in asked["frames"]]
    boxes = {entry["index"]: entry["box"] for entry in result["frames"]}
    pause = read[0][1]["action.pause"]
    assert "nobody" not in read[0][1] and "action.resume" not in read[0][1], read[0][1]
    # The hover's glide begins in the frame it is given in, and has gone on in the next; it stays within the button's shadow.
    assert boxes[1] == [0, 0, 0, 0], boxes[1]
    left, top, wide, tall = boxes[2]
    assert wide and left >= pause[0] - 40 and left + wide <= pause[0] + pause[2] + 40, (boxes[2], pause)
    assert read[4][0] != read[5][0], "a press glides"
    if theme == "light":
        assert "action.resume" in read[7][1] and "action.pause" not in read[7][1], read[7][1]
        tops = [read[index][1]["action.export"][1] for index in range(8, 13)]
        assert tops == sorted(tops, reverse=True) and tops[0] > tops[-1], tops
        # Another page is as large a picture, and a language read from the right has its first button at the right.
        assert "action.pause" not in read[13][1]
        english, arabic = read[0][1]["page.pending"], read[15][1]["page.pending"]
        assert english[0] < width / 2 < arabic[0], (english, arabic)
    for index, (rgb, _bounds) in read.items():
        assert len(rgb) == width * height * 3
        if index not in (0, 7):  # their reader is slow, and one still is written as another
            continue
        still = make_screenshots.read_png(folder / theme / ("still-%05d.png" % index))
        assert still[:2] == (width, height)
        # The still is the frame but for the window's own edge: the four corners are cut out of it, and its hairline runs
        # one pixel wide all round. Not one pixel further in is another.
        clear, inside = still[3], set()
        for y in range(1, height - 1):
            ours, drawn = (row[3 * (y * width + 1):3 * ((y + 1) * width - 1)] for row in (still[2], rgb))
            if ours != drawn:
                inside |= {max(min(x + 1, width - 2 - x), min(y, height - 1 - y)) for x in range(width - 2)
                           if ours[3 * x:3 * x + 3] != drawn[3 * x:3 * x + 3]}
        assert inside and max(inside) < CORNER * SCALE, (index, sorted(inside)[-3:])
        assert [clear[at] for at in (0, width - 1, width * (height - 1), width * height - 1)] == [0] * 4, "a corner is cut"
        assert clear[width * (height // 2) + width // 2] == 255 and clear[width // 2] == 255, "the rest is whole"
    assert not any("outer corner" in note for note in result["notes"]), result["notes"]
    return len(read)


def read_session(program: Path) -> int:
    session = surface_render.Session(exe=program)
    try:
        renderer = session.renderer(theme="dark", design="soft")
        seen = []
        for locale in LOCALES:
            words = l10n.catalog(locale)
            view = {"title": words["status.watching"], "lines": [words["status.aside"]], "action": words["action.rescan"]}
            plan = renderer.layout(view, SCALE, locale)
            wide, tall = plan["size"]
            assert [target for target, _rect in plan["targets"]] == ["action"]
            assert view["title"] in [item["text"] for item in plan["items"]]
            rest = renderer.draw(view, plan).pixels()
            assert len(rest) == wide * tall * 4
            over = renderer.draw(view, plan, hover="action").pixels()
            assert over != rest and renderer.draw(view, plan).pixels() == rest
            seen += [rest, over]
        # What a surface has no look for is refused, never drawn without it.
        for more in ({"focus": "action"}, {"hover": "nobody"}):
            try:
                renderer.draw(view, plan, **more)
            except RuntimeError:
                continue
            raise AssertionError("%r was drawn" % more)
        renderer.close()
        return len(set(seen))
    finally:
        session.close()


def main() -> int:
    host, program, folder = map(Path, sys.argv[1:])
    assert program.is_file(), "build car-window --example dashboard_job alongside car-ui --example window_jobs"
    drawn = sum(read_window(program, folder, theme) for theme in ("light", "dark"))
    print("read %d frames and %d surfaces" % (drawn, read_session(host)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
