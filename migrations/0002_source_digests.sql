ALTER TABLE digest_schedules RENAME TO old_digest_schedules;
ALTER TABLE digest_editions RENAME TO old_digest_editions;
ALTER TABLE digest_edition_items RENAME TO old_digest_edition_items;

CREATE TABLE digest_schedules (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    stream_id TEXT REFERENCES streams(id) ON DELETE CASCADE,
    cron TEXT NOT NULL,
    timezone TEXT NOT NULL,
    top_n INTEGER NOT NULL CHECK (top_n BETWEEN 1 AND 50),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
    window_start INTEGER NOT NULL,
    next_run_at INTEGER NOT NULL,
    wait_started_at INTEGER,
    revision TEXT NOT NULL,
    unlimited INTEGER NOT NULL DEFAULT 0 CHECK (unlimited IN (0,1)),
    source_id TEXT REFERENCES source_instances(id) ON DELETE CASCADE,
    CHECK ((stream_id IS NULL) != (source_id IS NULL)),
    UNIQUE(user_id, stream_id),
    UNIQUE(user_id, source_id)
) STRICT;

CREATE TABLE digest_editions (
    id TEXT PRIMARY KEY,
    schedule_id TEXT NOT NULL REFERENCES digest_schedules(id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    window_start INTEGER NOT NULL,
    window_end INTEGER NOT NULL,
    ranking_method TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE(schedule_id, window_end)
) STRICT;

CREATE TABLE digest_edition_items (
    edition_id TEXT NOT NULL REFERENCES digest_editions(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    story_id TEXT REFERENCES stories(id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    summary TEXT NOT NULL,
    url TEXT,
    score REAL NOT NULL,
    PRIMARY KEY (edition_id, position)
) STRICT;

INSERT INTO digest_schedules SELECT *, NULL FROM old_digest_schedules;
INSERT INTO digest_editions SELECT * FROM old_digest_editions;
INSERT INTO digest_edition_items SELECT * FROM old_digest_edition_items;

DROP TABLE old_digest_edition_items;
DROP TABLE old_digest_editions;
DROP TABLE old_digest_schedules;
