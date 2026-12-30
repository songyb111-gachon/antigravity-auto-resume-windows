"""Files the compatibility reports people send, with no step by the maintainer.

.github/workflows/community-file.yml runs this from main's own copy, in a job that holds no token
while it does. It is the planner: it reads what the job's read-only steps saved about the open
report pull requests, judges each again with build/community_check.py against main as it is now,
and writes - into its out directory, never to GitHub - the commits that would file the accepted
ones, the comment each sender is owed, and a git bundle of those commits. A second job, on a fresh
runner with no Python and no repository code, reads that bundle as data, re-derives every commit
from git, and is the only thing that writes to GitHub (community-file.yml says how).

    python build/community_file.py unseen --queue DIR
    python build/community_file.py choose --queue DIR
    python build/community_file.py plan --queue DIR --out DIR --work DIR

What it files is never the sender's bytes. A report is read by build/community_report.py and kept
as `encode(filed_copy(report))`; the index, the folder's README and the counts a release carries
(src/antigravity_auto_resume/data/reported.json) are written again from the reports on main by that same
file. One commit per filing, adding exactly one report and rewriting only those three.

The limits a person used to apply are constants here, and every number they count comes from
main's own history, never from what a pull request says:

* an account under MIN_AGE_DAYS old is closed with the date it can send again;
* one open report per account: the oldest is looked at, the others are closed;
* PER_REPORTER filings per account and PER_VERSION per Antigravity Desktop version in WINDOW_DAYS,
  counted from the `Community-reporter-id:` and `Community-report:` trailers on main; more wait;
* a Desktop version the project's data (data/antigravity_compat.json) does not name waits, unless
  it is newer than every version that data names and fewer than MAX_UNLISTED such versions are
  filed; so one sender cannot fill the counts file with invented versions, and the counts file
  keeps at least half its room. While the data names no version, at most MAX_UNLISTED versions
  have reports;
* a failure reported on a version this project's own evidence verifies waits for the maintainer;
* the repository variable COMMUNITY_AUTOFILE pauses everything unless it is unset or `on`,
  COMMUNITY_BLOCKED (numeric account ids) refuses an account, and docs/evidence/community/
  withdrawn.json refuses a withdrawn report sent again: that account, that Desktop version;
* nothing is filed while main's own tests are red, or while fewer than MIN_RATE requests of the
  hour's budget are left.

Accounts are keyed by their numeric id, which a rename does not change. A pull request is looked at
again only when its head moves, the reason it waits has passed, or main says it was filed since it
was last told (the maintainer's tool files one the filer holds back, even a blocked account's, and
this closes it as filed); at most MAX_LOOKED of them per run, so a thousand pull requests from one
account cost what one does. Nothing is decided about a pull request whose comments were not read:
the survey's page of recent comments misses older ones, so those are read one by one first
(`unseen`, at most MAX_UNSEEN and MAX_CLOSED of them), and a pull request is never told twice.

Before anything is written the tests that read the files being written (FIXED_MODULES) run on the
tree that would become main; a filing that fails them is dropped and the maintainer is told, and a
refusal or a wait decided while it was on the tip is not said: that pull request is judged again
on the next run, against a main without it. dev
takes main's filings too, keeping its Korean documents, when dev has not changed those files
itself and its own tests pass on the result; otherwise dev is left for the next run or the
maintainer's promote.py into-dev.

Every text a sender is shown is fixed (TEXTS). A value from a pull request appears only when it
already matched the pattern it had to match (community_check.shown), and no text holds a mention,
a link, a quotation mark or a backslash.

build/ never enters a release, so nothing here runs on anyone's machine. It has no network code of
its own: every process it starts is git - whose one fetch is a pull request's commits, anonymously,
from this public repository - or the fixed test modules under this interpreter.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))

import community_check as check  # noqa: E402
import community_report as reader  # noqa: E402

NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)     # no console window under a parent with none
DAY = 86400
MAX_LOOKED = 8                  # pull requests read closer, and so filed, per run
MAX_CLOSED = 10                 # closed without a closer look per run: extra and stale ones
MAX_UNSEEN = 20                 # accounts' oldest pull requests whose comments are read one by one per run
MAX_COMMITS = 20                # a pull request with more is refused from its metadata alone
MIN_AGE_DAYS = 30
PER_REPORTER, PER_VERSION, WINDOW_DAYS = 3, 5, 7
MAX_UNLISTED = 5
STALE_DAYS = 14
SEEN_MARGIN = 3600              # a run that read main before a filing reached it may speak after it
UNLISTED_AGAIN_DAYS = 7
MIN_RATE = 300
MAX_TEXT = 4096
MAX_LINES = 8                   # reasons a refusal lists; the rest are counted
GHOST = 10137                   # what GitHub shows for a deleted account
BOT = "github-actions[bot]"
MEMBERS = ("OWNER", "MEMBER", "COLLABORATOR")
BRANCH_PREFIX = check.BRANCH_PREFIX   # the branches the filer answers for, and the check requires
MAIN = "refs/remotes/origin/main"
DEV = "refs/remotes/origin/dev"
COMPAT_DATA = "src/antigravity_auto_resume/data/antigravity_compat.json"
COUNTS = "src/antigravity_auto_resume/data/reported.json"
INDEX = reader.COMMUNITY + "/index.json"
README = reader.COMMUNITY + "/README.md"
WITHDRAWN = reader.COMMUNITY + "/withdrawn.json"
WITHDRAWN_FORMAT = "antigravity-auto-resume-compat-withdrawn/1"

# The tests that read the files a filing writes: they run on the tree that would become main before
# anything is written. tests/test_community_file.py holds that every test module naming those files
# is here or says why it need not be.
FIXED_MODULES = ("tests.test_community_report", "tests.test_community_check", "tests.test_reported_data",
                 "tests.test_reported_counts", "tests.test_reported_isolation", "tests.test_credited_tree")
TEST_TIMEOUT = 20 * 60
FETCH_TIMEOUT = 120

# What the write job may put on main, and the only shapes it accepts: one added report, and the three
# files every filing writes again. community-file.yml holds these three lines verbatim, and
# tests/test_workflow_privilege.py holds them equal. POSIX extended regular expressions, so bash's
# [[ =~ ]] reads them as Python does; a login's length (at most MAX_LOGIN) is checked beside them.
REPORT_ADD = (r"^docs/evidence/community/[A-Za-z0-9](-?[A-Za-z0-9]){0,38}/antigravity-(0|[1-9][0-9]{0,4})"
              r"[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})([.][1-9][0-9]{0,4})?[.]json$")
REGENERATED = (r"^(docs/evidence/community/index[.]json|docs/evidence/community/README[.]md"
               r"|src/antigravity_auto_resume/data/reported[.]json)$")
RESERVED_LOGIN = r"^(con|prn|aux|nul|com[0-9]|lpt[0-9])$"
MAX_LOGIN = 39
# CREDIT (v0.6.20): a report whose sender chose `credit` (build/community_report.py credited) names its pull request's
# author - the login the survey has for the account's numeric id, which community_check holds equal to the report's
# folder - in the contributors list and the README's thanks line, once per person, in the order they first helped, in
# a fixed sentence. Nothing from the file is written there. The write job lets a filing set these files only as these
# shapes allow (community-file.yml holds the two patterns verbatim; tests/test_workflow_privilege.py holds them equal).
CREDITED = r"^(README[.]md|docs/CONTRIBUTORS[.]md|scripts[/]ko_branch[.]json)$"
KOREAN_CREDITED = r"^(README[.]ko[.]md|docs/CONTRIBUTORS[.]ko[.]md)$"
CONTRIBUTORS, THANKS, KO_BRANCH = "docs/CONTRIBUTORS.md", "README.md", "scripts/ko_branch.json"
CONTRIBUTORS_KO, THANKS_KO = "docs/CONTRIBUTORS.ko.md", "README.ko.md"
CREDIT_LOGIN = re.compile(r"[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})")
NEVER_CREDITED = ("songyb111-gachon",)          # the maintainer: their own evidence goes in through the admin, uncredited
CREDIT_SECTION = {False: "## People who reported, suggested and tested", True: "## 문제를 알리고, 제안하고, 시험해 주신 분들"}
CREDIT_LINE = {False: "- [@{login}](https://github.com/{login}) reported compatibility on Antigravity {version}.",
               True: "- [@{login}](https://github.com/{login}) 님은 Antigravity {version}에서 호환성을 보고해 주셨습니다."}
THANKS_LAST = re.compile(r" and (\[@[A-Za-z0-9-]{1,39}\]\(https://github\.com/[A-Za-z0-9-]{1,39}\)) among them;")
THANKS_ONE = re.compile(r" - (\[@[A-Za-z0-9-]{1,39}\]\(https://github\.com/[A-Za-z0-9-]{1,39}\)) among them;")
THANKS_KO_END = " 님 등)"

# The commit that files a report, word for word; the write job rebuilds it from the trailers and
# refuses a commit whose message is anything else. No quotation mark, backslash, percent sign,
# dollar sign or backtick, so bash's printf builds it and JSON carries it with only newlines escaped.
COMMIT_SUBJECT = "Community report: Antigravity %s from %s"
COMMIT_BODY = ("Filed by .github/workflows/community-file.yml from the pull request named below: the counts,"
               " states and times the sender measured, with every conclusion recomputed from its records and"
               " every sentence replaced by ours. It raises the tier of no version.")
DEV_MESSAGE = ("Take the community reports on main into dev; the Korean documents stay\n\n"
               "Made by .github/workflows/community-file.yml: dev with the reports main has filed, their index,"
               " README and counts, and nothing else. Every Korean document dev has is as it was.\n")
IDENTITY = {"GIT_AUTHOR_NAME": BOT, "GIT_AUTHOR_EMAIL": "41898282+github-actions[bot]@users.noreply.github.com",
            "GIT_COMMITTER_NAME": BOT, "GIT_COMMITTER_EMAIL": "41898282+github-actions[bot]@users.noreply.github.com"}

FILED, QUEUED, REFUSED, NEEDS_OWNER, CLOSED = "filed", "queued", "refused", "needs-owner", "closed"
STATES = (FILED, QUEUED, REFUSED, NEEDS_OWNER, CLOSED)
MARKER = re.compile(r"<!-- community-file state=(filed|queued|refused|needs-owner|closed) head=([0-9a-f]{40}) "
                    r"at=(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ) until=(-|\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ) "
                    r"why=(-|[a-z][a-z-]{0,23}) -->")
SHA = re.compile(r"[0-9a-f]{40}")
TIME = re.compile(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ")
# What no text a sender is shown may hold: a mention, markup, a link, or what JSON or a shell would
# have to escape.
FORBIDDEN = re.compile(r"[@<>\"\\\r\t\x00-\x08\x0b-\x1f\x7f]|\]\(|://")

# ---------------------------------------------------------------------------------------- texts
# Why the filing gates stand (the maintainer, 2026-11-10), said wherever one of them stops a report. No period: each text ends
# the sentence its own way.
WHY_GATED = "This limit keeps one account or one script from outweighing everyone else's reports"
# Why a report waits, and when it is looked at again.
WAITING = {
    "paused": "filing is paused for now",
    "red": "the project's own tests on main are not passing, and nothing is filed onto that",
    "reporter": "this account has had %d reports filed in the last %d days. %s" % (PER_REPORTER, WINDOW_DAYS, WHY_GATED),
    "version": "this Antigravity Desktop version has had %d reports filed in the last %d days. %s"
               % (PER_VERSION, WINDOW_DAYS, WHY_GATED),
    "unlisted": "this Antigravity Desktop version is older than the ones the project's own data names, so the "
                "maintainer files it",
    "unlisted-many": "%d Antigravity Desktop versions the project's own data does not name already have reports"
                     % MAX_UNLISTED,
    "full": "the counts file a release carries has no room for another version until the maintainer makes some",
}
# What a sender can do about each refusal, by its code (community_check.CODES, and the filer's own).
# A report is a file a person puts together from the product's own report and sends as a pull request
# (docs/CONTRIBUTING.md, "Sending a compatibility report"), one open at a time from one account, this one
# included, so every step that sends again starts by closing this one.
AGAIN = ("close this pull request, then send the report again from a new compat-report/ branch made from main "
         "that adds only the file")
REGENERATE = ("close this pull request, take the report again from the Dashboard of Antigravity Auto Resume, change "
              "nothing it measured, and send it as docs/CONTRIBUTING.md says")
ISSUE = "open an issue"
ACTIONS = {
    check.PATHS: AGAIN, check.CHANGED: AGAIN, check.MODE: AGAIN, "commits": AGAIN,
    check.FOLDER: "close this pull request, then send the report from the account its folder and its github_login name",
    check.RESERVED_NAME: ISSUE, check.CASE: ISSUE,
    check.FILED: "nothing to do; close this pull request to report a newer Antigravity Desktop version",
    check.SIZE: REGENERATE, check.READER: REGENERATE, check.NAME: REGENERATE,
    check.COPY: "close this pull request, then send this machine's own records, or " + ISSUE,
    check.NOT_A_REPORT: "close this pull request; a report adds one file under docs/evidence/community/, as "
                        "docs/CONTRIBUTING.md says",
    check.BRANCH: "close this pull request, and send the report from a branch whose name starts with compat-report/",
    "cannot": "it could not be read; " + AGAIN,
    "blocked": "not accepted from this account; " + ISSUE,
    "withdrawn": "close this pull request; a report for another Antigravity Desktop version is welcome, and about this one, "
                 + ISSUE,
}
TEXTS = {
    FILED: ("Filed as `%s` in %s, thank you. The kept file was written by this project's own code from what "
            "your report measured: every conclusion recomputed from its records, every sentence replaced by "
            "ours."),
    "counted": ("It counts under Reported from the next release, beside the tier and never as one "
                "(docs/evidence/community/README.md). Closed, not merged, because the kept file is the "
                "regenerated one."),
    QUEUED: "Waiting, nothing for you to do: %s. Looked at again automatically %s.",
    NEEDS_OWNER: ("A check on our side failed; the maintainer has been told. Nothing is known to be wrong "
                  "with your file."),
    "contradicts": ("Held for the maintainer: this report says a recovery failed on an Antigravity Desktop "
                    "version this project's own evidence verifies, and a person looks at that first. Nothing is known to be "
                    "wrong with your file."),
    REFUSED: "Not filed.",
    "again": ("A new commit here is judged again; unchanged, this closes in %d days. One report pull request "
              "per account is open at a time, so another can be sent once this one is closed." % STALE_DAYS),
    "young": ("Closed, and nothing is wrong with your file: reports are filed from accounts at least %d days "
              "old, and this one is on %%s. Send it again then; nothing was filed. %s."
              % (MIN_AGE_DAYS, WHY_GATED)),
    "one": ("Closed, and nothing is wrong with your file: one report at a time from one account, and #%s is "
            "still open. Send this one again once that one is closed; nothing was filed. "
            + WHY_GATED + "."),
    "stale": ("Closed: refused %d days ago and unchanged since. Nothing was filed; send a new report any time."
              % STALE_DAYS),
}
# What the job says to the maintainer: a code and a pull request number, nothing from it.
RED = {"tests": "a filing failed the tests that read the files it writes",
       "contradicts": "a report says a version this project verifies failed"}


def iso(seconds) -> str:
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(seconds))


def day(seconds) -> str:
    return time.strftime("%Y-%m-%d", time.gmtime(seconds))


def moment(text):
    return reader.moment(text) if isinstance(text, str) and TIME.fullmatch(text) else None


def writable(path) -> bool:
    """Whether the write job would put this path on main: REPORT_ADD, REGENERATED or CREDITED, as it reads them."""
    if not isinstance(path, str):
        return False
    if re.fullmatch(REGENERATED, path) or re.fullmatch(CREDITED, path):
        return True
    if not re.fullmatch(REPORT_ADD, path):
        return False
    login = path[len(reader.COMMUNITY) + 1:].split("/", 1)[0]
    return len(login) <= MAX_LOGIN and not re.fullmatch(RESERVED_LOGIN, login.lower())


def commit_message(login, version, reporter_id, number) -> str:
    return "%s\n\n%s\n\nCommunity-report: %s %s\nCommunity-reporter-id: %d\nPull-request: #%d\n" % (
        COMMIT_SUBJECT % (version, login), COMMIT_BODY, login, version, reporter_id, number)


def marker(state, head, at, until=None, why=None) -> str:
    return "<!-- community-file state=%s head=%s at=%s until=%s why=%s -->" % (
        state, head, iso(at), iso(until) if until is not None else "-", why or "-")


def parse_marker(text):
    """{state, head, at, until, why} from a sticky comment's first line, or None."""
    found = MARKER.fullmatch(text.strip()) if isinstance(text, str) else None
    if not found:
        return None
    state, head, at, until, why = found.groups()
    return {"state": state, "head": head, "at": moment(at), "until": None if until == "-" else moment(until),
            "why": None if why == "-" else why}


def clean(text) -> str:
    """A sender's text, refused rather than posted if anything in it could be more than text."""
    if not text.isascii() or FORBIDDEN.search(text) or len(text) > MAX_TEXT - 200:
        raise ValueError("a text would carry something it may not")
    return text


# ---------------------------------------------------------------------------------------- git
class Repo(check.Git):
    """git on the job's checkout: plumbing, a fetch of a pull request's head as data, commits built
    from blobs this file wrote, and worktrees to test them in. No hook, no filter, no lazy fetch."""

    ENV = dict(check.GIT_ENV, GIT_NO_LAZY_FETCH="1", GIT_CONFIG_GLOBAL=os.devnull)

    def run(self, *arguments, data=None, env=None, timeout=FETCH_TIMEOUT):
        clean_env = {key: value for key, value in os.environ.items() if "TOKEN" not in key.upper()}
        done = subprocess.run(["git", "-C", self.root, "-c", "core.hooksPath=" + os.devnull, "--no-pager",
                               *arguments], input=data if data is not None else b"",
                              stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, shell=False, timeout=timeout,
                              env=dict(clean_env, **self.ENV, **(env or {})), check=False,
                              creationflags=NO_WINDOW)
        return done.returncode, done.stdout

    def must(self, *arguments, data=None, env=None, timeout=FETCH_TIMEOUT) -> str:
        code, out = self.run(*arguments, data=data, env=env, timeout=timeout)
        if code:
            raise check.CheckError("git %s could not answer" % arguments[0])
        return out.decode("utf-8", errors="strict").strip()

    def sha(self, ref):
        code, out = self.run("rev-parse", "--verify", "--quiet", ref + "^{commit}")
        return out.decode("ascii").strip() if code == 0 else None

    def show(self, ref, path):
        code, out = self.run("cat-file", "blob", "%s:%s" % (ref, path))
        return out if code == 0 else None

    def fetch_head(self, number) -> bool:
        """The pull request's commits, as data: no tags, no submodules, no blob over 1 MB, bounded."""
        try:
            code, _out = self.run("fetch", "--quiet", "--no-tags", "--no-recurse-submodules",
                                  "--filter=blob:limit=1m", "origin",
                                  "+refs/pull/%d/head:refs/community/pr/%d" % (number, number))
        except subprocess.TimeoutExpired:
            return False
        return code == 0

    def commit(self, parent, files, message, when) -> str:
        """A commit on `parent` whose tree is the parent's with `files` ({path: bytes}) set."""
        with tempfile.TemporaryDirectory() as folder:
            index = {"GIT_INDEX_FILE": str(Path(folder) / "index")}
            self.must("read-tree", parent, env=index)
            for path, data in sorted(files.items()):
                blob = self.must("hash-object", "-w", "--no-filters", "--stdin", data=data)
                self.must("update-index", "--add", "--cacheinfo", "100644,%s,%s" % (blob, path), env=index)
            tree = self.must("write-tree", env=index)
        stamp = {"GIT_AUTHOR_DATE": "%d +0000" % when, "GIT_COMMITTER_DATE": "%d +0000" % when}
        return self.must("commit-tree", tree, "-p", parent, "-F", "-", data=message.encode("utf-8"),
                         env=dict(IDENTITY, **stamp))

    def merge_commit(self, tree, parents, message, when) -> str:
        stamp = {"GIT_AUTHOR_DATE": "%d +0000" % when, "GIT_COMMITTER_DATE": "%d +0000" % when}
        arguments = ["commit-tree", tree]
        for parent in parents:
            arguments += ["-p", parent]
        return self.must(*arguments, "-F", "-", data=message.encode("utf-8"), env=dict(IDENTITY, **stamp))

    def tree_with(self, base, blobs) -> str:
        """`base`'s tree with each path in `blobs` ({path: blob sha}) set."""
        with tempfile.TemporaryDirectory() as folder:
            index = {"GIT_INDEX_FILE": str(Path(folder) / "index")}
            self.must("read-tree", base, env=index)
            for path, blob in sorted(blobs.items()):
                self.must("update-index", "--add", "--cacheinfo", "100644,%s,%s" % (blob, path), env=index)
            return self.must("write-tree", env=index)

    def blob_of(self, ref, path):
        code, out = self.run("rev-parse", "--verify", "--quiet", "%s:%s" % (ref, path))
        return out.decode("ascii").strip() if code == 0 else None

    def reports_on(self, ref) -> dict:
        """{path: report} for every report filed on `ref`, read by the one reader."""
        kept = {}
        for path, raw in self.filed(ref).items():
            report = _decoded(raw)
            if report is not None and check.REPORT_PATH.fullmatch(path):
                kept[path] = report
        return kept

    def filed_numbers(self, ref) -> dict:
        """{pull request number: when it was last filed} for every one main's history says was filed,
        from the `Pull-request: #N` trailer the filer and the maintainer's tool both write."""
        code, out = self.run("log", "--first-parent", "--format=%x01%ct%x02%B", ref, timeout=600)
        if code:
            return {}
        found = {}
        for entry in out.decode("utf-8", errors="replace").split("\x01"):
            stamp, _sep, body = entry.partition("\x02")
            if not stamp.strip().isdigit():
                continue
            for number in re.findall(r"(?m)^Pull-request: #(\d{1,7})$", body):
                found[int(number)] = max(found.get(int(number), 0), int(stamp.strip()))
        return found

    def filings_since(self, ref, since):
        """[(when, reporter id, version)] for every filing on `ref`'s first-parent history since then,
        from the trailers the filer and the maintainer's tool write - never from a pull request."""
        out = self.must("log", "--first-parent", "--since=%d" % since, "--format=%x01%ct%x02%B", ref)
        found = []
        for entry in out.split("\x01"):
            stamp, _sep, body = entry.partition("\x02")
            ids = re.findall(r"(?m)^Community-reporter-id: (\d{1,12})$", body)
            reports = re.findall(r"(?m)^Community-report: (\S{1,39}) (\S{1,40})$", body)
            if ids and reports and stamp.strip().isdigit():
                found.append((int(stamp.strip()), int(ids[-1]), reports[-1][1]))
        return found

    def worktree(self, work, name, commit) -> Path:
        place = Path(work) / name
        if place.exists():
            self.run("worktree", "remove", "--force", str(place))
            shutil.rmtree(place, ignore_errors=True)
        self.must("worktree", "add", "--quiet", "--detach", str(place), commit, timeout=600)
        return place

    def drop_worktree(self, place):
        self.run("worktree", "remove", "--force", str(place))
        shutil.rmtree(place, ignore_errors=True)


# ---------------------------------------------------------------------------------------- what is written
# One implementation of every file a filing or a withdrawal writes, for the filer and for the
# maintainer's tool, which imports this file from main rather than keeping a copy of its own.
def regenerated(filed, now) -> dict:
    """{path: bytes}: the index, README and counts for the reports filed ({path: report})."""
    index = reader.build_index(filed, generated_at=now)
    return {INDEX: reader.encode(index), README: reader.build_readme(index).encode("ascii"),
            COUNTS: reader.encode(reader.project(index))}


def filing(filed, path, report, now) -> dict:
    """{path: bytes}: a report as it is kept - recomputed, with our sentences - and the index, README
    and counts written again with it."""
    kept = reader.filed_copy(report)
    return dict(regenerated(dict(filed, **{path: kept}), now), **{path: reader.encode(kept)})


def withdrawal(filed, path, reporter_id, withdrawn_raw, now) -> dict:
    """{path: bytes, or None to remove}: a filed report taken out, the index, README and counts
    without it, and its account added to withdrawn.json, so the filer does not file it again."""
    report = filed[path]
    document = _decoded(withdrawn_raw) if withdrawn_raw else None
    if not (isinstance(document, dict) and document.get("format") == WITHDRAWN_FORMAT
            and isinstance(document.get("withdrawn"), list)):
        document = {"format": WITHDRAWN_FORMAT, "withdrawn": []}
    entry = {"reporter_id": int(reporter_id), "login": report["reporter"]["github_login"],
             "version": report["antigravity_version"], "at": iso(now)}
    document["withdrawn"] = [kept for kept in document["withdrawn"]
                             if not (isinstance(kept, dict) and kept.get("reporter_id") == entry["reporter_id"]
                                     and kept.get("version") == entry["version"])] + [entry]
    files = regenerated({name: kept for name, kept in filed.items() if name != path}, now)
    files[path] = None
    files[WITHDRAWN] = reader.encode(document)
    return files


def credit_login(login) -> bool:
    """Whether a login may be credited: GitHub's spelling of a person's login, never a bot's ([bot] cannot match)
    and never the maintainer's."""
    return (isinstance(login, str) and bool(CREDIT_LOGIN.fullmatch(login)) and bool(reader.LOGIN.fullmatch(login))
            and login.lower() not in NEVER_CREDITED)


def _people(lines) -> tuple[int, int] | None:
    """The first line of the contributors list's section of people who helped, and the line after its last; None in any
    other document."""
    start = next((number for number, line in enumerate(lines) if line in CREDIT_SECTION.values()), None)
    if start is None:
        return None
    return start, next((number for number in range(start + 1, len(lines)) if lines[number].startswith("## ")), len(lines))


def _listed(text, login) -> bool:
    """Whether the document already links that person, in any letter case: a person is credited once. In the contributors
    list its section of people who helped alone counts: those who helped Codex Auto Resume have a section of their own."""
    lines = text.split("\n")
    people = _people(lines)
    if people is not None:
        text = "\n".join(lines[slice(*people)])
    return re.search(r"\]\(https://github\.com/%s/?\)" % re.escape(login), text, re.IGNORECASE) is not None


def credit_contributors(text, login, version, *, korean=False):
    """The contributors list with one line for `login` at the end of its list of people who helped, or `text` itself
    where the person is listed already, or None where the list is not there to add to."""
    if _listed(text, login):
        return text
    lines = text.split("\n")
    people = _people(lines)
    if people is None or lines[people[0]] != CREDIT_SECTION[korean]:
        return None
    start, end = people
    last = next((number for number in range(end - 1, start, -1) if lines[number].strip()), None)
    if last is None or not any(lines[number].startswith("- ") for number in range(start + 1, last + 1)):
        return None
    lines.insert(last + 1, CREDIT_LINE[korean].format(login=login, version=version))
    return "\n".join(lines)


def credit_thanks(text, login, *, korean=False):
    """The README's thanks line with `login` added last - after "and" where it names one person so far - or `text`
    itself where the person is linked already or the README names nobody, or None where it is not one line."""
    if _listed(text, login):
        return text
    link = "[@%s](https://github.com/%s)" % (login, login)
    if korean:
        many = text.count(THANKS_KO_END)
        return text.replace(THANKS_KO_END, ", %s%s" % (link, THANKS_KO_END), 1) if many == 1 else None if many else text
    found, alone = THANKS_LAST.findall(text), THANKS_ONE.findall(text)
    if not found and " among them;" not in text:
        return text
    if len(found) + len(alone) != 1:
        return None
    if alone:
        return THANKS_ONE.sub(lambda match: " - %s and %s among them;" % (match.group(1), link), text, count=1)
    return THANKS_LAST.sub(lambda match: ", %s and %s among them;" % (match.group(1), link), text, count=1)


def _digest(text) -> str:
    import hashlib
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def credit_files(show, login, version, *, korean=False) -> dict:
    """{path: bytes}: what crediting `login` for a report on `version` sets, read from a tree through `show(path)`
    (bytes, or None). Main's English documents, and scripts/ko_branch.json's reviewed digest of each one that was fresh
    before (so dev's Korean twins, credited by heal_dev in the same move, stay reviewed); with `korean`, dev's Korean
    twins instead. Empty where the login may not be credited, the person is listed already, or a document has no place
    for the line - never a part of a credit."""
    if not credit_login(login) or not reader.desktop_version(version):
        return {}
    names = (CONTRIBUTORS_KO, THANKS_KO) if korean else (CONTRIBUTORS, THANKS)
    before, after = {}, {}
    for name, change in zip(names, (lambda text: credit_contributors(text, login, version, korean=korean),
                                    lambda text: credit_thanks(text, login, korean=korean))):
        raw = show(name)
        if raw is None:
            return {}
        text = raw.decode("utf-8").replace("\r\n", "\n")
        changed = change(text)
        if changed is None:
            return {}
        before[name], after[name] = text, changed
    files = {name: after[name].encode("utf-8") for name in names if after[name] != before[name]}
    if korean or not files:
        return files
    mapping = show(KO_BRANCH)
    if mapping is not None:
        moved = mapping.decode("utf-8")
        for name in files:
            old, new = _digest(before[name]), _digest(after[name])
            pair = '"%s": "%s"' % (name, old)
            if moved.count(pair) == 1:
                moved = moved.replace(pair, '"%s": "%s"' % (name, new))
        if moved.encode("utf-8") != mapping:
            files[KO_BRANCH] = moved.encode("utf-8")
    return files


def _decoded(raw):
    try:
        found = reader.decode(raw)
    except reader.desktopdata.DataRefused:
        return None
    return found if isinstance(found, dict) else None


def run_fixed_tests(tree: Path) -> bool:
    """The tests that read the files a filing writes, on the tree that would become the branch."""
    environment = {key: value for key, value in os.environ.items() if "TOKEN" not in key.upper()}
    environment.update(PYTHONPATH="src", PYTHONDONTWRITEBYTECODE="1", GIT_NO_LAZY_FETCH="1")
    try:
        done = subprocess.run([sys.executable, "-m", "unittest", *FIXED_MODULES], cwd=str(tree), env=environment,
                              stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                              shell=False, timeout=TEST_TIMEOUT, check=False, creationflags=NO_WINDOW)
    except subprocess.TimeoutExpired:
        return False
    return done.returncode == 0


# ---------------------------------------------------------------------------------------- the queue
def _json_lines(path: Path):
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        return []
    found = []
    for line in text.splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            found.append(json.loads(line))
        except ValueError:
            continue
    return found


def _json_file(path: Path):
    items = _json_lines(path)
    return items[0] if len(items) == 1 else None


def _int(value, low=1, high=10 ** 12):
    return value if isinstance(value, int) and not isinstance(value, bool) and low <= value <= high else None


def _pull(entry):
    """One open pull request as the survey saved it, or None when anything in it is not what it must be."""
    if not isinstance(entry, dict):
        return None
    number, user = _int(entry.get("number"), high=10 ** 7), _int(entry.get("user_id"))
    head, login = entry.get("head_sha"), entry.get("login")
    if (number is None or user is None or not isinstance(head, str) or not SHA.fullmatch(head)
            or not isinstance(login, str) or not reader.LOGIN.fullmatch(login)
            or entry.get("association") not in check.ASSOCIATIONS or moment(entry.get("created_at")) is None):
        return None
    return {"number": number, "user_id": user, "head": head, "login": login, "type": entry.get("type"),
            "association": entry["association"], "created": moment(entry["created_at"]),
            "draft": entry.get("draft") is not False,
            "branch": entry.get("head_ref") if isinstance(entry.get("head_ref"), str) else ""}


class Survey:
    """What the job's first read-only step saved: the open pull requests on main, the sticky comments
    it could see, main's recent test runs and the hour's request budget."""

    def __init__(self, queue: Path):
        self.queue = Path(queue)
        pulls = {}
        for page in sorted(self.queue.glob("pulls-*.jsonl")):
            for entry in _json_lines(page):
                pull = _pull(entry)
                if pull is not None:
                    pulls[pull["number"]] = pull
        self.pulls = [pulls[number] for number in sorted(pulls)]
        self.stickies, self.read = {}, set()
        for page in sorted(self.queue.glob("comments-*.jsonl")):
            for entry in _json_lines(page):
                self._sticky(entry, entry.get("issue") if isinstance(entry, dict) else None)
        for saved in sorted(self.queue.glob("sticky-*.json")):
            number = saved.stem[len("sticky-"):]
            comments = _json_file(saved)
            if number.isdigit() and isinstance(comments, list):
                self.read.add(int(number))
                for entry in comments:
                    self._sticky(entry, int(number))
        self.runs = [run for run in _json_lines(self.queue / "runs.jsonl") if isinstance(run, dict)]
        try:
            rate = (self.queue / "rate").read_text(encoding="ascii").strip()
        except (OSError, UnicodeDecodeError):
            rate = ""
        self.rate = int(rate) if rate.isdigit() else 0

    def _sticky(self, entry, issue):
        if not isinstance(entry, dict):
            return
        number = _int(int(issue) if isinstance(issue, str) and issue.isdigit() else issue, high=10 ** 7)
        comment = _int(entry.get("id"))
        found = parse_marker(entry.get("marker"))
        if number is None or comment is None or found is None:
            return
        held = self.stickies.get(number)
        if held is None or comment < held["id"]:          # the first one is the sticky one
            self.stickies[number] = dict(found, id=comment)

    def known(self, number) -> bool:
        """Whether what the filer last told this pull request is known: its comment is on the page of
        recent comments, or its comments were read one by one (`unseen`) and hold one or none."""
        return number in self.stickies or number in self.read

    def look(self, number):
        """What the second read-only step saved about one pull request, or None."""
        pull = _json_file(self.queue / ("pull-%d.json" % number))
        files = _json_file(self.queue / ("files-%d.json" % number))
        if not isinstance(pull, dict) or not isinstance(files, list):
            return None
        user_id = _int(pull.get("user_id"))
        user = _json_file(self.queue / ("user-%d.json" % user_id)) if user_id else None
        if not isinstance(user, dict):
            return None
        return {"pull": pull, "files": files, "user": user}

    def main_is_red(self, repository) -> bool:
        """Whether main's latest finished test run, a push or a dispatch in this repository, failed."""
        for run in self.runs:
            if (run.get("status") == "completed" and run.get("branch") == "main" and run.get("repo") == repository
                    and run.get("event") in ("push", "workflow_dispatch")
                    and run.get("conclusion") in ("success", "failure", "timed_out", "startup_failure")):
                return run["conclusion"] != "success"
        return False


# ---------------------------------------------------------------------------------------- deciding
class Settings:
    def __init__(self, environ):
        switch = (environ.get("AUTOFILE") or "").strip().casefold()
        # Anything but unset or `on` pauses: a switch that fails open is not a switch.
        self.paused = switch not in ("", "on")
        self.blocked = {int(part) for part in re.split(r"[\s,]+", environ.get("BLOCKED") or "")
                        if part.isdigit() and len(part) <= 12}
        self.repository = environ.get("GITHUB_REPOSITORY") or ""


def _reports(survey):
    """(ours, first): the open pull requests the filer answers for, and each account's oldest of them."""
    ours = [pull for pull in survey.pulls
            if not pull["draft"] and pull["association"] not in MEMBERS and pull["type"] == "User"
            and pull["user_id"] != GHOST and pull["branch"].startswith(BRANCH_PREFIX)]
    first = {}
    for pull in sorted(ours, key=_opened):
        first.setdefault(pull["user_id"], pull)
    return ours, first


def _opened(pull):
    return pull["created"], pull["number"]


def unseen(survey):
    """The pull requests whose comments are read one by one before anything is decided about them.

    The survey's page of comments holds only the repository's most recently changed ones, so a
    filer comment of some days ago can be missing from it. Decided without it, that pull request
    would be read closer ahead of every other, only to be skipped, and told again what it was
    already told. So each one the page misses is read on its own: every account's oldest, newest
    first (a new report is never behind old refusals), at most MAX_UNSEEN; then the others, which
    are closed, at most MAX_CLOSED. The rest wait for a later run."""
    if survey.rate < MIN_RATE:
        return []
    ours, first = _reports(survey)
    missing = [pull for pull in ours if not survey.known(pull["number"])]
    leads = sorted((pull for pull in missing if first[pull["user_id"]] is pull), key=_opened, reverse=True)
    others = sorted((pull for pull in missing if first[pull["user_id"]] is not pull), key=_opened)
    return leads[:MAX_UNSEEN] + others[:MAX_CLOSED]


def filed_since(filed, pull, sticky) -> bool:
    """Whether main's history says this pull request was filed after its comment last spoke: by the
    maintainer's tool, most often, which files what the filer holds back - even a blocked account's.
    Such a pull request is looked at again, found filed, and closed as filed. A run reads main when
    it starts and speaks when it plans, so a comment up to SEEN_MARGIN after the filing may not have
    seen it; one that is looked at again and not closed is told again, with the time it was
    (Action.again), so it wakes once, not on every run."""
    when = filed.get(pull["number"])
    return when is not None and (sticky is None or when + SEEN_MARGIN >= sticky["at"])


def triage(survey, settings, now, filed=None):
    """(to_look, actions): which open pull requests to read closer, and what to do about the rest now.

    Cheap: nothing here asks GitHub or fetches anything. `actions` are closes and waits decided from
    the survey alone; the rest are left as they are. Nothing is decided about a pull request whose
    comments are not known (`unseen`). `filed` is {number: when} for the pull requests main's
    history says were filed (`Pull-request: #N`); see filed_since()."""
    filed = filed or {}
    if survey.rate < MIN_RATE:
        return [], []
    red = survey.main_is_red(settings.repository)
    ours, first = _reports(survey)
    actions, candidates, closed = [], [], 0
    for pull in ours:
        if not survey.known(pull["number"]):
            continue                          # its comments are read first, on a later run
        sticky = survey.stickies.get(pull["number"])
        same = sticky is not None and sticky["head"] == pull["head"]
        oldest = first[pull["user_id"]]
        since = filed_since(filed, pull, sticky)
        if oldest is not pull and not since:
            if closed < MAX_CLOSED:
                closed += 1
                actions.append(Action(pull, CLOSED, "one", now, close=True,
                                      text=TEXTS["one"] % oldest["number"], sticky=sticky))
            continue
        if same and sticky["state"] == REFUSED and sticky["at"] + STALE_DAYS * DAY <= now and not since:
            if closed < MAX_CLOSED:
                closed += 1
                actions.append(Action(pull, CLOSED, "stale", now, close=True, text=TEXTS["stale"], sticky=sticky))
            continue
        if same and sticky["state"] in (FILED, CLOSED):
            # Filed or closed before, and still open: the close did not happen. Close it again.
            actions.append(Action(pull, sticky["state"], sticky["why"], now, close=True, text=None, sticky=sticky))
            continue
        if same and sticky["state"] in (REFUSED, NEEDS_OWNER) and not since:
            continue
        if same and sticky["state"] == QUEUED and sticky["why"] not in ("paused", "red") \
                and sticky["until"] is not None and sticky["until"] > now and not since:
            continue
        if settings.paused or red:
            why = "paused" if settings.paused else "red"
            if not (same and sticky["state"] == QUEUED and sticky["why"] == why):
                actions.append(Action(pull, QUEUED, why, now, text=_waiting(why, None), sticky=sticky))
            continue
        candidates.append((sticky["at"] if sticky else 0, pull["created"], pull["number"], pull))
    looked = [entry[-1] for entry in sorted(candidates, key=lambda entry: entry[:3])]
    return looked[:MAX_LOOKED], actions


def _waiting(why, until):
    when = ("on %s" % day(until)) if until is not None else {
        "paused": "once filing is resumed", "red": "once they pass again"}.get(why, "on the next run")
    return TEXTS[QUEUED] % (WAITING[why], when)


class Action:
    """What one pull request is told, and whether it is closed."""

    def __init__(self, pull, state, why, now, *, close=False, text=None, until=None, sticky=None):
        self.pull, self.state, self.why, self.close = pull, state, why, close
        self.until, self.now, self.sticky, self.text = until, now, sticky, text
        self.red = None
        self.after = 0                        # filings made in this run before it was decided
        self.again = False                    # said again even when unchanged, to move its time

    def comment(self):
        """(comment id or 0, body) to post, or None when the sticky comment already says this."""
        if self.text is None:
            return None
        sticky = self.sticky
        if (sticky is not None and sticky["state"] == self.state and sticky["head"] == self.pull["head"]
                and sticky["why"] == self.why and sticky["until"] == self.until and not self.again):
            return None
        body = marker(self.state, self.pull["head"], self.now, self.until, self.why) + "\n" + clean(self.text) + "\n"
        return (sticky["id"] if sticky else 0), body


def refusal(lines) -> str:
    """Not filed: each of the check's lines with what to do about it, the first MAX_LINES of them - a
    report can have a reason per record, and a comment too long to post would stop the whole run.
    The check writes a placeholder as <version>; here it is (version), since no text a sender is
    shown holds an angle bracket."""
    said = [TEXTS[REFUSED], ""]
    for code, text in lines[:MAX_LINES]:
        text = text.replace("<", "(").replace(">", ")")
        said.append("- %s: %s" % (text, ACTIONS.get(code, ACTIONS[check.READER])))
    if len(lines) > MAX_LINES:
        said.append("- and %d more reasons like these" % (len(lines) - MAX_LINES))
    said += ["", TEXTS["again"]]
    return "\n".join(said)


class Planner:
    def __init__(self, repo: Repo, survey: Survey, settings: Settings, now, *, run_tests=run_fixed_tests,
                 work=None):
        self.git, self.survey, self.settings, self.now = repo, survey, settings, int(now)
        self.run_tests, self.work = run_tests, Path(work or tempfile.mkdtemp(prefix="community-file-"))
        self.main = repo.sha(MAIN)
        self.dev = repo.sha(DEV)
        self.tip = self.main
        self.actions, self.filings, self.summary = [], [], []
        self.releases = repo.releases() if self.main else {}
        self.filed_at = repo.filed_numbers(self.main) if self.main else {}
        self._reports = (None, {})
        self.listed, self.verified = self._compat_data()
        self.withdrawn = self._withdrawn()

    # -------------------------------------------------------------- what main says
    def _compat_data(self):
        """(named, verified): the Desktop versions main's data names, and those it calls VERIFIED, read by the
        product's own validator. Data it refuses names nothing."""
        raw = self.git.show(MAIN, COMPAT_DATA) if self.main else None
        try:
            named = reader.desktopdata.parse_desktop_data(raw)["versions"]
        except reader.desktopdata.DataRefused:
            named = {}
        return set(named), {version for version, word in named.items() if word == reader.VERIFIED}

    def _withdrawn(self):
        """{(account id, version)} for the reports the maintainer withdrew (docs/evidence/community/
        withdrawn.json): a withdrawal sticks, so that report sent again from that account is not filed
        again. The account's reports for other Desktop versions are judged as anyone's; an account is
        refused as a whole by COMMUNITY_BLOCKED."""
        raw = self.git.show(MAIN, WITHDRAWN) if self.main else None
        document = _decoded(raw) if raw else None
        pairs = set()
        if isinstance(document, dict) and document.get("format") == WITHDRAWN_FORMAT:
            for entry in document.get("withdrawn", []) if isinstance(document.get("withdrawn"), list) else []:
                if (isinstance(entry, dict) and _int(entry.get("reporter_id")) and isinstance(entry.get("version"), str)
                        and reader.desktop_version(entry["version"])):
                    pairs.add((entry["reporter_id"], entry["version"]))
        return pairs

    def reports(self) -> dict:
        """{path: report} filed on the tip as it is now, read once per tip."""
        if self._reports[0] != self.tip:
            self._reports = (self.tip, self.git.reports_on(self.tip))
        return dict(self._reports[1])

    # -------------------------------------------------------------- one pull request
    def examine(self, pull):
        """Judge one pull request against the growing tip, and file it there when it passes."""
        looked = self.survey.look(pull["number"])
        sticky = self.survey.stickies.get(pull["number"])
        if looked is None:
            return None                       # nothing saved: looked at again on the next run
        meta, files, user = looked["pull"], looked["files"], looked["user"]
        if (meta.get("state") != "open" or meta.get("head_sha") != pull["head"] or meta.get("base") != "main"
                or meta.get("user_id") != pull["user_id"] or meta.get("draft") is not False):
            return None                       # it moved since the survey; the move wakes another run
        number, login = pull["number"], pull["login"]

        if user.get("id") != pull["user_id"] or user.get("type") != "User":
            return None
        # What is about the account, or about a withdrawn report, is said without fetching anything -
        # unless main says this pull request was filed since it was last told (the maintainer's tool
        # files what the filer holds back, a blocked account's included). Then it is read, closed as
        # filed if main holds what it regenerates to, and told this reason otherwise.
        filed_here = filed_since(self.filed_at, pull, sticky)
        created = moment(user.get("created_at"))
        account = None
        if pull["user_id"] in self.settings.blocked:
            account = Action(pull, REFUSED, "blocked", self.now, sticky=sticky,
                             text=refusal([("blocked", "this account's reports are not filed here")]))
        elif created is None:
            return None
        elif created + MIN_AGE_DAYS * DAY > self.now:
            account = Action(pull, CLOSED, "young", self.now, close=True,
                             text=TEXTS["young"] % day(created + MIN_AGE_DAYS * DAY), sticky=sticky)
        if account is not None and not filed_here:
            return account

        def refused(lines):
            if account is not None:
                return account
            return Action(pull, REFUSED, lines[0][0], self.now, text=refusal(lines), sticky=sticky)

        # The metadata first: a pull request that cannot be a report is refused without fetching it.
        commits, changed = _int(meta.get("commits")), _int(meta.get("changed_files"), low=0)
        if commits is None or commits > MAX_COMMITS:
            return refused([("commits", "a report is one commit; this pull request has more than %d" % MAX_COMMITS)])
        named = [entry for entry in files if isinstance(entry, dict)]
        if changed != 1 or len(named) != 1:
            return refused([(check.PATHS, "a report adds exactly one file, and this pull request changes %s paths"
                                          % (changed if changed is not None else "several"))])
        path, status = named[0].get("filename"), named[0].get("status")
        if not check.touches(path if isinstance(path, str) else None):
            return refused([(check.NOT_A_REPORT, "this pull request changes nothing under %s/" % reader.COMMUNITY)])
        if status != "added":
            return refused([(check.CHANGED, "a report adds a new file; this pull request changes or removes one")])
        shape = check.REPORT_PATH.fullmatch(path)
        if not shape or shape.group(1) != login:
            return refused([(check.FOLDER, "a report is added as %s/%s/antigravity-<version>.json, under the login "
                                           "that opened the pull request"
                             % (reader.COMMUNITY, check.shown(login, reader.LOGIN.pattern)))])
        if not reader.login_name(login):
            return refused([(check.RESERVED_NAME, "a report's folder cannot be a name Windows keeps for a device")])
        if account is None and (pull["user_id"], shape.group(2)) in self.withdrawn:
            account = refused([("withdrawn", "this account's report for this Antigravity Desktop version was "
                                             "withdrawn, and is not filed again")])
            if not filed_here:
                return account

        if not self.git.fetch_head(number):
            return refused([("cannot", "the pull request's commits could not be fetched")])
        head = "refs/community/pr/%d" % number
        if self.git.sha(head) != pull["head"]:
            return None
        blob = self.git.blob_of(head, path)
        if blob is None or self.git.run("cat-file", "-e", blob)[0] != 0:
            return refused([(check.SIZE, "the file is larger than 1 MB")])

        already = self.already_filed(pull, head, path)
        if already is not None:
            return already
        if account is not None:
            return account
        try:
            verdict, lines = check.judge_coded(self.git, base=self.tip, head=head, author=login,
                                               association=pull["association"], now=self.now)
        except (check.CheckError, OSError, ValueError, subprocess.SubprocessError):
            return refused([("cannot", "the pull request could not be read")])
        if verdict != check.ACCEPTED:
            return refused(lines)
        if lines and lines[0][0] == check.NOT_A_REPORT:
            return refused(lines)
        report, problems, _recomputed = reader.inspect(self.git.blob(blob), author=login, now=self.now,
                                                       releases=self.releases)
        if problems:
            return refused([(check.READER, problem) for problem in problems])
        return self.limits(pull, report, sticky) or self.file(pull, report, sticky)

    def already_filed(self, pull, head, path):
        """Filed already with exactly what this pull request regenerates to: say so and close it."""
        kept = self.git.show(self.tip, path)
        if kept is None:
            return None
        report, problems, _ = reader.inspect(self.git.blob(self.git.blob_of(head, path)), author=pull["login"],
                                             now=self.now, releases=self.releases)
        if problems or reader.encode(reader.filed_copy(report)) != kept:
            return None
        commit = self.git.must("log", "--format=%H", "--diff-filter=A", "-1", self.tip, "--", path)
        return self.filed_action(pull, path, commit if SHA.fullmatch(commit) else "main", report,
                                 self.survey.stickies.get(pull["number"]))

    def limits(self, pull, report, sticky):
        """What waits, and until when: a person's limits, counted from main's history."""
        version = report["antigravity_version"]

        def wait(why, until):
            return Action(pull, QUEUED, why, self.now, text=_waiting(why, until), until=until, sticky=sticky)

        recent = self.git.filings_since(self.tip, self.now - WINDOW_DAYS * DAY)
        mine = sorted(when for when, who, _said in recent if who == pull["user_id"])
        if len(mine) >= PER_REPORTER:
            return wait("reporter", mine[len(mine) - PER_REPORTER] + WINDOW_DAYS * DAY)
        same = sorted(when for when, _who, said in recent if said == version)
        if len(same) >= PER_VERSION:
            return wait("version", same[len(same) - PER_VERSION] + WINDOW_DAYS * DAY)
        filed = self.reports()
        on_main = {kept["antigravity_version"] for kept in filed.values()}
        if version not in self.listed:
            newest = max((reader.version_key(v) for v in self.listed), default=None)
            if newest is not None and reader.version_key(version) <= newest:
                return wait("unlisted", self.now + UNLISTED_AGAIN_DAYS * DAY)
            unlisted = {kept for kept in on_main if kept not in self.listed}
            if version not in unlisted and len(unlisted) >= MAX_UNLISTED:
                return wait("unlisted-many", self.now + UNLISTED_AGAIN_DAYS * DAY)
        counts = reader.encode(reader.project(reader.build_index(
            dict(filed, **{reader.canonical_path(pull["login"], version): reader.filed_copy(report)}),
            generated_at=self.now)))
        try:
            table = reader.product_reported.parse(counts)
        except reader.desktopdata.DataRefused:
            table = None
        if (table is None or len(counts) > reader.product_reported.MAX_BYTES // 2
                or len(table) > reader.product_reported.MAX_VERSIONS // 2):
            return wait("full", self.now + UNLISTED_AGAIN_DAYS * DAY)
        if reader.graded(report)["failed"] and version in self.verified:
            action = Action(pull, NEEDS_OWNER, "contradicts", self.now, text=TEXTS["contradicts"], sticky=sticky)
            action.red = "contradicts"
            return action
        return None

    def filing_files(self, filed, path, report, login=None):
        """What one filing writes on the tip: the report and the files regenerated with it, and - where the sender
        chose credit - the credit for `login`, the pull request's author (CREDIT), never a login from the file."""
        files = filing(filed, path, report, self.now)
        if login is not None and reader.credited(report) and path == reader.canonical_path(login, report["antigravity_version"]):
            files.update(credit_files(lambda name: self.git.show(self.tip, name), login, report["antigravity_version"]))
        return files

    def file(self, pull, report, sticky):
        path = reader.canonical_path(pull["login"], report["antigravity_version"])
        files = self.filing_files(self.reports(), path, report, pull["login"])
        if not all(writable(name) for name in files):
            return Action(pull, REFUSED, check.RESERVED_NAME, self.now, sticky=sticky,
                          text=refusal([(check.RESERVED_NAME, "this report's path is not one this project keeps")]))
        message = commit_message(pull["login"], report["antigravity_version"], pull["user_id"], pull["number"])
        commit = self.git.commit(self.tip, files, message, self.now)
        self.tip = commit
        self.filings.append({"pull": pull, "report": report, "path": path, "commit": commit, "message": message})
        return self.filed_action(pull, path, "{commit}", report, sticky)

    def filed_action(self, pull, path, commit, report, sticky):
        text = TEXTS[FILED] % (path, commit)
        recomputed = reader.changes(report)
        if recomputed:
            text += "\n\n" + "\n".join("- recomputed: " + said for said in recomputed)
        text += "\n\n" + TEXTS["counted"]
        return Action(pull, FILED, None, self.now, close=True, text=text, sticky=sticky)

    # -------------------------------------------------------------- the run
    def run(self):
        if self.main is None:
            self.summary.append("main could not be read; nothing was planned")
            return self
        folder_open = self.git.run("cat-file", "-e", "%s:%s" % (self.main, INDEX))[0] == 0
        looked, self.actions = triage(self.survey, self.settings, self.now, self.filed_at)
        if self.survey.rate < MIN_RATE:
            self.summary.append("fewer than %d GitHub requests are left this hour; nothing was looked at" % MIN_RATE)
        if not folder_open:
            self.summary.append("the folder %s/ is not on main; nothing is filed until it is" % reader.COMMUNITY)
            looked = []
        for pull in looked:
            made = len(self.filings)
            action = self.examine(pull)
            if action is not None:
                action.after = made
                action.again = action.state != FILED and filed_since(self.filed_at, pull, action.sticky)
                self.actions.append(action)
        self.test_filings()
        if not (self.settings.paused or self.survey.main_is_red(self.settings.repository)):
            self.heal_dev()
        else:
            self.dev_plan = None
        return self

    def test_filings(self):
        """The tests that read what is written, on the tree that would become main; a filing that fails
        them is dropped, and the maintainer told. A refusal or a wait decided while a dropped filing
        was on the tip may rest on it - a copy of it, a limit it filled - so it is not said: that
        pull request keeps what it was told before, and is judged again on the next run."""
        self.dev_plan = None
        if not self.filings:
            return
        if self._passes(self.tip):
            return
        kept, self.tip, dropped = [], self.main, None
        for index, filing in enumerate(self.filings):
            path, report, pull = filing["path"], filing["report"], filing["pull"]
            files = self.filing_files(self.reports(), path, report, pull["login"])
            commit = self.git.commit(self.tip, files, filing["message"], self.now)
            if self._passes(commit):
                self.tip = commit
                kept.append(dict(filing, commit=commit))
                continue
            dropped = index if dropped is None else dropped
            for action in self.actions:
                if action.pull is pull:
                    action.state, action.why, action.close = NEEDS_OWNER, "tests", False
                    action.text, action.red = TEXTS[NEEDS_OWNER], "tests"
        self.filings = kept
        if dropped is not None:
            again = [action for action in self.actions
                     if action.state in (REFUSED, QUEUED) and action.after > dropped]
            self.actions = [action for action in self.actions if action not in again]
            if again:
                self.summary.append("%d pull request(s) judged beside a filing the tests dropped are judged "
                                    "again on the next run" % len(again))

    def _passes(self, commit) -> bool:
        place = self.git.worktree(self.work, "tree", commit)
        try:
            return bool(self.run_tests(place))
        finally:
            self.git.drop_worktree(place)

    def heal_dev(self):
        """dev takes what main filed, keeping its Korean documents: only when every path main changed
        since the two last met is one the filer writes, dev has not changed any of them itself, and
        dev's own tests pass on the result. Otherwise dev is left for the next run or promote.py."""
        self.dev_plan = None
        if self.dev is None or self.tip is None:
            return
        if self.git.run("merge-base", "--is-ancestor", self.tip, self.dev)[0] == 0:
            return
        base = self.git.must("merge-base", self.dev, self.tip)
        changed = [line for line in self.git.must("diff", "--name-only", "--no-renames", base, self.tip).splitlines()
                   if line]
        if not changed or not all(self._takes(path, base) for path in changed):
            self.summary.append("dev was left as it is: main changed more than the filer writes since dev last "
                                "took it (python scripts/promote.py into-dev, on dev)")
            return
        blobs = {}
        for path in changed:
            new = self.git.blob_of(self.tip, path)
            if new is None or self.git.blob_of(self.dev, path) != self.git.blob_of(base, path):
                self.summary.append("dev was left as it is: dev changed a file the filer writes")
                return
            blobs[path] = new
        # CREDIT: each person main credited since the two last met is credited in dev's Korean twins too.
        if CONTRIBUTORS in changed:
            korean = self._korean_credits(base)
            if korean is None:
                self.summary.append("dev was left as it is: a credit could not be put in its Korean documents "
                                    "(python scripts/promote.py into-dev, on dev)")
                return
            for path, data in korean.items():
                blobs[path] = self.git.must("hash-object", "-w", "--no-filters", "--stdin", data=data)
        tree = self.git.tree_with(self.dev, blobs)
        merge = self.git.merge_commit(tree, [self.dev, self.tip], DEV_MESSAGE, self.now)
        if not self._passes(merge):
            self.summary.append("dev was left as it is: its own tests do not pass with main's filings")
            return
        self.dev_plan = merge

    def _takes(self, path, base) -> bool:
        """Whether dev may take main's copy of `path`: a path the filer writes - and one a credit writes (CREDITED) only
        where every commit that changed it on main since the two last met was a filing, so a change made on main by
        anything else is left for promote.py, as it always was."""
        if not writable(path):
            return False
        if not re.fullmatch(CREDITED, path):
            return True
        subjects = self.git.must("log", "--format=%s", "%s..%s" % (base, self.tip), "--", path).splitlines()
        return all(subject.startswith(COMMIT_SUBJECT.split("%s")[0]) for subject in subjects if subject)

    def _korean_credits(self, base):
        """{path: bytes} for dev's Korean twins with every credit line main's contributors list gained since `base`,
        or None where one could not be put there - or names a login none of this run's filings credited, which the
        write job would refuse: dev is then left for promote.py. Nothing where dev has neither twin."""
        if not any(self.git.blob_of(self.dev, name) for name in (CONTRIBUTORS_KO, THANKS_KO)):
            return {}
        this_run = {filing["pull"]["login"] for filing in self.filings if reader.credited(filing["report"])}
        def lines(ref):
            raw = self.git.show(ref, CONTRIBUTORS)
            return (raw or b"").decode("utf-8").replace("\r\n", "\n").split("\n")
        pattern = re.compile(r"- \[@([A-Za-z0-9-]{1,39})\]\(https://github\.com/\1\) reported compatibility on Antigravity "
                             r"(\S{1,40})\.$")
        added = [pattern.fullmatch(line) for line in lines(self.tip) if line not in set(lines(base))]
        texts = {}
        for found in added:
            if found is None:
                continue
            if found.group(1) not in this_run:
                return None
            def show(name):
                return texts[name] if name in texts else self.git.show(self.dev, name)
            files = credit_files(show, found.group(1), found.group(2), korean=True)
            if not files and not all(_listed((show(name) or b"").decode("utf-8"), found.group(1))
                                     for name in (CONTRIBUTORS_KO, THANKS_KO)):
                return None
            texts.update(files)
        return texts

    # -------------------------------------------------------------- what is handed to the write job
    def write(self, out: Path):
        out = Path(out)
        texts = out / "texts"
        if out.exists():
            shutil.rmtree(out)
        texts.mkdir(parents=True)
        chain = []
        if self.filings:
            chain = self.git.must("rev-list", "--first-parent", "--reverse", "%s..%s" % (self.main, self.tip)).split()
        _write(out, "main", (self.main or "") + "\n")
        _write(out, "chain", "".join(sha + "\n" for sha in chain))
        _write(out, "dev", ("%s %s\n" % (self.dev, self.dev_plan)) if self.dev_plan else "")
        lines, red = [], []
        for action in self.actions:
            said = action.comment()
            if said is None and not action.close:
                continue
            comment_id, body = said if said else (0, None)
            if body is not None:
                _write(texts, "%d.md" % action.pull["number"], body)
            lines.append("%d %s %s %d %s\n" % (action.pull["number"], action.state,
                                               "close" if action.close else "keep", comment_id,
                                               "post" if body is not None else "none"))
            if action.red and said is not None:
                red.append("%s %d\n" % (action.red, action.pull["number"]))
        _write(out, "actions", "".join(lines))
        _write(out, "red", "".join(red))
        if chain or self.dev_plan:
            prerequisites, names = ["^" + self.main], []
            if chain:
                self.git.must("update-ref", "refs/plan/main", self.tip)
                names.append("refs/plan/main")
            if self.dev_plan:
                self.git.must("update-ref", "refs/plan/dev", self.dev_plan)
                names.append("refs/plan/dev")
                prerequisites.append("^" + self.dev)
            self.git.must("bundle", "create", str(out / "plan.bundle"), *names, *prerequisites, timeout=600)
        states = {}
        for action in self.actions:
            states[action.state] = states.get(action.state, 0) + 1
        summary = ["## Community reports", "",
                   "- filed now: %d" % len(chain),
                   "- told: " + (", ".join("%s %d" % item for item in sorted(states.items())) or "nobody"),
                   "- dev: " + ("takes the filings too" if self.dev_plan else "unchanged by this run")]
        summary += ["- " + line for line in self.summary]
        if self.settings.paused:
            summary.append("- paused by COMMUNITY_AUTOFILE")
        _write(out, "summary.md", "\n".join(summary) + "\n")
        return out


def _write(folder: Path, name: str, text):
    """Every file this writes goes through here, and only ever inside the folder it was given."""
    target = (Path(folder) / name).resolve()
    if Path(folder).resolve() not in target.parents:
        raise ValueError("a file outside its folder")
    data = text.encode("utf-8") if isinstance(text, str) else text
    target.write_bytes(data)


# ---------------------------------------------------------------------------------------- commands
def choose_unseen(queue):
    """Whose comments the job reads one by one before choosing (`unseen`): `unseen`, a number a line."""
    pulls = unseen(Survey(Path(queue)))
    _write(Path(queue), "unseen", "".join("%d\n" % pull["number"] for pull in pulls))
    return pulls


def choose(queue, environ=None, now=None, root=None):
    """Which pull requests the job's second read-only step reads closer: `look`, as `NUMBER USER_ID`."""
    survey = Survey(Path(queue))
    repo = Repo(root or os.getcwd())
    main = repo.sha(MAIN)
    looked, _actions = triage(survey, Settings(os.environ if environ is None else environ),
                              int(time.time() if now is None else now),
                              repo.filed_numbers(main) if main else {})
    _write(Path(queue), "look", "".join("%d %d\n" % (pull["number"], pull["user_id"]) for pull in looked))
    return looked


def plan(queue, out, work, *, environ=None, now=None, root=None, run_tests=run_fixed_tests):
    environ = os.environ if environ is None else environ
    planner = Planner(Repo(root or os.getcwd()), Survey(Path(queue)), Settings(environ),
                      int(time.time() if now is None else now), run_tests=run_tests, work=work)
    planner.run()
    planner.write(Path(out))
    return planner


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("command", choices=("unseen", "choose", "plan"))
    parser.add_argument("--queue", required=True)
    parser.add_argument("--out")
    parser.add_argument("--work")
    arguments = parser.parse_args(argv)
    if arguments.command == "unseen":
        missed = choose_unseen(arguments.queue)
        print("community file: %d pull request(s) whose comments are read one by one" % len(missed))
        return 0
    if arguments.command == "choose":
        looked = choose(arguments.queue)
        print("community file: %d pull request(s) to read closer" % len(looked))
        return 0
    if not (arguments.out and arguments.work):
        parser.error("plan needs --out and --work")
    Path(arguments.work).mkdir(parents=True, exist_ok=True)
    planner = plan(arguments.queue, arguments.out, arguments.work)
    print("community file: %d filing(s) planned, %d pull request(s) told" % (
        len(planner.filings), len(planner.actions)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
