# Proposed release workflow changes

Keep the existing Python release job until both editions are ready. During the port,
the separate Windows job in `rust.yml` runs on selected pushes or dispatch with
`release_check` enabled. It retains verification files for seven days and needs the full
tag history, x64 MSVC, the toolchain pinned by rust/rust-toolchain.toml, Python 3.11+
and an offline Cargo cache for both lockfiles. Use the same Python and compression
library for both builds. Give the job enough time for two serial fat-LTO builds.

## Build and check Standard

Replace the Standard build, executable comparison, archive listing and setup checks
at release.yml lines 202–255 and 273–325 with these steps. Set the scratch homes
before calling Python. Preserve CARGO_HOME and RUSTUP_HOME for the toolchain.
Each command has its own step so that a failure stops the job.

```yaml
- name: Isolate release checks
  shell: pwsh
  run: |
    foreach ($key in 'CARGO_HOME','RUSTUP_HOME') {
      $path = [Environment]::GetEnvironmentVariable($key)
      if (!$path) { $path = Join-Path $env:USERPROFILE ('.' + $key.Split('_')[0].ToLowerInvariant()) }
      "$key=$path" >> $env:GITHUB_ENV
    }
    foreach ($key in 'USERPROFILE','HOME','APPDATA','LOCALAPPDATA','TEMP','TMP','CODEX_HOME',
                     'GEMINI_HOME','ANTIGRAVITY_HOME','ANTIGRAVITY_AUTO_RESUME_HOME',
                     'ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME') {
      $dir = Join-Path $env:GITHUB_WORKSPACE "rust/target/scratch/$key"
      New-Item -ItemType Directory -Force $dir | Out-Null
      "$key=$dir" >> $env:GITHUB_ENV
    }
    "PYTHONUTF8=1" >> $env:GITHUB_ENV

- name: Build Standard and its setup
  working-directory: rust
  run: python -B product/release.py --edition standard

- name: Verify notices and installation file replacement
  working-directory: rust
  run: python -B product/test_notices.py

- name: Build Standard again without Advanced
  working-directory: rust
  run: python -B product/test_release.py --rebuild target/b

- name: Check the native files and every published reader
  working-directory: rust
  shell: pwsh
  env:
    VERSION: ${{ steps.version.outputs.version }}
  run: |
    $ref = $env:GITHUB_REF
    $before = $env:VERSION
    if ($env:GITHUB_EVENT_NAME -eq 'workflow_dispatch') {
      $ref = "refs/tags/v$env:VERSION"
      if ($env:VERSION -eq '0.1.4') { $before = '0.1.5' }
    }
    python -B product/test_release.py --compare target/b/rust/target/standard-release/dist --ref $ref --before $before
```

For a 0.1.4 rehearsal, the exclusive upper bound 0.1.5 includes the published
0.1.4 reader. The ZIP, its name and every manifest retain the source version.
The dispatch ref is a test value. A tag push must compare the real ref.
The rebuild copies the checked-out inputs including local edits. Run on a clean
checkout in CI. No Advanced tree, original target or installed product is copied.

## Keep and publish

* For dispatch, keep only the four files under `rust/target/standard-release/dist`
  as a separate verification artifact. Never pass a rehearsal to the publish job.
* For a two-edition release, replace lines 327–347 only after the Advanced builder,
  its readers and the cross-edition audit are present. Compare shared files,
  reject unexpected Advanced additions, and check both carriers and the absence of
  the Advanced digest in Standard. Keep the release blocked until then.
* Run the core's transitive startup DLL check on a Windows runner allowed to read
  System32. The offline builder checks direct startup imports. Run Defender on
  both ZIPs, their extracted files and the carriers before uploading. A Windows
  installation smoke test still belongs on an isolated machine.
* Copy the verified four files per edition into `build/dist`. Retain the existing
  notes, title, artifact upload, Linux tag, digest and immutability checks.
  The notes generator advertises both editions. It cannot describe Standard alone.
* In the Linux listing check at lines 427–448 keep the Windows path normalization
  and edition checks. Also require these exact entries in each listing.

```bash
for entry in setup-handover.json payload/app/THIRD-PARTY-NOTICES.txt \
             payload/app/bin/antigravity-auto-resume.exe \
             payload/app/bin/aar_core.dll payload/app/bin/antigravity-auto-resume-setup.exe \
             payload/app/antigravity-plugin/sidecars/relay/relay.exe \
             payload/app/antigravity-plugin/scripts/on_stop.exe \
             payload/app/antigravity-plugin/mcp/run_mcp.exe; do
  grep -Fxq "$entry" <<<"$listing" || exit 1
done
```
