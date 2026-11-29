-- TW-Overlay 3.4.1 app-data.db 최신 스키마 (user_version 9). 실제 DB의 sqlite_master에서 정의만 옮겼다(데이터 없음).
-- TWeak은 3.4.2 브리지 릴리즈가 마이그레이션을 끝낸 이 스키마의 DB만 읽고 쓴다. 과거 마이그레이션은 옮기지 않는다.
-- 일지 테이블과 프로필 저장소 테이블이 같은 파일에 있다(기존 앱과 같은 구조).

CREATE TABLE activity_logs (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        date TEXT NOT NULL,
        type TEXT NOT NULL,
        content TEXT NOT NULL,
        time TEXT NOT NULL,
        amount INTEGER DEFAULT 0,
        source TEXT NOT NULL DEFAULT 'automatic', profile_id TEXT, record_uuid TEXT, record_device_id TEXT, record_session_id TEXT, source_file_id INTEGER, source_offset INTEGER,
        FOREIGN KEY (date) REFERENCES diaries(date)
      );

CREATE TABLE alarm_logs (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        timestamp INTEGER NOT NULL,
        scheduled_at INTEGER NOT NULL,
        recorded_at INTEGER NOT NULL,
        delivery_status TEXT NOT NULL DEFAULT 'fired',
        dedupe_key TEXT,
        type TEXT NOT NULL,
        title TEXT NOT NULL,
        message TEXT NOT NULL
      , profile_id TEXT, record_uuid TEXT, record_device_id TEXT, record_session_id TEXT);

CREATE TABLE app_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);

CREATE TABLE chat_sync_committed_events (
        event_id TEXT PRIMARY KEY,
        committed_at INTEGER NOT NULL
      , profile_id TEXT);

CREATE TABLE diaries (
        date TEXT PRIMARY KEY,
        total_score INTEGER DEFAULT 0,
        monster_id TEXT DEFAULT '',
        daily_done INTEGER DEFAULT 0,
        daily_total INTEGER DEFAULT 0,
        weekly_done INTEGER DEFAULT 0,
        weekly_total INTEGER DEFAULT 0
      );

CREATE TABLE diary_chat_activity_events(event_id TEXT PRIMARY KEY,date TEXT NOT NULL,activity_id INTEGER,review TEXT,legacy INTEGER NOT NULL DEFAULT 0);

CREATE TABLE diary_deleted_sources(file_id INTEGER NOT NULL,source_offset INTEGER NOT NULL,signature TEXT NOT NULL,
        profile_id TEXT,date TEXT NOT NULL,PRIMARY KEY(file_id,source_offset,signature));

CREATE TABLE diary_fee_duplicates(legacy_uuid TEXT PRIMARY KEY,canonical_uuid TEXT NOT NULL);

CREATE TABLE diary_homework_completions(
      record_uuid TEXT PRIMARY KEY,profile_id TEXT NOT NULL,item_id TEXT NOT NULL,
      completed_at INTEGER NOT NULL,cycle_start INTEGER NOT NULL,cancelled_at INTEGER);

CREATE TABLE diary_homework_snapshots(date TEXT NOT NULL,profile_id TEXT NOT NULL,PRIMARY KEY(date,profile_id));

CREATE TABLE diary_legacy_homework_days(date TEXT PRIMARY KEY);

CREATE TABLE diary_live_activity_events(id INTEGER PRIMARY KEY,line_key TEXT NOT NULL,date TEXT NOT NULL,
        profile_id TEXT,signature TEXT NOT NULL,activity_id INTEGER NOT NULL);

CREATE TABLE diary_profile_days(
        date TEXT NOT NULL REFERENCES diaries(date),profile_id TEXT,
        total_score INTEGER NOT NULL DEFAULT 0,monster_id TEXT NOT NULL DEFAULT '',
        daily_done INTEGER NOT NULL DEFAULT 0,daily_total INTEGER NOT NULL DEFAULT 0,
        weekly_done INTEGER NOT NULL DEFAULT 0,weekly_total INTEGER NOT NULL DEFAULT 0);

CREATE TABLE diary_profile_meta(key TEXT PRIMARY KEY,value TEXT NOT NULL);

CREATE TABLE elso_flush_operations (
        operation_id TEXT PRIMARY KEY,
        committed_at INTEGER NOT NULL
      );

CREATE TABLE gold_pouch_flush_operations (
        operation_id TEXT PRIMARY KEY,
        committed_at INTEGER NOT NULL
      );

CREATE TABLE homework_cycle_progress(
        profile_id TEXT NOT NULL,item_id TEXT NOT NULL,cycle_start INTEGER NOT NULL,source_key TEXT NOT NULL,
        count INTEGER NOT NULL,is_increment INTEGER NOT NULL,occurred_at INTEGER NOT NULL,
        PRIMARY KEY(profile_id,item_id,cycle_start,source_key));

CREATE TABLE homework_logs (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        date TEXT NOT NULL,
        content_id TEXT NOT NULL,
        content_name TEXT NOT NULL,
        category TEXT NOT NULL,
        type TEXT NOT NULL,
        completed_at INTEGER NOT NULL, source TEXT NOT NULL DEFAULT 'checklist', profile_id TEXT, record_uuid TEXT, record_device_id TEXT, record_session_id TEXT,
        FOREIGN KEY (date) REFERENCES diaries(date)
      );

CREATE TABLE hunting_grounds (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        image_path TEXT NOT NULL,
        zoom REAL NOT NULL,
        s REAL NOT NULL,
        ox REAL NOT NULL,
        oy REAL NOT NULL,
        fx REAL NOT NULL,
        fy REAL NOT NULL,
        is_swap INTEGER NOT NULL
      );

CREATE TABLE hunting_paths (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        hunting_ground_id TEXT NOT NULL,
        seq INTEGER NOT NULL,
        x INTEGER NOT NULL,
        y INTEGER NOT NULL,
        color TEXT,
        FOREIGN KEY (hunting_ground_id) REFERENCES hunting_grounds(id) ON DELETE CASCADE
      );

CREATE TABLE legacy_character_profiles (character_id TEXT PRIMARY KEY, profile_id TEXT NOT NULL REFERENCES play_profiles(id));

CREATE TABLE log_file_aliases(fingerprint TEXT PRIMARY KEY,file_id INTEGER NOT NULL REFERENCES log_files(id));

CREATE TABLE log_files(id INTEGER PRIMARY KEY,content_key TEXT NOT NULL UNIQUE,file_path TEXT NOT NULL,log_date TEXT NOT NULL,
          probe_length INTEGER,probe_hash TEXT);

CREATE TABLE log_ranges(file_id INTEGER NOT NULL REFERENCES log_files(id),start_offset INTEGER NOT NULL,end_offset INTEGER NOT NULL,
          state TEXT NOT NULL CHECK(state IN ('applied','pending','ignored','legacy')),profile_id TEXT REFERENCES play_profiles(id),session_id TEXT,
          log_date TEXT NOT NULL,end_sample TEXT,PRIMARY KEY(file_id,start_offset));

CREATE TABLE pending_profile_events (event_id TEXT PRIMARY KEY, session_id TEXT NOT NULL, occurred_at INTEGER NOT NULL,
            payload TEXT NOT NULL, assigned_profile_id TEXT REFERENCES play_profiles(id), resolved_at INTEGER);

CREATE TABLE play_profiles (id TEXT PRIMARY KEY, name TEXT NOT NULL, created_at INTEGER NOT NULL,
            last_used_at INTEGER, deleted_at INTEGER);

CREATE TABLE profile_change_log (change_id TEXT PRIMARY KEY, device_id TEXT NOT NULL, sequence INTEGER NOT NULL,
            profile_id TEXT, scope TEXT NOT NULL, field TEXT NOT NULL, operation TEXT NOT NULL, value TEXT NOT NULL,
            changed_at INTEGER NOT NULL, clock_source TEXT NOT NULL, uncertainty_ms REAL, base_revision INTEGER NOT NULL,
            UNIQUE(device_id,sequence));

CREATE TABLE profile_event_receipts(event_id TEXT PRIMARY KEY,session_id TEXT NOT NULL,occurred_at INTEGER NOT NULL,payload_hash TEXT NOT NULL,assigned_profile_id TEXT,resolved_at INTEGER NOT NULL);

CREATE TABLE profile_homework (profile_id TEXT NOT NULL REFERENCES play_profiles(id), item_id TEXT NOT NULL,
            definition TEXT NOT NULL, state TEXT NOT NULL, position INTEGER NOT NULL, PRIMARY KEY(profile_id,item_id));

CREATE TABLE profile_homework_deleted_items(profile_id TEXT NOT NULL,item_id TEXT NOT NULL,PRIMARY KEY(profile_id,item_id));

CREATE TABLE profile_homework_expiry(profile_id TEXT NOT NULL,item_id TEXT NOT NULL,recorded_at INTEGER NOT NULL,expires_at INTEGER NOT NULL,
      PRIMARY KEY(profile_id,item_id),FOREIGN KEY(profile_id,item_id) REFERENCES profile_homework(profile_id,item_id) ON DELETE CASCADE);

CREATE TABLE profile_ignored_log_ranges(fingerprint TEXT NOT NULL,start_offset INTEGER NOT NULL,end_offset INTEGER NOT NULL,PRIMARY KEY(fingerprint,start_offset,end_offset));

CREATE TABLE profile_local_state (profile_id TEXT PRIMARY KEY REFERENCES play_profiles(id), value TEXT NOT NULL);

CREATE TABLE profile_log_legacy_aggregates(fingerprint TEXT PRIMARY KEY,profile_id TEXT NOT NULL REFERENCES play_profiles(id),value TEXT NOT NULL);

CREATE TABLE profile_log_line_owners(line_key BLOB PRIMARY KEY,log_date TEXT NOT NULL,profile_id TEXT REFERENCES play_profiles(id),live INTEGER NOT NULL CHECK(live IN (0,1)));

CREATE TABLE profile_log_source_ranges(fingerprint TEXT NOT NULL,start_offset INTEGER NOT NULL,end_offset INTEGER NOT NULL,profile_id TEXT REFERENCES play_profiles(id),PRIMARY KEY(fingerprint,start_offset));

CREATE TABLE profile_log_sources(file_key TEXT PRIMARY KEY,state_json TEXT NOT NULL);

CREATE TABLE profile_log_sync_state(profile_id TEXT NOT NULL REFERENCES play_profiles(id),file_key TEXT NOT NULL,state_json TEXT NOT NULL,PRIMARY KEY(profile_id,file_key));

CREATE TABLE profile_revisions (scope TEXT NOT NULL, profile_id TEXT NOT NULL, revision INTEGER NOT NULL,
            PRIMARY KEY(scope,profile_id));

CREATE TABLE profile_runtime_events(
          sequence INTEGER PRIMARY KEY, event_id TEXT NOT NULL UNIQUE REFERENCES pending_profile_events(event_id),
          profile_id TEXT NOT NULL REFERENCES play_profiles(id));

CREATE TABLE profile_runtime_ranges(profile_id TEXT NOT NULL,file_id INTEGER NOT NULL,start_offset INTEGER NOT NULL,
          end_offset INTEGER NOT NULL,log_date TEXT NOT NULL,PRIMARY KEY(profile_id,file_id,start_offset));

CREATE TABLE profile_runtime_state(profile_id TEXT PRIMARY KEY REFERENCES play_profiles(id),value TEXT NOT NULL);

CREATE TABLE profile_settings (profile_id TEXT NOT NULL REFERENCES play_profiles(id), key TEXT NOT NULL,
            value TEXT NOT NULL, PRIMARY KEY(profile_id,key));

CREATE TABLE profile_sync_cells(key TEXT PRIMARY KEY,heads TEXT NOT NULL);

CREATE TABLE profile_sync_ids(local_id TEXT PRIMARY KEY,remote_id TEXT NOT NULL UNIQUE);

CREATE TABLE profile_sync_materialized(profile TEXT PRIMARY KEY,value TEXT NOT NULL);

CREATE TABLE profile_sync_meta(key TEXT PRIMARY KEY,value TEXT NOT NULL);

CREATE TABLE profile_sync_own(key TEXT PRIMARY KEY,value TEXT NOT NULL);

CREATE TABLE profile_sync_progress_evidence(key TEXT NOT NULL,device TEXT NOT NULL,sequence INTEGER NOT NULL,value TEXT NOT NULL,PRIMARY KEY(key,device));

CREATE TABLE profile_sync_sources(key TEXT NOT NULL,device TEXT NOT NULL,sequence INTEGER NOT NULL,value TEXT NOT NULL,PRIMARY KEY(key,device));

CREATE TABLE profile_sync_tombstones(key TEXT PRIMARY KEY);

CREATE TABLE profile_tools(profile_id TEXT NOT NULL REFERENCES play_profiles(id),key TEXT NOT NULL,value TEXT NOT NULL,PRIMARY KEY(profile_id,key));

CREATE TABLE shared_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);

CREATE TABLE shout_history (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        timestamp INTEGER NOT NULL, -- Unix Timestamp
        sender TEXT NOT NULL,
        message TEXT NOT NULL
      , shout_kind TEXT);

CREATE TABLE timer_records (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        date TEXT NOT NULL,
        duration INTEGER NOT NULL,
        title TEXT DEFAULT '',
        series TEXT NOT NULL,
        core_master TEXT NOT NULL,
        coefficient REAL NOT NULL,
        char_main INTEGER NOT NULL DEFAULT 0,
        char_sub INTEGER NOT NULL DEFAULT 0,
        base_main INTEGER NOT NULL,
        enchant_main INTEGER NOT NULL,
        base_sub INTEGER NOT NULL,
        enchant_sub INTEGER NOT NULL,
        accuracy INTEGER NOT NULL,
        raw_profile_data TEXT NOT NULL
      , profile_id TEXT, record_uuid TEXT, record_device_id TEXT, record_session_id TEXT);

CREATE TABLE treasury_runs (
        server INTEGER NOT NULL, characterId TEXT NOT NULL, characterName TEXT NOT NULL,
        weekStart TEXT NOT NULL, run INTEGER NOT NULL CHECK(run BETWEEN 1 AND 7),
        startedAt INTEGER NOT NULL, expiresAt INTEGER NOT NULL, pouches INTEGER NOT NULL DEFAULT 0,
        completed INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY(server, characterId, weekStart, run)
      );

CREATE TABLE word_alarm_chat_context (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        alarm_id INTEGER NOT NULL,
        timestamp INTEGER NOT NULL, -- Unix Timestamp
        sender TEXT NOT NULL,
        message TEXT NOT NULL,
        color TEXT NOT NULL,
        FOREIGN KEY (alarm_id) REFERENCES word_alarm_history(id) ON DELETE CASCADE
      );

CREATE TABLE word_alarm_history (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        alarm_timestamp INTEGER NOT NULL, -- Unix Timestamp
        keyword TEXT NOT NULL,
        sender TEXT NOT NULL,
        message TEXT NOT NULL
      );

CREATE INDEX idx_activity_logs_date_time_content ON activity_logs (date, time, content);

CREATE INDEX idx_activity_logs_date_type ON activity_logs (date, type);

CREATE INDEX idx_activity_logs_profile ON activity_logs(profile_id);

CREATE INDEX idx_activity_logs_profile_id ON activity_logs (profile_id);

CREATE UNIQUE INDEX idx_activity_logs_record_uuid ON activity_logs(record_uuid);

CREATE INDEX idx_activity_logs_source ON activity_logs(source_file_id,source_offset) WHERE source_file_id IS NOT NULL;

CREATE INDEX idx_alarm_logs_profile ON alarm_logs(profile_id);

CREATE UNIQUE INDEX idx_alarm_logs_profile_dedupe_key_unique ON alarm_logs(COALESCE(profile_id,''),dedupe_key) WHERE dedupe_key IS NOT NULL;

CREATE UNIQUE INDEX idx_alarm_logs_record_uuid ON alarm_logs(record_uuid);

CREATE INDEX idx_alarm_logs_recorded_at
    ON alarm_logs (recorded_at);

CREATE INDEX idx_alarm_logs_timestamp ON alarm_logs (timestamp);

CREATE INDEX idx_diary_chat_activity_date ON diary_chat_activity_events(date);

CREATE UNIQUE INDEX idx_diary_chat_activity_row ON diary_chat_activity_events(activity_id) WHERE activity_id>0;

CREATE INDEX idx_diary_homework_completion_item
        ON diary_homework_completions(profile_id,item_id,completed_at,cancelled_at);

CREATE INDEX idx_diary_live_activity_date ON diary_live_activity_events(date);

CREATE INDEX idx_diary_live_activity_line ON diary_live_activity_events(line_key,signature);

CREATE INDEX idx_diary_live_activity_row ON diary_live_activity_events(activity_id);

CREATE UNIQUE INDEX idx_diary_profile_days_key ON diary_profile_days(date,COALESCE(profile_id,''));

CREATE INDEX idx_homework_logs_date_content ON homework_logs (date, content_id);

CREATE INDEX idx_homework_logs_profile ON homework_logs(profile_id);

CREATE UNIQUE INDEX idx_homework_logs_profile_date_content_unique ON homework_logs(date,content_id,COALESCE(profile_id,''));

CREATE INDEX idx_homework_logs_profile_id ON homework_logs (profile_id);

CREATE UNIQUE INDEX idx_homework_logs_record_uuid ON homework_logs(record_uuid);

CREATE INDEX idx_log_ranges_end ON log_ranges(file_id,end_offset);

CREATE INDEX idx_log_ranges_profile ON log_ranges(profile_id,state,log_date);

CREATE INDEX idx_pending_profile_owner ON pending_profile_events(assigned_profile_id)
          WHERE resolved_at IS NULL AND assigned_profile_id IS NOT NULL;

CREATE INDEX idx_pending_profile_session_time ON pending_profile_events(session_id,occurred_at)
          WHERE resolved_at IS NULL;

CREATE INDEX idx_profile_change_field ON profile_change_log(scope,profile_id,field);

CREATE INDEX idx_profile_event_receipts_occurred ON profile_event_receipts(occurred_at);

CREATE INDEX idx_profile_events_resolved ON pending_profile_events(resolved_at);

CREATE INDEX idx_profile_log_lines_date ON profile_log_line_owners(log_date);

CREATE INDEX idx_profile_runtime_events_owner ON profile_runtime_events(profile_id,sequence);

CREATE INDEX idx_profile_tool_changes ON profile_change_log(profile_id,field)
          WHERE scope='profile-tool';

CREATE INDEX idx_shout_history_sender_msg ON shout_history (sender, message);

CREATE INDEX idx_shout_history_timestamp ON shout_history (timestamp);

CREATE INDEX idx_timer_records_date ON timer_records (date);

CREATE INDEX idx_timer_records_profile ON timer_records(profile_id);

CREATE UNIQUE INDEX idx_timer_records_record_uuid ON timer_records(record_uuid);

CREATE INDEX idx_word_alarm_ctx_alarm_id ON word_alarm_chat_context (alarm_id);

CREATE INDEX idx_word_alarm_timestamp ON word_alarm_history (alarm_timestamp);

CREATE INDEX pending_profile_session ON pending_profile_events(session_id,resolved_at);

CREATE VIEW diary_visible_activity_logs AS SELECT v.*,CASE WHEN v.type='calc' THEN v.legacy_review ELSE 0 END AS legacy_gold_review FROM (
      SELECT a.*, CASE WHEN a.profile_id IS NULL AND a.record_device_id IS NULL AND a.record_session_id IS NULL
  AND a.amount>0 AND a.source IN ('automatic','legacy-unknown') AND (
    (a.type='calc' AND a.content='[자동] 금화 주머니 환산' AND EXISTS(SELECT 1 FROM activity_logs b
  JOIN profile_log_sync_state s ON s.profile_id=b.profile_id
  JOIN json_each(s.state_json,'$.goldPouchSeedByDate') g ON g.key=a.date 
  WHERE b.date=a.date AND b.type=a.type AND b.content=a.content AND b.amount>0 AND b.source IN ('automatic','legacy-unknown')
    AND json_extract(g.value,'$.totalAmount')>0))
    OR (a.type='elso' AND a.content='엘소 포인트 획득' AND EXISTS(SELECT 1 FROM activity_logs b
  JOIN profile_log_sync_state s ON s.profile_id=b.profile_id
  JOIN json_each(s.state_json,'$.elsoByDate') g ON g.key=a.date 
  WHERE b.date=a.date AND b.type=a.type AND b.content=a.content AND b.amount>0 AND b.source IN ('automatic','legacy-unknown')
    AND json_extract(g.value,'$.totalAmount')>0))
    OR (a.type='loot' AND a.content LIKE '[득템] [% 마정석]' AND EXISTS(SELECT 1 FROM activity_logs b
  JOIN profile_log_sync_state s ON s.profile_id=b.profile_id
  JOIN json_each(s.state_json,'$.magicStones') g ON g.key=a.date JOIN json_each(g.value) k ON a.content='[득템] ['||k.key||' 마정석]'
  WHERE b.date=a.date AND b.type=a.type AND b.content=a.content AND b.amount>0 AND b.source IN ('automatic','legacy-unknown')
    AND json_extract(k.value,'$.totalCount')>0)))
  THEN 1 ELSE 0 END AS legacy_review FROM activity_logs a
      WHERE NOT EXISTS(SELECT 1 FROM diary_fee_duplicates d JOIN activity_logs c ON c.record_uuid=d.canonical_uuid
        WHERE d.legacy_uuid=a.record_uuid AND (a.profile_id IS c.profile_id OR NOT EXISTS(SELECT 1 FROM play_profiles p WHERE p.id=a.profile_id AND p.deleted_at IS NULL)))) v;

CREATE VIEW profile_homework_progress AS SELECT h.*,e.expires_at FROM profile_homework h
      LEFT JOIN profile_homework_expiry e ON e.profile_id=h.profile_id AND e.item_id=h.item_id AND e.recorded_at=json_extract(h.state,'$.lastCompletedAt');

