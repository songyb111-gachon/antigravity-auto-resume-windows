# Source this before a build that is checked for its bytes or its paths (PLAN.md 2, toolchain-check.md section 4):
#
#     . tools/rustflags.sh             # from the workspace folder; sets RUSTFLAGS
#     . tools/rustflags.sh release     # the same, and no PDB at all (see below)
#
# .cargo/config.toml holds the flags that need no path (+crt-static, /Brepro, /PDBALTPATH). The `--remap-path-prefix` flags need the
# absolute path of this checkout, of CARGO_HOME (where a dependency's source is read from, and so what its panic
# locations record) and of RUSTUP_HOME, and a config file cannot name those. RUSTFLAGS replaces the config's rustflags
# whole, so this script repeats them; tests/ on the Rust branch holds the two lists to each other.
#
# `release`: a PDB records the linker's command line, the object files' folders and the toolchain's natvis paths - the
# builder's profile path, whatever is remapped - and PLAN.md 6.6 ships none. A build whose binaries are shipped or
# compared (the edition rebuild check, the release build) links with /DEBUG:NONE, so there is no PDB to leak or to ship.
# Ordinary builds keep their PDB for the debugger.
#
# +crt-static (seat crtfix): every build, release or test, links the C runtime into each program, so none imports
# VCRUNTIME140.dll - which a clean Windows lacks - and a test build is linked as the shipped one is.
#
# The workspace is the folder that holds this tools/ folder; it is remapped to /build, so two checkouts in different
# folders build the same bytes (a path under the checkout is recorded relative to it by cargo already, a dependency's is not).
_car_win() { local p bs; bs='\'; p="$(cd "$1" 2>/dev/null && pwd -W)"; printf '%s' "${p//\//$bs}"; }
_car_ws="$(_car_win "$(dirname "${BASH_SOURCE[0]}")/..")"
_car_cargo="$(_car_win "${CARGO_HOME:-$HOME/.cargo}")"
_car_rustup="$(_car_win "${RUSTUP_HOME:-$HOME/.rustup}")"
# The repository (the folder above the standard workspace, found by its car-host crate): the advanced workspace builds
# car-host and car-policy from src/rust/crates, outside its own folder, so their panic locations would name the checkout.
# Remapped first: where both match, rustc applies the last, so a workspace's own files stay /build.
_car_repo=""; _car_up="$(dirname "${BASH_SOURCE[0]}")/.."
for _car_i in 1 2 3; do
    _car_up="$_car_up/.."
    if [ -f "$_car_up/rust/crates/car-host/Cargo.toml" ]; then _car_repo="--remap-path-prefix=$(_car_win "$_car_up")=/repo "; break; fi
done
export RUSTFLAGS="${_car_repo}--remap-path-prefix=${_car_ws}=/build --remap-path-prefix=${_car_cargo}=/cargo --remap-path-prefix=${_car_rustup}=/rustup -C target-feature=+crt-static -C link-arg=/Brepro -C link-arg=/PDBALTPATH:%_PDB%"
if [ "${1:-}" = "release" ]; then export RUSTFLAGS="$RUSTFLAGS -C link-arg=/DEBUG:NONE"; fi
# The rustc wrapper (seat reprofix): a workspace whose repository is found two folders up, not one, reaches crates outside
# its own root by path, and cargo hashes those by their ABSOLUTE path into `-C metadata` (and so into the metadata of every
# crate above them), which reaches symbol order and so the bytes: its programs differed by checkout folder, which no
# --remap-path-prefix touches (`profile.trim-paths`, cargo's own way out, is nightly-only in 1.100). A release build there
# goes through tools/metaseed.rs, built here with the pinned rustc into the target folder, which gives those crates a
# metadata of what they are without the folder (its header says how). One folder up - the workspace that reaches nothing
# outside its root - gets no wrapper, so its bytes are what they were. A wrapper of ours from an earlier sourcing goes.
case "${RUSTC_WRAPPER:-}" in *metaseed.exe) unset RUSTC_WRAPPER CAR_METASEED_ROOT ;; esac
if [ "${1:-}" = "release" ] && [ -n "$_car_repo" ] && [ "$_car_i" -gt 1 ]; then
    _car_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
    _car_seed="${CARGO_TARGET_DIR:-$_car_dir/target}/car-metaseed"
    if [ ! -f "$_car_seed/metaseed.exe" ] || [ "$_car_dir/tools/metaseed.rs" -nt "$_car_seed/metaseed.exe" ]; then
        mkdir -p "$_car_seed" && (cd "$_car_dir" && rustc --edition 2024 -O -C link-arg=/DEBUG:NONE -o "$_car_seed/metaseed.exe" tools/metaseed.rs) || return 1
    fi
    export RUSTC_WRAPPER="$(_car_win "$_car_seed")\metaseed.exe" CAR_METASEED_ROOT="$(_car_win "$_car_up")"
fi
unset _car_ws _car_cargo _car_rustup _car_repo _car_up _car_i _car_dir _car_seed
