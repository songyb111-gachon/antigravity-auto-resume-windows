-- PRAGMA user_version = 6;
-- PRAGMA application_id = 1128334853;
BEGIN TRANSACTION;
CREATE TABLE events (
            event_id INTEGER PRIMARY KEY AUTOINCREMENT,
            at REAL NOT NULL,
            interruption_id TEXT,
            chain_origin_id TEXT,
            code TEXT NOT NULL,
            from_state TEXT,
            to_state TEXT,
            reason TEXT,
            actor TEXT,
            turn_ref TEXT,
            flags INTEGER NOT NULL DEFAULT 0,
            value REAL
        );
INSERT INTO "events" VALUES(1,1797768010.0,'95fc4a2e15d689e50d59cf4c388a5e7b34cf44a562fc49cd6c35de6a15840f07','95fc4a2e15d689e50d59cf4c388a5e7b34cf44a562fc49cd6c35de6a15840f07','detected',NULL,'waiting_reset',NULL,'engine','failed',0,NULL);
INSERT INTO "events" VALUES(2,1797768010.0,'bd01474df46d1cf2ff29b250fb270e5adf0d2ba1c55e0f9f025ec5ad7348b1f8','bd01474df46d1cf2ff29b250fb270e5adf0d2ba1c55e0f9f025ec5ad7348b1f8','detected',NULL,'waiting_reset',NULL,'engine','failed',0,NULL);
INSERT INTO "events" VALUES(3,1797768010.0,'9dd12e3160ccd7c2c8807f630e91999457b64bb7142ef5dc8c4ad0f765cb7e31','9dd12e3160ccd7c2c8807f630e91999457b64bb7142ef5dc8c4ad0f765cb7e31','detected',NULL,'waiting_reset',NULL,'engine','failed',0,NULL);
INSERT INTO "events" VALUES(4,1797768700.0,'9dd12e3160ccd7c2c8807f630e91999457b64bb7142ef5dc8c4ad0f765cb7e31','9dd12e3160ccd7c2c8807f630e91999457b64bb7142ef5dc8c4ad0f765cb7e31','claim','waiting_reset','submitting',NULL,'engine',NULL,0,NULL);
INSERT INTO "events" VALUES(5,1797768010.0,'021368dcc89a447d7915c233c8e979fbef872bfbf453e089c484d365b1580afc','021368dcc89a447d7915c233c8e979fbef872bfbf453e089c484d365b1580afc','detected',NULL,'waiting_reset',NULL,'engine','failed',0,NULL);
INSERT INTO "events" VALUES(6,1797768700.0,'021368dcc89a447d7915c233c8e979fbef872bfbf453e089c484d365b1580afc','021368dcc89a447d7915c233c8e979fbef872bfbf453e089c484d365b1580afc','claim','waiting_reset','submitting',NULL,'engine',NULL,0,NULL);
INSERT INTO "events" VALUES(7,1797768010.0,'d87bf3cd9c72dd6a58c7ded8ba57918d1640d96b6a5ee8f89b996fde8300eb6e','d87bf3cd9c72dd6a58c7ded8ba57918d1640d96b6a5ee8f89b996fde8300eb6e','detected',NULL,'waiting_reset',NULL,'engine','failed',0,NULL);
INSERT INTO "events" VALUES(8,1797768700.0,'d87bf3cd9c72dd6a58c7ded8ba57918d1640d96b6a5ee8f89b996fde8300eb6e','d87bf3cd9c72dd6a58c7ded8ba57918d1640d96b6a5ee8f89b996fde8300eb6e','claim','waiting_reset','submitting',NULL,'engine',NULL,0,NULL);
INSERT INTO "events" VALUES(9,1797768710.0,'d87bf3cd9c72dd6a58c7ded8ba57918d1640d96b6a5ee8f89b996fde8300eb6e','d87bf3cd9c72dd6a58c7ded8ba57918d1640d96b6a5ee8f89b996fde8300eb6e','correlated','submitting','turn_started',NULL,'engine','recovery',0,NULL);
INSERT INTO "events" VALUES(10,1797768720.0,'d87bf3cd9c72dd6a58c7ded8ba57918d1640d96b6a5ee8f89b996fde8300eb6e','d87bf3cd9c72dd6a58c7ded8ba57918d1640d96b6a5ee8f89b996fde8300eb6e','state','turn_started','turn_completed',NULL,'engine',NULL,0,NULL);
INSERT INTO "events" VALUES(11,1797768730.0,'d87bf3cd9c72dd6a58c7ded8ba57918d1640d96b6a5ee8f89b996fde8300eb6e','d87bf3cd9c72dd6a58c7ded8ba57918d1640d96b6a5ee8f89b996fde8300eb6e','state','turn_completed','recovered',NULL,'engine',NULL,0,NULL);
INSERT INTO "events" VALUES(12,1797768010.0,'ea3a656aa8f685885d8b62ca173ddd96e778497afc82b6e8e5c0c6e1ce2eafd3','ea3a656aa8f685885d8b62ca173ddd96e778497afc82b6e8e5c0c6e1ce2eafd3','detected',NULL,'waiting_reset',NULL,'engine','failed',0,NULL);
INSERT INTO "events" VALUES(13,1797768020.0,'ea3a656aa8f685885d8b62ca173ddd96e778497afc82b6e8e5c0c6e1ce2eafd3','ea3a656aa8f685885d8b62ca173ddd96e778497afc82b6e8e5c0c6e1ce2eafd3','cancel','waiting_reset','cancelled','user_cancelled','gui',NULL,0,NULL);
INSERT INTO "events" VALUES(14,1797768010.0,'ba6c85764d1d8e5bcb9abb3dc6809a38f8810b5da7d126bb9caa4c5d9d4a003a','ba6c85764d1d8e5bcb9abb3dc6809a38f8810b5da7d126bb9caa4c5d9d4a003a','detected',NULL,'waiting_reset',NULL,'engine','failed',0,NULL);
INSERT INTO "events" VALUES(15,1797768010.0,'d09676f60336a1fc45d417e44f8c8ce6f467ad3e2f06e91aeb7a7f3a9d5ffe63','d09676f60336a1fc45d417e44f8c8ce6f467ad3e2f06e91aeb7a7f3a9d5ffe63','detected',NULL,'waiting_reset',NULL,'engine','failed',0,NULL);
CREATE TABLE interruptions (
            interruption_id TEXT PRIMARY KEY,
            thread_id TEXT NOT NULL,
            turn_id TEXT NOT NULL,
            completed_at REAL NOT NULL,
            started_at REAL,
            ordinal INTEGER NOT NULL,
            detected_at REAL NOT NULL,
            reset_at REAL,
            limit_type TEXT,
            uncertain INTEGER NOT NULL CHECK (uncertain IN (0, 1)),
            state TEXT NOT NULL,
            retry_count INTEGER NOT NULL,
            next_retry_at REAL NOT NULL,
            resumed_at REAL,
            last_error TEXT,
            marker TEXT NOT NULL,
            queue_id TEXT,
            submitted_at REAL,
            attempt_count INTEGER NOT NULL,
            cancel_requested INTEGER NOT NULL CHECK (cancel_requested IN (0, 1)),
            category TEXT NOT NULL DEFAULT 'usage_limit',
            recovery_attempts INTEGER NOT NULL DEFAULT 0,
            no_progress_count INTEGER NOT NULL DEFAULT 0
        , recovery_turn_id TEXT, recovery_client_id TEXT, recovery_turn_status TEXT, user_joined INTEGER NOT NULL DEFAULT 0, after_user_work INTEGER NOT NULL DEFAULT 0, legacy INTEGER NOT NULL DEFAULT 0, withdraw_reason TEXT, withdrawn_at REAL, withdraw_deleted INTEGER NOT NULL DEFAULT 0, withdraw_failures INTEGER NOT NULL DEFAULT 0, turn_started_at REAL, outcome_at REAL, first_queued_at REAL, last_claim_at REAL, parent_interruption_id TEXT, chain_origin_id TEXT NOT NULL DEFAULT '', chain_first_detected_at REAL NOT NULL DEFAULT 0, chain_continuations INTEGER NOT NULL DEFAULT 0, budget_resets INTEGER NOT NULL DEFAULT 0, retry_now_count INTEGER NOT NULL DEFAULT 0, usage_unavailable_seconds REAL NOT NULL DEFAULT 0, usage_probe_at REAL, gate_eval TEXT, gate_eval_at REAL, history_hidden_at REAL, not_before REAL, hold TEXT, task_print TEXT, context_tokens INTEGER, objection_at REAL, objection_until REAL, home_key TEXT NOT NULL DEFAULT '' CHECK (home_key = '' OR (length(home_key) = 64 AND home_key NOT GLOB '*[^0-9a-f]*')), conversation_pool TEXT NOT NULL DEFAULT '' CHECK (conversation_pool IN ('', 'gemini', 'claude_gpt', 'unknown')), blocked_pool TEXT NOT NULL DEFAULT '' CHECK (blocked_pool IN ('', 'gemini', 'claude_gpt', 'unknown')));
INSERT INTO "interruptions" VALUES('95fc4a2e15d689e50d59cf4c388a5e7b34cf44a562fc49cd6c35de6a15840f07','0a1b2c3d-0001-4000-8000-000000000001','1451f06b-42b3-5f92-97e7-97a2e75408d6',1797768002.0,1797768000.0,3,1797768010.0,1797771600.0,'five_hour',0,'waiting_reset',0,1797771600.0,NULL,NULL,'[antigravity-auto-resume:95fc4a2e15d689e5]',NULL,NULL,0,0,'usage_limit',0,0,NULL,NULL,NULL,0,0,0,NULL,NULL,0,0,NULL,NULL,NULL,NULL,NULL,'95fc4a2e15d689e50d59cf4c388a5e7b34cf44a562fc49cd6c35de6a15840f07',1797768010.0,0,0,0,0.0,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'','gemini','gemini');
INSERT INTO "interruptions" VALUES('bd01474df46d1cf2ff29b250fb270e5adf0d2ba1c55e0f9f025ec5ad7348b1f8','0a1b2c3d-0001-4000-8000-000000000002','a9c8d5d0-5034-5286-9431-2c0b8d7e8099',1797768002.0,1797768000.0,3,1797768010.0,1797768600.0,'five_hour',0,'waiting_reset',0,1797768600.0,NULL,NULL,'[antigravity-auto-resume:bd01474df46d1cf2]',NULL,NULL,0,0,'usage_limit',0,0,NULL,NULL,NULL,0,0,0,NULL,NULL,0,0,NULL,NULL,NULL,NULL,NULL,'bd01474df46d1cf2ff29b250fb270e5adf0d2ba1c55e0f9f025ec5ad7348b1f8',1797768010.0,0,0,0,0.0,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'','gemini','gemini');
INSERT INTO "interruptions" VALUES('9dd12e3160ccd7c2c8807f630e91999457b64bb7142ef5dc8c4ad0f765cb7e31','0a1b2c3d-0001-4000-8000-000000000003','f663ab8f-d301-5412-96d3-20fc2dca001e',1797768002.0,1797768000.0,3,1797768010.0,1797768600.0,'five_hour',0,'submitting',0,1797768600.0,NULL,NULL,'[antigravity-auto-resume:9dd12e3160ccd7c2]',NULL,1797768700.0,1,0,'usage_limit',0,0,NULL,NULL,NULL,0,0,0,NULL,NULL,0,0,NULL,NULL,NULL,1797768700.0,NULL,'9dd12e3160ccd7c2c8807f630e91999457b64bb7142ef5dc8c4ad0f765cb7e31',1797768010.0,1,0,0,0.0,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'','gemini','gemini');
INSERT INTO "interruptions" VALUES('021368dcc89a447d7915c233c8e979fbef872bfbf453e089c484d365b1580afc','0a1b2c3d-0001-4000-8000-000000000004','ab92fd5c-6431-541f-8154-cd262b708076',1797768002.0,1797768000.0,3,1797768010.0,1797768600.0,'five_hour',0,'submitting',0,1797768600.0,NULL,NULL,'[antigravity-auto-resume:021368dcc89a447d]',NULL,1797768700.0,1,0,'usage_limit',0,0,NULL,NULL,NULL,0,0,0,NULL,NULL,0,0,NULL,NULL,NULL,1797768700.0,NULL,'021368dcc89a447d7915c233c8e979fbef872bfbf453e089c484d365b1580afc',1797768010.0,1,0,0,0.0,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'','gemini','gemini');
INSERT INTO "interruptions" VALUES('d87bf3cd9c72dd6a58c7ded8ba57918d1640d96b6a5ee8f89b996fde8300eb6e','0a1b2c3d-0001-4000-8000-000000000005','f750608f-c25c-5a14-a293-71d12a0762e2',1797768002.0,1797768000.0,3,1797768010.0,1797768600.0,'five_hour',0,'recovered',0,1797768600.0,1797768710.0,NULL,'[antigravity-auto-resume:d87bf3cd9c72dd6a]',NULL,1797768700.0,1,0,'usage_limit',0,0,'09f4161e-8a37-5acf-ac48-d2beabe47edd',NULL,'completed',0,0,0,NULL,NULL,0,0,1797768710.0,1797768730.0,1797768700.0,1797768700.0,NULL,'d87bf3cd9c72dd6a58c7ded8ba57918d1640d96b6a5ee8f89b996fde8300eb6e',1797768010.0,1,0,0,0.0,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'','gemini','gemini');
INSERT INTO "interruptions" VALUES('ea3a656aa8f685885d8b62ca173ddd96e778497afc82b6e8e5c0c6e1ce2eafd3','0a1b2c3d-0001-4000-8000-000000000006','392035c0-bf98-59a6-8019-efb489616d46',1797768002.0,1797768000.0,3,1797768010.0,1797768600.0,'five_hour',0,'cancelled',0,1797768020.0,NULL,'user_cancelled','[antigravity-auto-resume:ea3a656aa8f68588]',NULL,NULL,0,1,'usage_limit',0,0,NULL,NULL,NULL,0,0,0,NULL,NULL,0,0,NULL,1797768020.0,NULL,NULL,NULL,'ea3a656aa8f685885d8b62ca173ddd96e778497afc82b6e8e5c0c6e1ce2eafd3',1797768010.0,0,0,0,0.0,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'','gemini','gemini');
INSERT INTO "interruptions" VALUES('ba6c85764d1d8e5bcb9abb3dc6809a38f8810b5da7d126bb9caa4c5d9d4a003a','0a1b2c3d-0001-4000-8000-000000000007','b7ea623d-3ef6-538c-9b9b-6e675d131e53',1797768002.0,1797768000.0,3,1797768010.0,1797768600.0,'five_hour',0,'waiting_reset',0,1797768600.0,NULL,NULL,'[antigravity-auto-resume:ba6c85764d1d8e5b]',NULL,NULL,0,0,'usage_limit',0,0,NULL,NULL,NULL,0,0,0,NULL,NULL,0,0,NULL,NULL,NULL,NULL,NULL,'ba6c85764d1d8e5bcb9abb3dc6809a38f8810b5da7d126bb9caa4c5d9d4a003a',1797768010.0,0,0,0,0.0,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'','gemini','gemini');
INSERT INTO "interruptions" VALUES('d09676f60336a1fc45d417e44f8c8ce6f467ad3e2f06e91aeb7a7f3a9d5ffe63','0a1b2c3d-0001-4000-8000-000000000008','94d8c6ad-3937-55d4-988e-ab795024c927',1797768002.0,1797768000.0,3,1797768010.0,1797775200.0,'five_hour',0,'waiting_reset',0,1797775200.0,NULL,NULL,'[antigravity-auto-resume:d09676f60336a1fc]',NULL,NULL,0,0,'usage_limit',0,0,NULL,NULL,NULL,0,0,0,NULL,NULL,0,0,NULL,NULL,NULL,NULL,NULL,'d09676f60336a1fc45d417e44f8c8ce6f467ad3e2f06e91aeb7a7f3a9d5ffe63',1797768010.0,0,0,0,0.0,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'','claude_gpt','claude_gpt');
CREATE TABLE notices (
            interruption_id TEXT PRIMARY KEY,
            thread_id TEXT NOT NULL,
            category TEXT NOT NULL,
            raised_at REAL NOT NULL,
            seen_at REAL
        );
CREATE TABLE settings (
            singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
            enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
            armed_at REAL NOT NULL,
            poll_seconds INTEGER NOT NULL
        , observe_only INTEGER NOT NULL DEFAULT 0 CHECK (observe_only IN (0, 1)));
INSERT INTO "settings" VALUES(1,1,1797767900.0,30,0);
CREATE TABLE threads (
            thread_id TEXT PRIMARY KEY,
            enabled INTEGER NOT NULL CHECK (enabled IN (0, 1))
        , tier TEXT);
INSERT INTO "threads" VALUES('0a1b2c3d-0001-4000-8000-000000000007',0,NULL);
CREATE TABLE watcher_status (
            singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
            pid INTEGER,
            session_id TEXT,
            started_at REAL,
            last_tick_at REAL,
            last_tick_ok INTEGER,
            engine_state TEXT,
            code_version TEXT
        , usage_at REAL, usage TEXT, awake_since REAL, memory_peak INTEGER, end_mark TEXT, ended_at REAL, sign_in TEXT, booted_at REAL, homes TEXT);
CREATE INDEX interruptions_thread ON interruptions(thread_id);
CREATE INDEX events_record ON events(interruption_id, at);
CREATE INDEX interruptions_thread_turn ON interruptions(thread_id, turn_id);
CREATE UNIQUE INDEX interruptions_recovery_turn ON interruptions(recovery_turn_id) WHERE recovery_turn_id IS NOT NULL;
CREATE INDEX interruptions_claims ON interruptions(thread_id, last_claim_at);
CREATE INDEX interruptions_chain ON interruptions(chain_origin_id);
DELETE FROM "sqlite_sequence";
INSERT INTO "sqlite_sequence" VALUES('events',15);
COMMIT;
