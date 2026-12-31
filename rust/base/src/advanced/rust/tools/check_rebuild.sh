#!/usr/bin/env bash
# The standard binaries must not depend on whether the advanced folder exists (PLAN.md 1.1, the edition audit's check (e)).
#
#     bash src/advanced/rust/tools/check_rebuild.sh [--keep] [REF]      # from inside the repository; REF defaults to HEAD
#
# Builds the standard workspace's release binaries twice from REF, in two different folders of a scratch directory:
# once from an archive that holds both workspaces (the advanced one is built there too), once from an archive that
# holds only rust/. Then compares every .exe and .dll byte for byte, and counts the profile path in each (the Windows
# user name, the scratch folders, the cargo and rustup homes; tools/profile_scan.py, whose one allowance is the publisher
# handle `songyb111-gachon` and which proves its own rules on planted cases first). Exit 0 only if they are identical and
# clean.
# The advanced workspace is built a second time from nothing - its target/ deleted - in the same folder, and its .exe
# and .dll compared to the first build's: two builds of one tree are the same bytes (seat gate2twin, the twin of v0.6.26's
# test_two_builds_are_the_same_bytes_once_normalised for the C# hook launcher, Rust since P6 Q4). With
# CAR_REBUILD_ADVANCED_ELSEWHERE=1 it is built instead in two other folders, as the tag's test built in another one: twice/
# and a deeper one (elsewhere/.../checkout, a longer path), and each compared to the first. cargo gives the standard crates
# the advanced workspace reaches by path (car-bin, car-platform, ...: outside its root) a metadata hash of their absolute
# path (measured 2026-11-29, seat gate2twin); tools/rustflags.sh's rustc wrapper (tools/metaseed.rs, seat reprofix) gives
# them one without the folder, and this is its proof. The profile-path scan also looks for every checkout folder's own
# absolute path (both slash forms), so a binary that names its checkout fails even where the scratch path is short. Each
# comparison requires the launcher it is the twin for: codex-auto-resume-mcp.exe in the standard one (the tag's
# test_edition_window compared the launcher with and without the advanced tree), codex-auto-resume-hook.exe in the
# advanced one. Every archive carries .codex-plugin: car-bin's build.rs reads the manifest for the MCP launcher's
# version resource.
# CAR_REBUILD_DIR names the folder the scratch directory is made in (default: the temporary one). Every run works in a new
# folder of its own there and removes that one alone when it exits, passed, failed or stopped; --keep leaves it for a scan.
# Nothing else is ever removed: not what an earlier --keep left, not what the named folder held.
set -euo pipefail
keep=0
ref=HEAD
for argument in "$@"; do
    case $argument in
        --keep) keep=1 ;;
        -*) echo "check_rebuild.sh: unknown option $argument" >&2; exit 2 ;;
        *) ref=$argument ;;
    esac
done
repo="$(git rev-parse --show-toplevel)"
prefix=""
if git -C "$repo" cat-file -e "$ref:src/rust/Cargo.toml" 2>/dev/null; then
    prefix=src/
else
    git -C "$repo" cat-file -e "$ref:rust/Cargo.toml"
fi
python "$repo/src/advanced/rust/tools/profile_scan.py" --self-test
if [ -n "${CAR_REBUILD_DIR:-}" ]; then
    mkdir -p "$CAR_REBUILD_DIR"
    work="$(mktemp -d "$CAR_REBUILD_DIR/run.XXXXXX")"
else
    work="$(mktemp -d)"
fi
cleanup() {
    if [ "$keep" = 1 ]; then
        echo "scratch kept (--keep): $work"
    else
        rm -rf -- "$work"
    fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM
echo "scratch: $work ($([ "$keep" = 1 ] && echo "kept: --keep" || echo "removed when this script exits"))"
mkdir -p "$work/with" "$work/without" "$work/twice"
git -C "$repo" archive "$ref" "${prefix}rust" "${prefix}advanced" .codex-plugin assets/codex-auto-resume.ico | tar -x -C "$work/with"
git -C "$repo" archive "$ref" "${prefix}rust" .codex-plugin assets/codex-auto-resume.ico | tar -x -C "$work/without"
elsewhere="${CAR_REBUILD_ADVANCED_ELSEWHERE:-}"
third="$work/elsewhere/a-much-longer-folder/than-the-first/checkout"
if [ -n "$elsewhere" ]; then
    mkdir -p "$third"
    for folder in "$work/twice" "$third"; do
        git -C "$repo" archive "$ref" "${prefix}rust" "${prefix}advanced" .codex-plugin assets/codex-auto-resume.ico | tar -x -C "$folder"
        test -d "$folder/${prefix}advanced/rust"
    done
fi
test -d "$work/with/${prefix}advanced/rust" && ! test -e "$work/without/${prefix}advanced"

build() {
    (cd "$1" && . tools/rustflags.sh release && cargo build --release --locked --jobs "${CARGO_BUILD_JOBS:-4}")
}
build "$work/with/${prefix}rust"
build "$work/with/${prefix}advanced/rust"
build "$work/without/${prefix}rust"
if [ -n "$elsewhere" ]; then
    second="$work/twice/${prefix}advanced/rust"
    build "$second"
    build "$third/${prefix}advanced/rust"
else
    # The first build's programs kept aside, then the same folder built again from nothing.
    second="$work/twice/${prefix}advanced/rust"
    mkdir -p "$second/target/release"
    (cd "$work/with/${prefix}advanced/rust/target/release" && cp -- *.exe *.dll "$second/target/release/")
    rm -rf -- "$work/with/${prefix}advanced/rust/target"
    build "$work/with/${prefix}advanced/rust"
fi

status=0
# compare FIRST SECOND REQUIRED...: every .exe and .dll of FIRST's release folder against SECOND's; each REQUIRED must be present.
compare() {
    local names name a b required
    names="$(cd "$1/target/release" && ls *.exe *.dll)"
    for required in "${@:3}"; do
        if [ ! -f "$1/target/release/$required" ]; then
            echo "MISSING   $required is not among $1's binaries"
            status=1
        fi
    done
    for name in $names; do
        a="$(sha256sum "$1/target/release/$name" | cut -d' ' -f1)"
        b="$(sha256sum "$2/target/release/$name" 2>/dev/null | cut -d' ' -f1 || true)"
        if [ "$a" = "$b" ]; then echo "same      $a  $name"; else echo "DIFFERENT $name: $a vs ${b:-none}"; status=1; fi
    done
}
echo "standard, with and without the advanced tree:"
compare "$work/with/${prefix}rust" "$work/without/${prefix}rust" codex-auto-resume-mcp.exe CodexAutoResumeSettings.exe CodexAutoResume.exe car-setup-carrier.exe
echo "advanced, built twice ($([ -n "$elsewhere" ] && echo "in two folders" || echo "in one folder, from nothing")):"
compare "$work/with/${prefix}advanced/rust" "$second" codex-auto-resume-hook.exe CodexAutoResumeSettingsAdvanced.exe
if [ -n "$elsewhere" ]; then
    echo "advanced, built a third time in a deeper folder:"
    compare "$work/with/${prefix}advanced/rust" "$third/${prefix}advanced/rust" codex-auto-resume-hook.exe CodexAutoResumeSettingsAdvanced.exe
fi
checkouts=()
for folder in "$work/with" "$work/without" "$work/twice" "$third"; do
    if [ -d "$folder/${prefix}rust" ]; then checkouts+=("$(cd "$folder" && pwd -W)"); fi
done
python "$repo/src/advanced/rust/tools/profile_scan.py" "$work" "$(basename "${USERPROFILE:-$HOME}")" "${checkouts[@]}" || status=1
exit $status
