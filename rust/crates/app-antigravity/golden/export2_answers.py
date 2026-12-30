"""Golden cases for project keys, task fingerprints, turn progress, queued steps and message claim bindings."""
import hashlib
import json
import os
import shutil
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

from antigravity_auto_resume import guards, projects
from antigravity_auto_resume.antigravity import errors, history, passed, source
from export import field
from export2_listing import NOW, SAMPLES, error_step, iso, listed, plain, read_transcript
from export2_relay import KEY, MARK, OUT, UUID, save

Source = source.AntigravitySource


def project_key_cases():
    cases = []
    project_ids = [None, "", "   ", "proj-1", "  proj-2  ", "bad\x00id", "프로젝트-α"]
    cwds = [
        None,
        "",
        "   ",
        r"C:\Users\Example User\Work",
        r"C:/Users/Example User/Work///",
        r"\\?\D:\Projects\Straße\İSTANBUL\\",
        r"D:\Work\ς_µ_ſ_ﬁ_Ꭰ",
        "bad\npath",
        "bad\rpath",
        "bad\x00path",
        r"\\",
    ]
    for pid in project_ids:
        for cwd in cwds:
            cases.append(dict(
                project_id=pid,
                cwd=cwd,
                normal=projects.normal_folder(cwd) if isinstance(cwd, str) else None,
                key=projects.key_for(project_id=pid, cwd=cwd),
            ))
    uri_rows = [
        dict(project_id=None, workspace_uris='["file:///C:/Example%20User/Repo"]'),
        dict(project_id=" explicit ", workspace_uris='["file:///C:/Example%20User/Repo"]'),
        dict(project_id=None, workspace_uris="file:///d%3A/Work/Sample,file:///d%3A/Other"),
        dict(project_id=None, workspace_uris="[]"),
        dict(project_id=None, workspace_uris=None),
    ]
    row_cases = []
    for extra in uri_rows:
        row = dict(
            conversation_id=UUID,
            parent_conversation_id="",
            nesting_depth=0,
            status="CASCADE_RUN_STATUS_IDLE",
            step_count=2,
            last_user_input_step_index=0,
            not_fully_idle=0,
            killed=0,
            raw_summary=b"",
            raw_summary_type="null",
            **extra,
        )
        entry = listed([row], include_subagents=False)[0]
        fake = SimpleNamespace(_conversation_row=lambda _t, include_subagents=False: entry)
        row_cases.append(dict(
            row=plain(row),
            key=Source.project_key(fake, UUID),
        ))
    return dict(direct=cases, rows=row_cases)


def task_cases():
    local_inputs = [
        "",
        "   ",
        r"C:\Users\Example User\Work",
        r"C:/Users/Example User/Work/",
        r"\\?\C:\Users\Example User\Work",
        r"\\?\UNC\server\share\repo",
        r"\\?\unc\server\share\repo",
        r"\\server\share\repo",
        r"\rooted\no\drive",
        r"C:relative",
        r"C:",
        "relative\\path",
        "C:\\bad\npath",
        "C:\\bad\rpath",
        "C:\\bad\x00path",
    ]
    locals_out = []
    for text in local_inputs:
        got = history._local_workspace_folder(text)
        locals_out.append(dict(input=text, expected=None if got is None else str(got)))

    gitdir_inputs = [
        b"gitdir: ../repo/.git/worktrees/wt\n",
        b"gitdir:   D:/work/main/.git/worktrees/wt  \r\n",
        b"gitdir: /abs/gitdir\n",
        b"gitdir: C:same_drive_rel\n",
        b"gitdir: D:other_drive_rel\n",
        b"gitdir: \\\\server\\share\\git\n",
        b"gitdir: \n",
        b"\ngitdir: ../repo/.git\n",
        b"not a gitdir\n",
        b"\xff\xfe",
        b"gitdir: " + b"a" * 4100,
    ]
    folder = Path(r"C:\Users\Example User\wt")
    gitdirs_out = []
    for raw in gitdir_inputs:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "wt"
            root.mkdir()
            (root / ".git").write_bytes(raw)
            got = history._git_folder(root)
            # Re-run against fixed folder path by patching _small_regular_file + lstat
            with (mock.patch.object(history.os, "lstat", lambda p: SimpleNamespace(
                    st_mode=0o040755 if p == folder else 0o100644, st_size=len(raw))),
                  mock.patch.object(history, "_small_regular_file", lambda _p: raw if len(raw) <= 4096 else None)):
                fixed = history._git_folder(folder)
        gitdirs_out.append(dict(
            folder=str(folder),
            raw_hex=raw.hex(),
            expected=fixed if isinstance(fixed, str) else (None if fixed is None else str(fixed)),
        ))

    fingerprints = []
    heads = [
        history.HEAD_NONE,
        history.HEAD_UNREADABLE,
        hashlib.sha256(b"ref: refs/heads/main\n").hexdigest(),
    ]
    for model in [None, "gemini-4-hydrogen-low", "claude-sample", "bad\x00model"]:
        for head in heads:
            fingerprints.append(dict(
                model=model,
                head=head,
                digest=guards.fingerprint(model, None, head),
            ))

    task_facts_out = []
    for model in [None, "gemini-4-hydrogen-low"]:
        for complete in [True, False]:
            for head in heads:
                lines = [dict(type="USER_INPUT", step_index=0, status="DONE", content="hi",
                              source="USER_EXPLICIT", model=model)]
                if not complete:
                    lines.append(None)
                parsed = read_transcript(lines)
                row = dict(
                    conversation_id=UUID, parent_conversation_id="", nesting_depth=0,
                    status="CASCADE_RUN_STATUS_IDLE", step_count=1, last_user_input_step_index=-1,
                    not_fully_idle=0, killed=0, workspace_uris=r"C:\Users\Example User\Work",
                    raw_summary=b"", raw_summary_type="null",
                )
                entry = listed([row], include_subagents=False)[0]
                fake = SimpleNamespace(
                    read_conversation=lambda _t: parsed,
                    _conversation_row=lambda _t, include_subagents=False: entry,
                )
                with mock.patch.object(history, "workspace_head_digest", lambda _ws: head):
                    got = Source.task_facts(fake, UUID, fingerprint=True)
                task_facts_out.append(dict(
                    lines=lines,
                    head=head,
                    expected=got["print"],
                ))

    return dict(
        local_folders=locals_out,
        gitdirs=gitdirs_out,
        fingerprints=fingerprints,
        task_facts=task_facts_out,
    )


def turn_progress_cases():
    cases = []
    scenarios = [
        # No planner between user 2 and error 3 -> False
        ([dict(type="USER_INPUT", step_index=0, status="DONE", content="a", source="USER_EXPLICIT"),
          dict(type="PLANNER_RESPONSE", step_index=1, status="DONE"),
          dict(type="USER_INPUT", step_index=2, status="DONE", content="b", source="USER_EXPLICIT")],
         3, 2),
        # Planner step 3 between user 2 and error 4 -> True
        ([dict(type="USER_INPUT", step_index=2, status="DONE", content="b", source="USER_EXPLICIT"),
          dict(type="PLANNER_RESPONSE", step_index=3, status="RUNNING")],
         4, 2),
        # Planner step 5 AFTER error 4 -> False
        ([dict(type="USER_INPUT", step_index=2, status="DONE", content="b", source="USER_EXPLICIT"),
          dict(type="PLANNER_RESPONSE", step_index=5, status="DONE")],
         4, 2),
        # Incomplete transcript -> None
        ([dict(type="USER_INPUT", step_index=2, status="DONE", content="b", source="USER_EXPLICIT"),
          dict(type="PLANNER_RESPONSE", step_index=3, status="DONE"),
          None],
         4, 2),
        # Mismatched user_index -> None
        ([dict(type="USER_INPUT", step_index=0, status="DONE", content="a", source="USER_EXPLICIT"),
          dict(type="USER_INPUT", step_index=2, status="DONE", content="b", source="USER_EXPLICIT"),
          dict(type="PLANNER_RESPONSE", step_index=3, status="DONE")],
         4, 0),
        # Missing user_index -> None
        ([dict(type="USER_INPUT", step_index=2, status="DONE", content="b", source="USER_EXPLICIT")],
         4, None),
    ]
    for lines, err_idx, user_idx in scenarios:
        parsed = read_transcript(lines)
        err_step = dict(step_index=err_idx, user_step_index=user_idx)
        turn_id = passed.step_turn_id(UUID, err_idx)
        fake = SimpleNamespace(
            home=None,
            read_conversation=lambda _t: parsed,
            _effective_classifier=lambda _c: errors.classify_error,
        )
        with mock.patch.object(history, "read_error_steps", lambda _h, _t: [err_step]):
            got = Source.turn_progress(fake, UUID, turn_id)
        cases.append(dict(lines=lines, error_index=err_idx, user_index=user_idx, expected=got))
    return cases


def binding_cases():
    limit_sample = next(
        s for s in SAMPLES
        if s["expected"].get("category") == "usage_limit"
        and s["expected"].get("blocked_pool") == "gemini"
        and s["expected"].get("reset_at") is not None
    )
    term_sample = next(
        s for s in SAMPLES
        if s["expected"].get("category") == "terminal_permission"
    )
    unk_sample = next(
        s for s in SAMPLES
        if s["expected"].get("category") == "unknown"
    )
    transient_sample = next(
        s for s in SAMPLES
        if s["expected"].get("category") == "server_5xx"
    )
    base_time = NOW - 600.0
    stamp = lambda at: field(1, int(at))
    meta_at = lambda at: field(1, stamp(at))

    def make_row(**over):
        row = dict(
            conversation_id=UUID,
            parent_conversation_id="",
            nesting_depth=0,
            status="CASCADE_RUN_STATUS_IDLE",
            step_count=2,
            last_user_input_step_index=-1,
            not_fully_idle=0,
            killed=0,
            last_modified_time=iso(base_time + 10),
            raw_summary=field(5, 1) + field(28, 4),
            raw_summary_type="blob",
        )
        row.update(over)
        return row

    cases = []
    scenarios = [
        ("clean_idle_unicode", make_row(), [
            dict(type="USER_INPUT", step_index=0, status="DONE", content="hello", source="USER_EXPLICIT",
                 created_at=iso(base_time), model="gemini-4-hydrogen-low"),
            dict(type="PLANNER_RESPONSE", step_index=1, status="DONE", created_at=iso(base_time + 2),
                 model="gemini-4-hydrogen-low"),
        ], [
            dict(idx=0, step_type=14, status=3, has_subtrajectory=False, error_details_bytes=0),
            dict(idx=1, step_type=15, status=3, has_subtrajectory=True, error_details_bytes=42),
        ], None, None, "계속 \"quote\" \\ \n\t\x08\x0c\x7f \U0001f600", NOW, None),
        ("terminal_not_unknown_allowed", make_row(
            step_count=36, last_user_input_step_index=34, raw_summary=field(5, 1) + field(28, 1)
        ), [
            dict(type="USER_INPUT", step_index=34, status="DONE", content="hi", source="USER_EXPLICIT",
                 created_at=iso(base_time), model="gemini-4-hydrogen-low"),
        ], [
            dict(idx=34, step_type=14, status=3, has_subtrajectory=False, error_details_bytes=0),
            dict(idx=term_sample["step"], step_type=17, status=term_sample["status"],
                 has_subtrajectory=False, error_details_bytes=10),
        ], (term_sample, 34, base_time + 2), term_sample["step"], "Go on.", NOW, None),
        ("unknown_error_refused", make_row(
            step_count=36, last_user_input_step_index=34, raw_summary=field(5, 1) + field(28, 1)
        ), [
            dict(type="USER_INPUT", step_index=34, status="DONE", content="hi", source="USER_EXPLICIT",
                 created_at=iso(base_time), model="gemini-4-hydrogen-low"),
        ], [
            dict(idx=34, step_type=14, status=3, has_subtrajectory=False, error_details_bytes=0),
            dict(idx=unk_sample["step"], step_type=17, status=unk_sample["status"],
                 has_subtrajectory=False, error_details_bytes=5),
        ], (unk_sample, 34, base_time + 2), unk_sample["step"], "Go on.", NOW, None),
        ("limit_before_reset_refused", make_row(
            step_count=36, last_user_input_step_index=34, raw_summary=field(5, 1) + field(28, 1)
        ), [
            dict(type="USER_INPUT", step_index=34, status="DONE", content="hi", source="USER_EXPLICIT",
                 created_at=iso(base_time), model="gemini-4-hydrogen-low"),
        ], [
            dict(idx=34, step_type=14, status=3, has_subtrajectory=False, error_details_bytes=0),
            dict(idx=limit_sample["step"], step_type=17, status=limit_sample["status"],
                 has_subtrajectory=False, error_details_bytes=0),
        ], (limit_sample, 34, base_time + 2), limit_sample["step"], "Go on.",
           limit_sample["expected"]["reset_at"] - 10.0, None),
        ("limit_after_reset_allowed", make_row(
            step_count=36, last_user_input_step_index=34, raw_summary=field(5, 1) + field(28, 1)
        ), [
            dict(type="USER_INPUT", step_index=34, status="DONE", content="hi", source="USER_EXPLICIT",
                 created_at=iso(base_time), model="gemini-4-hydrogen-low"),
        ], [
            dict(idx=34, step_type=14, status=3, has_subtrajectory=False, error_details_bytes=0),
            dict(idx=limit_sample["step"], step_type=17, status=limit_sample["status"],
                 has_subtrajectory=False, error_details_bytes=0),
        ], (limit_sample, 34, base_time + 2), limit_sample["step"], "Go on.",
           limit_sample["expected"]["reset_at"] + 10.0, None),
        ("limit_early_lifted_allowed", make_row(
            step_count=36, last_user_input_step_index=34, raw_summary=field(5, 1) + field(28, 1)
        ), [
            dict(type="USER_INPUT", step_index=34, status="DONE", content="hi", source="USER_EXPLICIT",
                 created_at=iso(base_time), model="gemini-4-hydrogen-low"),
        ], [
            dict(idx=34, step_type=14, status=3, has_subtrajectory=False, error_details_bytes=0),
            dict(idx=limit_sample["step"], step_type=17, status=limit_sample["status"],
                 has_subtrajectory=False, error_details_bytes=0),
        ], (limit_sample, 34, base_time + 2), limit_sample["step"], "Go on.",
           limit_sample["expected"]["reset_at"] - 10.0, base_time + 100.0),
        ("limit_of_another_model_allowed", make_row(
            step_count=36, last_user_input_step_index=34, raw_summary=field(5, 1) + field(28, 1)
        ), [
            dict(type="USER_INPUT", step_index=34, status="DONE", content="hi", source="USER_EXPLICIT",
                 created_at=iso(base_time), model="claude-sample"),
        ], [
            dict(idx=34, step_type=14, status=3, has_subtrajectory=False, error_details_bytes=0),
            dict(idx=limit_sample["step"], step_type=17, status=limit_sample["status"],
                 has_subtrajectory=False, error_details_bytes=0),
        ], (limit_sample, 34, base_time + 2), limit_sample["step"], "Go on.",
           limit_sample["expected"]["reset_at"] + 10.0, None),
        ("limit_of_another_model_before_reset_refused", make_row(
            step_count=36, last_user_input_step_index=34, raw_summary=field(5, 1) + field(28, 1)
        ), [
            dict(type="USER_INPUT", step_index=34, status="DONE", content="hi", source="USER_EXPLICIT",
                 created_at=iso(base_time), model="claude-sample"),
        ], [
            dict(idx=34, step_type=14, status=3, has_subtrajectory=False, error_details_bytes=0),
            dict(idx=limit_sample["step"], step_type=17, status=limit_sample["status"],
                 has_subtrajectory=False, error_details_bytes=0),
        ], (limit_sample, 34, base_time + 2), limit_sample["step"], "Go on.",
           limit_sample["expected"]["reset_at"] - 10.0, None),
        ("transient_error_allowed", make_row(
            step_count=36, last_user_input_step_index=34, raw_summary=field(5, 1) + field(28, 1)
        ), [
            dict(type="USER_INPUT", step_index=34, status="DONE", content="hi", source="USER_EXPLICIT",
                 created_at=iso(base_time), model="gemini-4-hydrogen-low"),
        ], [
            dict(idx=34, step_type=14, status=3, has_subtrajectory=False, error_details_bytes=0),
            dict(idx=transient_sample["step"], step_type=17, status=transient_sample["status"],
                 has_subtrajectory=False, error_details_bytes=0),
        ], (transient_sample, 34, base_time + 2), transient_sample["step"], "Go on.", NOW, None),
        ("superseded_unknown_error_allowed", make_row(
            step_count=38, last_user_input_step_index=36, raw_summary=field(5, 1) + field(28, 4)
        ), [
            dict(type="USER_INPUT", step_index=34, status="DONE", content="hi", source="USER_EXPLICIT",
                 created_at=iso(base_time), model="gemini-4-hydrogen-low"),
            dict(type="USER_INPUT", step_index=36, status="DONE", content="later", source="USER_EXPLICIT",
                 created_at=iso(base_time + 20), model="gemini-4-hydrogen-low"),
        ], [
            dict(idx=34, step_type=14, status=3, has_subtrajectory=False, error_details_bytes=0),
            dict(idx=unk_sample["step"], step_type=17, status=unk_sample["status"],
                 has_subtrajectory=False, error_details_bytes=0),
            dict(idx=36, step_type=14, status=3, has_subtrajectory=False, error_details_bytes=0),
        ], (unk_sample, 34, base_time + 2), 36, "Go on.", NOW, None),
        ("marker_already_present_refused", make_row(), [
            dict(type="USER_INPUT", step_index=0, status="DONE", content=f"hi {MARK}", source="USER_EXPLICIT",
                 created_at=iso(base_time), model="gemini-4-hydrogen-low"),
            dict(type="PLANNER_RESPONSE", step_index=1, status="DONE", created_at=iso(base_time + 2),
                 model="gemini-4-hydrogen-low"),
        ], [
            dict(idx=0, step_type=14, status=3, has_subtrajectory=False, error_details_bytes=0),
            dict(idx=1, step_type=15, status=3, has_subtrajectory=False, error_details_bytes=0),
        ], None, None, "Go on.", NOW, None),
    ]

    for name, row, lines, steps_rows, err_info, latest_idx, words, now_val, lifted in scenarios:
        entry = listed([row], include_subagents=False)[0]
        parsed = read_transcript(lines)
        err_list = []
        err_json = None
        if err_info is not None:
            sample, user_idx, stop_at = err_info
            meta = meta_at(stop_at)
            err_step = error_step(dict(
                index=sample["step"], status=sample["status"],
                payload=bytes(sample["data"]), metadata=meta, user=user_idx,
            ))
            err_list = [err_step]
            err_json = dict(
                index=sample["step"], status=sample["status"],
                payload=bytes(sample["data"]).hex(), metadata=meta.hex(), user=user_idx,
            )

        def fake_src():
            src = Source(Path(r"C:\Users\Example User\.gemini\antigravity"))
            return src

        src = fake_src()
        with (mock.patch.object(src, "_conversation_row", lambda _t: entry),
              mock.patch.object(src, "read_conversation", lambda _t: parsed),
              mock.patch.object(src, "conversation_steps", lambda _t: steps_rows),
              mock.patch.object(history, "conversation_is_idle", lambda _h, _t: True),
              mock.patch.object(history, "read_error_steps_with_latest", lambda _h, _t, newest_only=False: (err_list, latest_idx)),
              mock.patch.object(passed.time, "time", lambda: now_val)):
            got = src.message_claim_binding(UUID, MARK, words, KEY, now_val, lifted=lifted)
        cases.append(dict(
            name=name,
            row=plain(row),
            lines=lines,
            steps=steps_rows,
            error=err_json,
            latest=latest_idx,
            marker=MARK,
            words=words,
            home_key=KEY,
            now=now_val,
            lifted=lifted,
            expected=got,
        ))
    return cases


@mock.patch.object(history, "_is_file", lambda _: True)
def run():
    save("answers", dict(
        projects=project_key_cases(),
        task=task_cases(),
        turn_progress=turn_progress_cases(),
        binding=binding_cases(),
    ))


if __name__ == "__main__":
    run()
