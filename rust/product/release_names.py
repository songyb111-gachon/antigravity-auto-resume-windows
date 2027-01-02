"""Names which have no place in the Standard images, even in a file probe."""


# The common slug and continuation checks and the old compatibility formats
# remain. None needs the other products' publishers, panel or setup paths.
FORBIDDEN = (
    "claude-plugin", "claude-auto-resume.exe", "codex-auto-resume.exe", "codex-plugin/",
    "codex-auto-resume-windows", "auto-resume-relay@auto-resume", "__CODEX_AUTO_RESUME",
    "env_codex_ar_", "ANTIGRAVITY_AUTO_RESUME_TEST_CORE",
)


def reject(name, data, *, debug=False):
    # Debug code retains copies of the complete product table, including
    # the local test command names. The optimized archive must not.
    for marker in FORBIDDEN:
        if debug and marker == "ANTIGRAVITY_AUTO_RESUME_TEST_CORE":
            continue
        for encoding in ("utf8", "utf-16-le"):
            if marker.encode(encoding) in data:
                raise ValueError(f"{marker} in {name}")
