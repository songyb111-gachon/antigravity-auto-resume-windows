"""Check the installed image set. A blocked core hit must stay visible until removed."""
from collections import Counter
from pathlib import Path
import re

from programs import DEBUG, EXE, SLUG

LIBRARY = "aar_core.dll"
FILES = (EXE, LIBRARY, SLUG + "-setup.exe", SLUG + "-link.exe", SLUG + "-mcp.exe",
         "AntigravityAutoResume.exe", "AntigravityAutoResumeSettings.exe", "python.exe", "pythonw.exe")

# Exact contiguous constants in each image, including their neighbours.
# A further copy of even an allowed spelling fails.
ALLOW = {
    ".codex.codex-auto-resume":
        "app-antigravity/src/forbidden.rs:8 refuses both profile directories",
    "codex-auto-resumegrok-auto-resumeantigravity-auto-resumeclaude-auto-resume":
        "car-machine/src/app/ids.rs:41 identifies the four products by slug",
    "[codex-auto-resume:[grok-auto-resume:[antigravity-auto-resume:[claude-auto-resume:":
        "car-machine/src/app/ids.rs:54 distinguishes the four continuation markers",
}
# The 0.1.4 codecs and product-names/src/antigravity.rs:97-107 use these
# wire tags. A debug build also retains copies of the whole names table.
TABLES = {EXE: 5, LIBRARY: 4, "AntigravityAutoResumeSettings.exe": 1}
TAGS = (
    "antigravity-auto-resume-desktop-compat/1codex-auto-resume-compat-cache/1"
    "codex-auto-resume-compat-report/1antigravity-auto-resume-diagnostics/1",
    "antigravity-auto-resume/power-tasks/1codex-auto-resume-compat-advanced/1"
    "antigravity-auto-resume-measurement/1",
)


def expected(name):
    if name in (EXE, LIBRARY):
        yield from ALLOW
        yield "unknownrejectedformatcodex-auto-resume-compat-cache/1originmainfile"
        yield "codex-auto-resume-compat-report/1checked_atproductenginedataoverall"
    for _ in range(TABLES.get(name, 0)):
        yield from TAGS


# The same scope as second_product.SPELLED, extended to all sisters.
# Other human words are listed for the shared core.
FOREIGN = re.compile(r"(?:codex|grok|claude)(?:[-_ ]?auto[-_ ]?resume|_ar_|-plugin/)", re.I)


def issues(name, data):
    errors = Counter()
    # Each name is ASCII. Searching its bytes also finds it inside UTF-8
    # sentences and a wide search has no assumption about PE alignment.
    for encoding in ("utf8", "utf-16-le"):
        if encoding == "utf8":
            for literal, count in Counter(expected(name)).items():
                encoded = literal.encode()
                seen = data.count(encoded)
                if seen < count:
                    errors["stale: " + literal] += count - seen
                data = data.replace(encoded, b"\\0" * len(encoded), count)
        # Narrow the search before decoding, including odd offsets.
        lower = data.lower()
        for start in (m for word in ("codex", "grok", "claude")
                      for m in re.finditer(word.encode(encoding), lower)):
            text = data[start.start():start.start() + 120].decode(encoding, "replace")
            hit = FOREIGN.match(text)
            if hit:
                rest = text[hit.end():]
                suffix = re.match(r"[-a-zA-Z_0-9/]*", rest)[0].split("env_")[0]
                if suffix.startswith("-compat-") and "/1" in suffix:
                    suffix = suffix.partition("/1")[0] + "/1"
                prefix = data[max(0, start.start() - 12):start.start()].decode(encoding, "ignore")
                before = next((s for s in ("app/.", "env_", "__") if prefix.endswith(s)), "")
                if hit[0].lower().endswith("-plugin/") and rest.startswith("plugin.json"):
                    suffix = "plugin.json"
                errors[encoding + " " + before + hit[0] + suffix] += 1
    return errors


def prove():
    sample = b"\0".join(key.encode() for key in expected(EXE))
    assert not issues(EXE, sample)
    for literal in set(expected(EXE)):
        assert issues(EXE, sample + literal.encode())
        assert any(err.startswith("stale:") for err in issues(EXE, sample.replace(literal.encode(), b"")))
    assert issues(EXE, sample + sample)
    assert issues("python.exe", sample)
    assert issues(EXE, sample + b"Codex Auto Resume")
    assert issues(EXE, sample + b"app/.codex-plugin/plugin.json") == {
        "utf8 app/.codex-plugin/plugin.json": 1
    }
    assert issues(EXE, sample + b"env_codex_ar_render_plan") == {"utf8 env_codex_ar_render_plan": 1}
    assert issues(EXE, sample + b"__CODEX_AUTO_RESUME") == {"utf8 __CODEX_AUTO_RESUME": 1}
    for encoding in ("utf8", "utf-16-le"):
        for prefix in (b"", b"!"):
            assert issues(EXE, sample + prefix + "CoDeX_Auto_Resume".encode(encoding))


def main():
    prove()
    script = Path(__file__).resolve().parents[2] / "aar-product/assets/panel/panel.js"
    body = script.read_bytes()
    assert body.count(b"__ANTIGRAVITY_AUTO_RESUME") == 10 and b"__CODEX_AUTO_RESUME" not in body
    print("new, duplicate, moved and stale name checks passed", flush=True)
    bad = False
    for name in FILES:
        errors = issues(name, (DEBUG / name).read_bytes())
        for problem, count in sorted(errors.items()):
            print(name, count, problem, flush=True)
        bad |= bool(errors)
    if bad:
        raise SystemExit("foreign names remain")
    print("9 images passed the foreign name scan")


if __name__ == "__main__":
    main()
