"""Export Antigravity Auto Resume's tokens and mark pixel digests from Python (`brand/`, `ui/tray/motion.py`)."""
from __future__ import annotations

import ast
import hashlib
import json
from pathlib import Path
import sys

root = Path(sys.argv[1]).resolve()
sys.path[:0] = [str(root / "src")]

from antigravity_auto_resume import brand
from antigravity_auto_resume.brand import tokens as aar_tokens
from antigravity_auto_resume.ui.tray import motion

OUT = Path(__file__).resolve().parents[1] / "tests" / "golden" / "look.json"


def constant(path, name):
    """A build script's constant, read without running the script."""
    for node in ast.parse((root / path).read_text(encoding="utf-8")).body:
        if isinstance(node, ast.Assign) and [getattr(t, "id", None) for t in node.targets] == [name]:
            return ast.literal_eval(node.value)
    raise SystemExit(f"{path} has no {name}")


SIZES = {
    "ico": constant("assets/make_icon.py", "SIZES"),
    "tray": constant("assets/make_icon.py", "FRAME_SIZES"),
    "taskbar": constant("build/make_brand.py", "MARK_SIZES"),
}


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def export():
    # Tokens: BRAND, RAMP, EDITION_INK, and all 6 (theme, design) palettes.
    palettes = {}
    for design in brand.DESIGNS:
        for theme in brand.THEMES:
            palettes[f"{design}_{theme}"] = list(brand.palette(theme, design).items())

    # Mark static renders: all .ico sizes (16..256), light logo (512, rim=0.0), dark logo (512, rim=0.012).
    static_renders = []
    for size in SIZES["ico"]:
        pixels = brand.icon_render(size, 0.0)
        static_renders.append({"size": size, "rim": 0.0, "bytes": len(pixels), "sha256": digest(pixels)})
    for rim in (0.0, 0.012):
        pixels = brand.icon_render(512, rim)
        static_renders.append({"size": 512, "rim": rim, "bytes": len(pixels), "sha256": digest(pixels)})

    # Ring colours across full circle and gap borders.
    ring_angles = [0.0, 54.5, 55.0, 55.5, 89.9, 90.0, 90.1, 124.5, 125.0, 125.5, 180.0, 270.0, 359.5, -45.0]
    ring_samples = [{"angle": a, "rgb": list(brand.icon_ring_colour(a))} for a in ring_angles]

    # Tray/taskbar IconFrames across sizes, fine granularities, states, positions and breathing levels.
    # Also includes a special-day body override (no slate rim when body is set).
    frame_specs = [
        {"size": 16, "fine": 4, "body": None, "positions": [0, 1, 24, 48, 72, 95]},
        {"size": 20, "fine": 4, "body": None, "positions": [0, 6, 35, 61, 95]},
        {"size": 24, "fine": 4, "body": None, "positions": [0, 5, 42, 71, 95]},
        {"size": 32, "fine": 4, "body": None, "positions": [0, 3, 50, 77, 95]},
        # A tray asks for the size its display scale gives, which need not be one of the usual ones.
        {"size": 17, "fine": 4, "body": None, "positions": [0, 41]},
        {"size": 28, "fine": 4, "body": None, "positions": [0, 41]},
        {"size": 32, "fine": 1, "body": None, "positions": [0, 4, 12, 20, 23]},
        {"size": 40, "fine": 1, "body": None, "positions": [0, 8, 16]},
        {"size": 48, "fine": 1, "body": None, "positions": [0, 12, 23]},
        {"size": 64, "fine": 1, "body": None, "positions": [0, 12]},
        {"size": 32, "fine": 1, "body": ["#2E8B5E", "#0F4A36"], "positions": [0, 12]},
    ]
    frame_cases = []
    for spec in frame_specs:
        size, fine, body = spec["size"], spec["fine"], spec["body"]
        if body is None:
            frames = motion.IconFrames(size, fine=fine)
        else:
            # Body override without special-day motif overlay: matches mark.icon_samples(..., body=body).
            frames = motion.IconFrames(size, fine=fine)
            base = bytearray(size * size * 4)
            for y, row in enumerate(brand.icon_samples(size, head=False, body=tuple(body))):
                for x, sample in enumerate(row):
                    r, g, b, a = brand.icon_pixel(sample, (0, 0, 0))
                    idx = (y * size + x) * 4
                    base[idx:idx + 4] = bytes((b, g, r, a))
            frames.ground = bytes(base)
            frames.heads = []
            positions = motion.ICON_MOTION["positions"] * fine
            for pos in range(positions):
                ang = brand.ICON_SHAPE["arc_end"] - 360.0 * pos / positions
                box = brand.icon_head_box(size, ang)
                frames.heads.append((box, brand.icon_samples(size, head_angle=ang, box=box, body=tuple(body))))
            frames._cache = {}
        composed = []
        for state in motion.ICON_STATES:
            for pos in spec["positions"]:
                angle = motion.icon_position_angle(pos, fine)
                for level in (0, 11, 23):
                    head = motion.icon_level_colour(motion.icon_head_colour(state, angle), level)
                    px = frames.compose(pos, head)
                    composed.append({
                        "state": state,
                        "pos": pos,
                        "level": level,
                        "head": list(head),
                        "sha256": digest(px),
                    })
        frame_cases.append({
            "size": size,
            "fine": fine,
            "body": body,
            "ground_sha256": digest(frames.ground),
            "frames": composed,
        })

    payload = {
        "brand": brand.BRAND,
        "ramp": list(brand.RAMP),
        "edition_ink": list(aar_tokens.EDITION_INK.items()),
        "icon_colours": {
            "top": brand.ICON_TOP,
            "bottom": brand.ICON_BOTTOM,
            "rim": brand.ICON_RIM,
            "mark": brand.ICON_MARK,
            "accent": brand.ICON_ACCENT,
        },
        "sizes": SIZES,
        "tray_fine": motion.ICON_MOTION["tray_fine"],
        "ring_stops": [[pos, colour] for pos, colour in brand.ICON_RING_STOPS],
        "palettes": palettes,
        "ring_samples": ring_samples,
        "static_renders": static_renders,
        "frame_cases": frame_cases,
    }
    OUT.parent.mkdir(parents=True, exist_ok=True)
    text = json.dumps(payload, separators=(",", ":"), ensure_ascii=False)
    OUT.write_bytes((text + "\r\n").encode("utf-8"))
    print("look", len(static_renders), len(frame_cases), len(text))


if __name__ == "__main__":
    export()
