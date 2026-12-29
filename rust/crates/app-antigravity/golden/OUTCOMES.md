# Recorded outcomes

Each outcome shows the original count followed by the count from Python 0.1.2. The original counts exclude the patch overlays. No outcome disappeared.

File | Result counted | Before to after
--- | --- | ---
cli_folder | same | False 907 to 907, True 1999 to 1999
cli_hold | loaded | elsewhere 31 to 31, loaded 384 to 384, unknown 585 to 585
cli_quota | allowed | False 346 to 346, True 254 to 254
cli_run | outcome | accepted 196 to 197, not_started 885 to 886, unknown 19 to 19
cli_store.open | open | False 285 to 285, None 41 to 41, True 174 to 174
cli_store.went | went | False 456 to 456, True 44 to 44
cli_store.listed | CLI entry present | False 80 to 80, True 16 to 16
cli_store.tend | end | None 9 to 9, capped 105 to 105, completed 11 to 11, failed 11 to 11, interrupted 80 to 80, lost 84 to 84
cli_version | enough | False 102 to 102, True 125 to 125
cli_workspace | folder present | False 294 to 294, True 142 to 142
delivery | any hits | False 298 to 298, True 284 to 284
errors | reason | background_tasks 14 to 14, canceled 8 to 8, capacity_exhausted 58 to 50, credits_or_spend 103 to 103, damaged_payload 236 to 236, deadline_exceeded 7 to 7, effect_inline 25 to 25, effect_retry_feedback 25 to 25, effect_retry_silent 25 to 25, effect_retry_transient 20 to 20, effect_unknown 66 to 66, error_id_step_mismatch 41 to 41, error_status_mismatch 2 to 2, interrupted_app_resumes 87 to 87, invalid_argument 53 to 53, invalid_reset_time 10 to 10, missing_error_code 10 to 10, missing_reset_time 14 to 14, not_found 49 to 48, not_fully_idle 12 to 12, permission_denied 8 to 22, quota_exhausted 34 to 34, quota_reason_missing 10 to 10, rate_limit_exceeded 4 to 4, resource_exhausted 9 to 9, retry_delay_beyond_a_day 7 to 7, server_error 28 to 28, step_not_finished 46 to 46, step_type_mismatch 77 to 77, summary_refused 15 to 15, terminal_error 87 to 85, termination_not_error 9 to 9, unauthenticated 33 to 33, unknown_error_code 40 to 40, unknown_error_reason 104 to 101, verification_required 132 to 132
forbidden | forbidden | False 679 to 679, True 1721 to 1721
listing | all | 0 438 to 438, 1 1056 to 1056, None 6 to 6
listing_desktop.desktop | running | False 28 to 28, None 21 to 21, True 251 to 251
listing_desktop.stalled | any stalls | False 694 to 694, None 65 to 65, True 241 to 241
passed_judge | skip reason | background_tasks 61 to 61, conversation_not_idle 70 to 70, interrupted_app_resumes 253 to 253, newer_turn 184 to 184, not_fully_idle 91 to 91, not_recovered_kind 265 to 315, other_kind 68 to 68, projection_stale 146 to 146, taken 720 to 670, termination_not_error 77 to 77, unknown_conversation 65 to 65
passed_over | any passed lines | empty 312 to 311, passed 288 to 289
quota | readiness reason | agy_output_unreadable 93 to 93, ai_credits_not_safe 260 to 260, live_reading 6 to 6, no_binding_bucket 5 to 5, pool_absent 26 to 26, ready 13 to 13, unknown_blocked_pool 206 to 206
ready_compat | gate | checked 27 to 27, failed_here 28 to 28, incompatible 29 to 29, structurally_compatible 72 to 72, unknown 343 to 343, verified 23 to 23
ready_engine | gate | checked 1 to 1, failed_here 1 to 1, incompatible 1 to 1, structurally_compatible 1 to 1, unknown 67 to 67, verified 1 to 1
ready_loaded | loaded | loaded 1 to 1, notLoaded 8 to 8, unknown 39 to 39
ready_plugin | state | missing 26 to 26, other_installation 79 to 79, present 290 to 290, unreadable 205 to 205
ready_quota | available | False 83 to 83, None 1172 to 1172, True 245 to 245
ready_word | word | app_closed 2 to 2, no_answer 2 to 2, off 1 to 1, on 3 to 3, stale 1 to 1
relay_attempt | file named | True 542 to 542
relay_beat | state | off 31 to 31, on 232 to 232, stale 291 to 291
relay_name | marker present | True 600 to 600
relay_outcome | outcome | accepted 1 to 1, not_started 17 to 18, unknown 538 to 539
relay_plugin | enabled | False 13 to 13, True 6 to 6
relay_request | expected | None 122 to 122, expired 61 to 61, refused:consent 39 to 39, refused:conversation_id 29 to 29, refused:conversation_unavailable 48 to 48, refused:format 126 to 126, refused:relay_changed 63 to 63, refused:request_id 255 to 255, refused:text 25 to 25, refused:timestamp 108 to 108, refused:unbound 128 to 128
relay_seen | any state write | unchanged 224 to 224, write 476 to 476
relay_send | outcome | expired 3 to 3, failed:3 2 to 2, refused:consent 152 to 152, refused:conversation_id 64 to 64, refused:model 0 to 1, refused:text 166 to 166, refused:unbound 109 to 109, sent 73 to 74, timeout 1 to 1, unanswered 154 to 154, withdrawn 176 to 176
relay_worker | outcome | expired 23 to 23, failed:-7 58 to 58, failed:1 55 to 55, refused:agentapi_unavailable 91 to 91, refused:app_exited 33 to 33, refused:consent 349 to 349, refused:conversation_unavailable 92 to 92, refused:disabled 32 to 32, refused:launch 38 to 38, refused:model 0 to 1, refused:relay_changed 26 to 26, refused:stopping 49 to 49, sent 194 to 195, timeout 84 to 84, unanswered 76 to 76
steps | refusal | None 3 to 3, background_tasks 39 to 39, not_fully_idle 352 to 352, termination_not_error 186 to 186
wire | decoded | False 260 to 260, True 311 to 311
steps.visibility | hidden | True 4 to 4, False 1 to 1
steps.times | known | True 2 to 2, False 1 to 1
models | valid ID | True 6 to 6, False 7 to 7
models | pool | gemini 1 to 1, claude_gpt 3 to 3, unknown 9 to 9
models | room | True 4 to 4, False 3 to 3
models | error kind | permission_denied 5 to 5, not_found 2 to 2, capacity_exhausted 2 to 2
models | other examples | carried 3 to 3, request times 6 to 6, listing 1 to 1, answer model 1 to 1

The last seven rows came from the auxiliary fixtures. The error, judgment and passed-over patches now contribute directly to the main results.

Python 0.1.2 gives permission denial precedence over conflicting reason text. It replaces 8 capacity, 3 unknown reason, 2 terminal and 1 not found answers. The same inputs move 50 judgments from taken to not_recovered_kind and one empty passed-over result gains a not_recovered_kind line. In total 87 judgment rows and 15 passed-over rows changed, including metadata and line details.

The extra CLI, watcher and worker cases exercise an explicit model and an invalid one. The two extra receipt strings are refused:model and the bare word model.
