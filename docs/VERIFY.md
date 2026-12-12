# Verifying a release

How to check that the setup program or the archive you are about to install is the one this
project published, what the Dashboard's update check checks for you, how to rebuild a release
yourself, and what none of that covers.

A release can publish two editions, and every check below applies to each file it installs from,
with that file's own name and its own `.sha256`:

| Edition | Archive | Setup program |
| --- | --- | --- |
| Standard | `AntigravityAutoResume-vX.Y.Z-win-x64.zip` | `AntigravityAutoResume-Setup-vX.Y.Z.exe` |
| Advanced | `AntigravityAutoResume-Advanced-vX.Y.Z-win-x64.zip` | `AntigravityAutoResume-Advanced-Setup-vX.Y.Z.exe` |

The first release publishes the standard edition alone. The commands below use the standard
names; for the advanced edition, once it is published, put its names in their place. One
attestation names every file a release publishes, so `gh attestation verify` finds it for whichever
file you give it, and it is worth running on the setup program and on the archive alike. Each
edition's archive has a pin of its own in `scripts/release.json` (step 3 below).

<!-- TODO(port): the release workflow (.github/workflows-disabled/release.yml) and the update feed
(scripts/release.json "repository_configured": false) are switched off until the first release; the steps
below describe them as they will run once they are switched on. -->

## Why it is worth doing

What you extract from the release archive - or what the setup program unpacks for you - runs as
you. It installs a watcher that, unless you opt out, starts at every sign-in and can send messages
into your Antigravity conversations, and it installs a plugin into Antigravity whose send relay
Antigravity runs ([PLUGIN.md](PLUGIN.md)).

`Install.cmd` does not check the archive it came in. By the time it runs, the archive has
already been unpacked, and the installer cannot tell a genuine download from a modified
one. The check has to happen before you extract, and on the manual route you are the one
who makes it.

The programs and scripts this project builds are not code-signed (the bundled Python
interpreter keeps the signatures it was published with: the Python Software Foundation's,
and Microsoft's on the two Visual C++ runtime DLLs; see [Code signing](#code-signing)), so
the Windows dialog that would normally name a publisher has no publisher to name for them.
The digest is the check.

## Before you run a downloaded setup program

`AntigravityAutoResume-Setup-vX.Y.Z.exe` is the release archive in one file: it carries
`AntigravityAutoResume-vX.Y.Z-win-x64.zip` byte for byte, unpacks it into a new folder of its own in
your temporary folder, runs that archive's `Install.cmd` there and removes the folder. So checking
the setup program is checking what it carries. From the
[releases page](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/releases), download
it and the `.sha256` file published beside it. Do not run it yet. In PowerShell, in the folder you
saved them to:

1. **Compare it with the `.sha256` published beside it.**

   ```powershell
   $hash = (Get-FileHash .\AntigravityAutoResume-Setup-vX.Y.Z.exe -Algorithm SHA256).Hash
   $hash -eq ((Get-Content .\AntigravityAutoResume-Setup-vX.Y.Z.exe.sha256 -Raw) -split '\s+')[0]
   ```

2. **If you have the GitHub CLI, check the build provenance**, as step 4 of the archive's list
   below does: the one attestation of a release names every file it publishes, the setup programs
   too.

   ```powershell
   gh attestation verify .\AntigravityAutoResume-Setup-vX.Y.Z.exe `
       --repo songyb111-gachon/antigravity-auto-resume-windows `
       --signer-workflow songyb111-gachon/antigravity-auto-resume-windows/.github/workflows/release.yml `
       --source-ref refs/tags/vX.Y.Z
   ```

   For the advanced edition's setup program, the same command with
   `.\AntigravityAutoResume-Advanced-Setup-vX.Y.Z.exe`.

Then double-click it. It is not code-signed, so SmartScreen may show *Windows protected your PC*:
choose **More info**, then **Run anyway** (see [Code signing](#code-signing)).

`scripts/release.json` pins archives, not setup programs, so step 3 of the archive's list has no
counterpart here. What ties a setup program to that pin is the archive it carries: in a checkout of
the tag, with the published archive, setup program and its `.sha256` in `build/dist`,
`python build/make_setup.py --check` reads the archive out of the setup program and compares it
with the one beside it byte for byte, and builds the setup program again around that archive and
compares the two (see [Rebuilding a release yourself](#rebuilding-a-release-yourself)); the
archive's own digest is then the one step 3 compares. For the advanced edition's pair, add
`--edition advanced`.

The setup program checks the archive it carries against the SHA-256 compiled in beside it, and
stops when they differ. That catches a damaged download or disk, not a replaced file: whoever could
change the archive inside could change the digest beside it. The checks above are what tell you it
is the file this project published.

## Before you extract a downloaded archive

From the [releases page](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/releases),
download `AntigravityAutoResume-vX.Y.Z-win-x64.zip` and the `.sha256` file published beside it.
Do not extract anything yet. In PowerShell, in the folder you saved them to:

1. **Hash the archive.**

   ```powershell
   (Get-FileHash .\AntigravityAutoResume-vX.Y.Z-win-x64.zip -Algorithm SHA256).Hash
   ```

   `Get-FileHash` prints the digest in upper case; the published values are lower case.
   Compare them ignoring case. PowerShell's `-eq` already does, so each comparison below
   prints `True` or `False`.

2. **Compare it with the `.sha256` published beside the archive.**

   ```powershell
   $hash = (Get-FileHash .\AntigravityAutoResume-vX.Y.Z-win-x64.zip -Algorithm SHA256).Hash
   $hash -eq ((Get-Content .\AntigravityAutoResume-vX.Y.Z-win-x64.zip.sha256 -Raw) -split '\s+')[0]
   ```

   The release page also shows a SHA-256 digest beside each asset, computed by GitHub from
   the file it stores. It should be the same value.

3. **Compare it with the digest pinned for that version on `main`.** Open
   [`scripts/release.json` on the main branch](https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/scripts/release.json)
   and find the version, without its leading `v`, in the `sha256` table - for the advanced
   edition's archive, in the `sha256` table inside `advanced`. A version is pinned in both tables
   in the same commit. Then:

   ```powershell
   $hash -eq '<the value listed for X.Y.Z>'
   ```

   Read it from `main`. The archive contains `release.json` itself, so it cannot contain
   its own digest. The pin is committed after the release is published, so the copy at
   the tag, committed before that, does not have that version's digest either (at most a
   `null` placeholder, which the update check treats as absent).

4. **If you have the [GitHub CLI](https://cli.github.com/), check the build provenance.**

   ```powershell
   gh attestation verify .\AntigravityAutoResume-vX.Y.Z-win-x64.zip `
       --repo songyb111-gachon/antigravity-auto-resume-windows `
       --signer-workflow songyb111-gachon/antigravity-auto-resume-windows/.github/workflows/release.yml `
       --source-ref refs/tags/vX.Y.Z
   ```

   This succeeds only if an attestation exists for exactly this file's digest, signed for
   a run of `.github/workflows/release.yml` in this repository for the tag `vX.Y.Z`.
   Without `--signer-workflow` and `--source-ref`, the command accepts an attestation from
   any workflow run in the repository, on any branch or tag.

   The attestation also names a commit: the one that was built. The release workflow publishes
   only from a tag push.

   **If you do not have the GitHub CLI**, the same attestation can be checked with
   `sigstore-python`. Install it into a throwaway virtual environment, fetch the bundle for the
   digest you measured, and verify:

   ```powershell
   py -3 -m venv .\sigstore-venv
   .\sigstore-venv\Scripts\python.exe -m pip install sigstore
   $digest = (Get-FileHash .\AntigravityAutoResume-vX.Y.Z-win-x64.zip -Algorithm SHA256).Hash.ToLower()
   $url = "https://api.github.com/repos/songyb111-gachon/antigravity-auto-resume-windows/attestations/sha256:$digest"
   (Invoke-WebRequest $url -UseBasicParsing).Content |
       ConvertFrom-Json | ForEach-Object { $_.attestations[0].bundle } |
       ConvertTo-Json -Depth 40 | Set-Content bundle.sigstore.json -Encoding utf8
   .\sigstore-venv\Scripts\python.exe -m sigstore verify identity `
       --bundle bundle.sigstore.json `
       --cert-identity "https://github.com/songyb111-gachon/antigravity-auto-resume-windows/.github/workflows/release.yml@refs/tags/vX.Y.Z" `
       --cert-oidc-issuer "https://token.actions.githubusercontent.com" `
       .\AntigravityAutoResume-vX.Y.Z-win-x64.zip
   ```

   This is the same question `gh attestation verify` asks, by a different road: the
   signature under the short-lived Fulcio certificate, that certificate's chain to the
   Sigstore root, the certificate-transparency timestamp embedded in it, and the entry in
   the Rekor transparency log. It still does not tell you three things: the Sigstore root is
   trusted on first use, the bundle carries no separate timestamp authority, and provenance says
   a workflow produced these bytes, not that the workflow builds what it claims to.

Extract the archive and run `Install.cmd` only when every check you made agrees. If any of
them disagrees, do not extract it: delete the file and open an issue with the version and
the values you got.

A pre-release - a tag with a suffix, such as `vX.Y.Z-alpha` - is never in the pin table, and
that is deliberate: the table's keys are releases, and `releases/latest` does not answer with a
pre-release. The Dashboard's update check can offer a newer one, and installs it only when you say
yes, checked against the `.sha256` published beside it - step 2 of the list above, done for you.
For a pre-release, steps 1, 2 and 4 are the whole check, with `--source-ref refs/tags/vX.Y.Z-alpha`
in step 4, and step 3 does not apply.

*Install another version...* on the Dashboard's Diagnostics page checks a picked version the same
way: against the digest pinned for that edition and version in the installed copy's
`scripts/release.json` where there is one - it holds the pins of the releases published before the
version you have - and otherwise against the `.sha256` published beside it, saying which; a version
published with neither is greyed and never fetched. Its archive then goes through every contents
check below, and nothing from it runs, and nothing of your state is converted, until all of them
passed. It does not check the attestation either.

A version that is on the releases page but missing from the table was published recently, and its
pin commit has not landed yet. You can wait for it, or rely on the `.sha256` and the attestation,
knowing what each one does and does not prove:

| Check | What it tells you | What it does not |
| --- | --- | --- |
| `.sha256` beside the archive | The download is intact: you have the file GitHub is serving. | Who put it there. It comes from the same place as the archive, so a replaced archive can come with a matching replaced `.sha256`. |
| Digest on the release page | The same, computed by GitHub rather than by the workflow. | The same. |
| Digest pinned in `release.json` on `main` | The file is the one the maintainer recorded after publication, through a separate channel: a commit in the repository's history rather than a release file. Changing it takes another commit on `main`, which shows in the history unless someone with write access rewrites that history with a force-push. | That the file was built from the tagged source. The maintainer took the digest from the published file. |
| `gh attestation verify`, with the options in step 4 | The file was built by a run of the release workflow in this repository for that tag, from the commit the attestation names. | That the commit contains what you would want it to. |
| Rebuilding it yourself | The bytes come from the tagged source. | See [the limitation](#what-a-rebuild-can-and-cannot-show-today) below. |

<!-- TODO(port): Codex Auto Resume's repository refuses force pushes and deletion of main through a
ruleset; whether this repository has the same protection is not recorded. Say so here once it is set. -->

## What the update check checks for you

When the Dashboard checks for updates and you choose to install one, or you use *Install another
version...*, the installed `scripts/bootstrap.ps1` makes these checks itself, before anything from
the archive runs:

- It fetches the installed edition's archive, by that edition's own name, and checks it against
  that edition's own pin. An update stays in the edition that is installed. It refuses an archive
  of the other edition: one that holds anything of the advanced package when the standard edition
  was asked for, and one without the package when the advanced edition was. Moving to the other
  edition is a reinstall you ask for, and it is said before anything is fetched.
- It downloads from one URL shape, built from constants in `scripts/release.json` and a version it
  read from GitHub's own answer, never from anything you type.
- It uses HTTPS with TLS 1.2 at minimum, and refuses the download unless the final host,
  after redirects, is `github.com`, `objects.githubusercontent.com` or
  `release-assets.githubusercontent.com`.
- It compares the archive's SHA-256 with the digest pinned in the installed copy of
  `scripts/release.json` when that version has one, and otherwise with the `.sha256` published
  beside it, and says which. An update is normally the second case: a release published after the
  one you have cannot have been pinned in it.
- It checks that the archive holds the files every release must contain (the interpreter, the
  settings window, the Antigravity plugin, the setup script, the installer and `Install.cmd`), that
  the payload root holds the settings window and its icon and nothing else - the installer copies
  that root into the installation home - that the manifest inside names this product at this
  version, and that no entry escapes the folder it is extracted into.
- Any failure stops, and the script then deletes its working copy of the download.

It does not check the attestation. When the installed version already matches, it downloads nothing.

<!-- TODO(port): the release's required file list still names v0.6.26's MCP server, its launcher and
.mcp.json (build/make_release.py), and does not yet require antigravity-plugin/ (that part of d3bf21d was
reverted in 3a4f1a2, plans/HANDOFF.md Next 8). Match the list above to the code once it lands, and keep the
MCP files only if they survive the port (plans/PORT-MAP.md, row "Codex plugin + MCP settings panel"). -->

## Rebuilding a release yourself

A rebuild compares a published archive with what its tagged source produces. You need:

- Windows 10 or 11 with .NET Framework 4.8, whose C# compiler the build uses. Windows 11
  and Windows 10 version 1903 or later include it; an older Windows 10 build, such as
  LTSC 2019, comes with 4.7.2, so for a digest comparison install 4.8 first.
- Git.
- Python on `PATH`. The build runs on Python 3.13 or newer, but for a digest comparison
  use the Python the tag's release workflow used. The archive is written by the `zipfile` and
  `zlib` modules of the Python that runs `build/make_release.py`, and on Windows, Python 3.14 and
  later use a different zlib implementation (zlib-ng), so a 3.13 and a 3.14 build write different
  archives from identical files. `python -c "import zlib; print(zlib.ZLIB_RUNTIME_VERSION)"`
  prints the zlib yours uses: `1.3.1` on 3.13, `1.3.1.zlib-ng` on 3.14. The tag's `release.yml`
  names the exact Python it installs (3.14.10 for the workflow now); use that one for a digest
  comparison.

No administrator rights are needed. The build downloads the embeddable Python it bundles
from python.org and refuses it unless its SHA-256 matches the one written in
`build/make_release.py`. It then takes out of its copy what the product never uses, by the list in
`build/runtime_keep.json`, and stops if any module of the staged code no longer imports under what
is left. So the `python.exe`, `pythonw.exe` and DLLs an archive carries are python.org's files
unchanged, while its standard-library ZIP holds fewer modules than python.org's and is packed again.

Start from a fresh clone. The archive packs source files, so their line endings are part
of its bytes, and an existing working tree may have been checked out under different
settings (see [below](#how-the-build-is-made-reproducible)).

```powershell
git clone --branch vX.Y.Z --depth 1 https://github.com/songyb111-gachon/antigravity-auto-resume-windows.git
cd antigravity-auto-resume-windows
git rev-parse HEAD
powershell -ExecutionPolicy Bypass -File build/make_gui.ps1
python build/make_release.py
Get-Content .\build\dist\AntigravityAutoResume-vX.Y.Z-win-x64.zip.sha256
```

`git rev-parse HEAD` prints the commit you built; it should be the commit the attestation
names. The last line should match the published `.sha256` and the digest pinned on
`main`. If it does, the published archive is exactly what that source produces.

For the advanced edition of a release that publishes one, build its window and its archive too,
then compare as above:

```powershell
powershell -ExecutionPolicy Bypass -File build/make_gui.ps1 -Edition advanced
python build/make_release.py --edition advanced
Get-Content .\build\dist\AntigravityAutoResume-Advanced-vX.Y.Z-win-x64.zip.sha256
python build/edition_audit.py
```

The last command is the proof the release workflow runs before anything is published: from the
two archives and the two setup programs in `build\dist`, that the standard ones hold nothing of the
advanced edition, that the standard archive built again with `advanced/` deleted is the same file,
and that every standard entry is in the advanced archive unchanged. It rebuilds the standard
edition to do so, so it needs what a release build needs.

`build/make_release.py` also writes `AntigravityAutoResume-Setup-vX.Y.Z.exe` beside the archive,
compiled around it, with its own `.sha256`; that should match the published one too. To check a
published setup program against a published archive instead, put both, with the setup program's
`.sha256`, in `build\dist` and run `python build/make_setup.py --check`: it reads the archive out of
the setup program and compares it with the one beside it byte for byte, compares the setup program
with its `.sha256`, and builds the setup program again around that archive and compares the two.
The release workflow runs the same check before anything is published.

`build/make_gui.ps1` prints the compiler it used (a `compiler` line with its version) and the
SHA-256 of each executable it built. The release run's log in the repository's Actions tab has
the same lines while GitHub retains the run's logs, which is for the repository's retention
period (90 days unless the repository sets otherwise), and GitHub shows them only to signed-in
users. In that log, the step that builds the executables a second time prints each one's digest
again. Comparing those tells you whether a difference is in the compiled programs or somewhere
else.

### How the build is made reproducible

- The in-box C# compiler has no `/deterministic` switch. Two builds of the same source
  differ, as measured, in exactly two fields: the PE header's timestamp and the module's random version
  GUID (MVID). `build/normalize_pe.py` sets the timestamp to a constant and replaces the
  GUID with one derived from the module's own content. It refuses a file that fails its
  structural checks, for example one with a debug directory or a PE checksum. It also
  refuses an executable holding a class the compiler named with a random GUID, which a long
  string `switch` produces, so such a build fails rather than producing bytes a rebuild
  cannot match.
- `build/make_release.py` writes the archive with a fixed file order, fixed entry
  timestamps and a fixed compression level, and puts no path from the build machine in
  it. The compressed bytes still come from the zlib of the Python that runs it.
- `.gitattributes` checks every text file out with CRLF whatever the machine's Git
  settings, so the source files packed into the archive have the same line endings on
  every fresh checkout. The repository itself stores LF.
- The release workflow builds the executables twice and refuses to continue if the two
  builds differ.

### What a rebuild can and cannot show today

The build machinery is the one this project was based on, unchanged. There, two builds from two
fresh clones of one commit, on one machine with the same compiler and Python, produced a
byte-identical archive, and an archive published by GitHub's runner matched a rebuild on a
different Windows machine with the same in-box compiler build. No release of this product has been
compared that way yet.

<!-- TODO(port): record this product's own first cross-machine comparison (published archive against a
rebuild of its tag) and its evidence file; docs/evidence/ still holds the base's 2026-09-13 records. -->

The result depends on the build of the in-box compiler, which can differ from one Windows
installation to another, and two *different* compiler builds have never been compared. So a match
is strong evidence. A mismatch is a reason to look closer, not proof of tampering:

- **A different compiler build.** Compare the `compiler` line your build printed with the
  one in the release run's log, while that log is retained.
- **A different Python or zlib build.** If every file inside the two archives is
  identical (the comparison below prints nothing) but the archive digests differ, the
  difference is in how the archive was written, which points to the compressor. Check
  that you built with the tag's Python and which zlib it reports.
- **Which files differ.** This compares the files inside two archives without extracting
  either. Run it in the clone, with `$published` set to where you saved the download. It
  prints nothing when every file is identical, and otherwise lists each differing file
  with the side it came from: a file whose content differs appears once for each archive,
  and a file missing from one archive appears once.

  ```powershell
  function Get-ZipDigests([string]$Zip) {
      Add-Type -AssemblyName System.IO.Compression.FileSystem
      $archive = [IO.Compression.ZipFile]::OpenRead((Resolve-Path $Zip))
      try {
          foreach ($entry in $archive.Entries) {
              $stream = $entry.Open()
              try { $digest = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash }
              finally { $stream.Dispose() }
              [pscustomobject]@{ Name = $entry.FullName; SHA256 = $digest }
          }
      } finally { $archive.Dispose() }
  }
  $published = "$HOME\Downloads\AntigravityAutoResume-vX.Y.Z-win-x64.zip"   # where you saved it
  Compare-Object (Get-ZipDigests $published) `
                 (Get-ZipDigests .\build\dist\AntigravityAutoResume-vX.Y.Z-win-x64.zip) -Property Name, SHA256
  ```

  The Python, PowerShell and batch files in the archive are copied from the checked-out source
  unchanged, so a difference in one of those is worth an issue.

## Code signing

Nothing this project builds is Authenticode-signed: not the executables, not the setup
programs, not `Install.cmd` or `Uninstall.cmd`, not the PowerShell scripts and not the Antigravity
plugin's scripts. The bundled Python interpreter - `pythonw.exe`, `python.exe` and its DLLs,
from the python.org embeddable runtime - keeps the signatures it was published with: the
Python Software Foundation's, and Microsoft's on the two Visual C++ runtime DLLs
(`vcruntime140.dll` and `vcruntime140_1.dll`).

- **The processes that run in the background are the signed interpreter.** For an installation
  from the release archive with sign-in start on, Windows starts its bundled `pythonw.exe`, and
  Antigravity starts the same `pythonw.exe` for the plugin's send relay and its Stop hook. The
  Python code they run is this project's own and is not signed.
- **What is not signed:** the settings window `AntigravityAutoResumeSettings.exe`, the setup
  programs `AntigravityAutoResume-Setup-vX.Y.Z.exe` and `AntigravityAutoResume-Advanced-Setup-vX.Y.Z.exe`,
  `Install.cmd` and `Uninstall.cmd`, and the project's scripts. A `.cmd` file cannot carry an
  Authenticode signature at all.
- The executables carry a version resource, so **Properties → Details** shows the product name,
  the version, and a copyright line naming the author. It is text in the file, not a signature:
  anyone can write it, and Windows' security prompts still name the publisher as unknown.

What you may see because of that:

- **SmartScreen, on the manual route.** Extracting a downloaded ZIP with Explorer carries
  the download's mark of the web onto the extracted files, so running `Install.cmd` may
  show *Windows protected your PC* with an unknown publisher. That warning says the file
  is unsigned and not widely seen. It does not say the file failed a check. The digest
  checks above are what tell you it is the published file.
- **SmartScreen, on the setup program.** Running the downloaded setup program may show the same
  *Windows protected your PC*; **More info**, then **Run anyway**, starts it. It is asked about
  alone: what it unpacks carries no mark of the web, so its `Install.cmd` is not asked about again.
- **Smart App Control.** On a PC where it is on, it may block the unsigned programs and
  scripts, and it offers no exception for a single file. The watcher's process is the
  signed interpreter. A block applies to what it hits - for example the setup program, the
  settings window, `Install.cmd`, the installer's PowerShell scripts, or the C# code that setup
  compiles through PowerShell to create the Start Menu shortcut. That list has not been tested
  against Smart App Control. This project does not ask you to turn Smart App Control off.

If either one blocks you, please open an issue naming the file and the message.

## What is not verified

- **The releases are not GitHub immutable releases** unless the repository turns that setting on.
  Immutability is the repository setting that makes GitHub itself refuse to change a published
  release's files or move its tag. The release workflow refuses to publish over a version that
  already has assets, but that rule binds the workflow, not everyone with write access to the
  repository, who can replace an asset by hand. What would reveal a replaced archive is the digest
  pinned on `main`, and an attestation checked against the release workflow and the tag as in
  step 4, which is why the steps above use both.
- **Tags are not signed.** Cloning `vX.Y.Z` trusts that the tag still points where it
  did. The attestation records the commit that was built, which is why the rebuild prints
  `git rev-parse HEAD`.
- **A new release has no pin for a while.** The pin is committed after publication. Until
  then, the update check falls back to the published `.sha256` and says so, and an installed copy
  never holds its own version's digest.
- **Reproducibility across machines**, as described above.
- **`Install.cmd` does not check the archive**, and **the update check does not check the
  attestation.**
- **The release workflow's Actions are pinned to full commits**, and the ones that run only in its
  publish job - downloading the built files and signing the attestation - are exercised only by a
  real tag push. Both run *before* `gh release create`: an artifact that will not download, or an
  attestation that will not sign, fails the run with nothing published.

Verifying tells you the file is the one this project published. It does not tell you the
code is safe; for what the code is allowed to do, and how that is enforced, see
[`SECURITY.md`](SECURITY.md).
