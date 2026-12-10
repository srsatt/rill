-- Initial schema for new Rill databases.

CREATE TABLE users (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL COLLATE NOCASE UNIQUE,
    email TEXT COLLATE NOCASE UNIQUE,
    role TEXT NOT NULL CHECK (role IN ('admin', 'user')),
    disabled INTEGER NOT NULL DEFAULT 0 CHECK (disabled IN (0, 1)),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE password_credentials (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    password_hash TEXT NOT NULL,
    changed_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash BLOB NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    csrf_hash BLOB NOT NULL CHECK (length(csrf_hash) = 32),
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL,
    user_agent TEXT,
    ip_summary TEXT,
    revoked_at INTEGER,
    CHECK (expires_at > created_at)
) STRICT;

CREATE TABLE device_sessions (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash BLOB NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    csrf_hash BLOB NOT NULL CHECK (length(csrf_hash) = 32),
    label TEXT NOT NULL,
    scope TEXT NOT NULL DEFAULT 'reader' CHECK (scope = 'reader'),
    selected_stream_id TEXT,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL,
    user_agent TEXT,
    ip_summary TEXT,
    revoked_at INTEGER,
    CHECK (expires_at > created_at)
) STRICT;

CREATE TABLE pairing_codes (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    code_hash BLOB NOT NULL UNIQUE CHECK (length(code_hash) = 32),
    scope TEXT NOT NULL DEFAULT 'reader' CHECK (scope = 'reader'),
    label TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    attempts_remaining INTEGER NOT NULL CHECK (attempts_remaining >= 0),
    consumed_at INTEGER,
    CHECK (expires_at > created_at)
) STRICT;

CREATE TABLE security_rate_limits (
    key_hash BLOB NOT NULL CHECK (length(key_hash) = 32),
    purpose TEXT NOT NULL,
    window_started_at INTEGER NOT NULL,
    attempts INTEGER NOT NULL CHECK (attempts >= 0),
    PRIMARY KEY (key_hash, purpose)
) STRICT;

CREATE TABLE audit_events (
    id TEXT PRIMARY KEY,
    user_id TEXT REFERENCES users(id) ON DELETE SET NULL,
    actor_session_id TEXT,
    event_type TEXT NOT NULL,
    target_type TEXT,
    target_id TEXT,
    detail_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(detail_json)),
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE encrypted_secrets (
    id TEXT PRIMARY KEY,
    owner_user_id TEXT REFERENCES users(id) ON DELETE CASCADE,
    key_version INTEGER NOT NULL,
    nonce BLOB NOT NULL,
    ciphertext BLOB NOT NULL,
    purpose TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE source_definitions (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL UNIQUE,
    display_name TEXT NOT NULL,
    built_in INTEGER NOT NULL DEFAULT 1 CHECK (built_in IN (0, 1)),
    config_schema_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(config_schema_json)),
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE source_instances (
    id TEXT PRIMARY KEY,
    definition_id TEXT NOT NULL REFERENCES source_definitions(id),
    owner_user_id TEXT REFERENCES users(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    visibility TEXT NOT NULL CHECK (visibility IN ('public', 'private')),
    visibility_scope TEXT NOT NULL,
    config_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(config_json)),
    credential_secret_id TEXT REFERENCES encrypted_secrets(id) ON DELETE SET NULL,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    audience TEXT NOT NULL DEFAULT 'owner' CHECK (audience IN ('global', 'subscribers', 'owner')),
    processing_prompt TEXT NOT NULL DEFAULT '',
    summary_enabled INTEGER NOT NULL DEFAULT 1 CHECK (summary_enabled IN (0, 1))
) STRICT;

CREATE TABLE source_subscriptions (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    source_instance_id TEXT NOT NULL REFERENCES source_instances(id) ON DELETE CASCADE,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (user_id, source_instance_id)
) STRICT;

CREATE TABLE source_cursors (
    source_instance_id TEXT NOT NULL REFERENCES source_instances(id) ON DELETE CASCADE,
    cursor_kind TEXT NOT NULL,
    cursor_value TEXT NOT NULL,
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (source_instance_id, cursor_kind)
) STRICT;

CREATE TABLE source_health (
    source_instance_id TEXT PRIMARY KEY REFERENCES source_instances(id) ON DELETE CASCADE,
    last_attempt_at INTEGER,
    last_success_at INTEGER,
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    last_error_class TEXT,
    last_error_message TEXT,
    next_poll_at INTEGER
) STRICT;

CREATE TABLE raw_items (
    id TEXT PRIMARY KEY,
    source_instance_id TEXT NOT NULL REFERENCES source_instances(id) ON DELETE CASCADE,
    external_id TEXT NOT NULL,
    visibility_scope TEXT NOT NULL,
    item_kind TEXT NOT NULL,
    title TEXT,
    body_text TEXT,
    body_html TEXT,
    author TEXT,
    source_url TEXT,
    content_hash BLOB NOT NULL,
    published_at INTEGER,
    fetched_at INTEGER NOT NULL DEFAULT (unixepoch()),
    metadata_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(metadata_json)),
    edited_at INTEGER,
    deleted_at INTEGER,
    external_urls_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(external_urls_json)),
    media_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(media_json)),
    UNIQUE (source_instance_id, external_id)
) STRICT;

CREATE TABLE collection_expansions (
    id TEXT PRIMARY KEY,
    parent_raw_item_id TEXT NOT NULL REFERENCES raw_items(id) ON DELETE CASCADE,
    parser_kind TEXT NOT NULL,
    parser_version TEXT NOT NULL,
    confidence REAL NOT NULL CHECK (confidence >= 0 AND confidence <= 1),
    status TEXT NOT NULL CHECK (status IN ('detected', 'expanded', 'rejected', 'failed')),
    diagnostics_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(diagnostics_json)),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    parent_display_policy TEXT NOT NULL DEFAULT 'children_only' CHECK (parent_display_policy IN ('children_only', 'parent_and_children', 'parent_only')),
    UNIQUE (parent_raw_item_id, parser_kind, parser_version)
) STRICT;

CREATE TABLE collection_entries (
    id TEXT PRIMARY KEY,
    expansion_id TEXT NOT NULL REFERENCES collection_expansions(id) ON DELETE CASCADE,
    parent_raw_item_id TEXT NOT NULL REFERENCES raw_items(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    target_url TEXT NOT NULL,
    title_hint TEXT,
    summary_hint TEXT,
    author_hint TEXT,
    deterministic_key TEXT NOT NULL,
    derived_raw_item_id TEXT REFERENCES raw_items(id) ON DELETE SET NULL,
    commentary TEXT,
    extraction_method TEXT NOT NULL DEFAULT 'deterministic',
    confidence REAL NOT NULL DEFAULT 0.0 CHECK (confidence >= 0 AND confidence <= 1),
    UNIQUE (expansion_id, deterministic_key),
    UNIQUE (expansion_id, ordinal)
) STRICT;

CREATE TABLE documents (
    id TEXT PRIMARY KEY,
    visibility_scope TEXT NOT NULL,
    exact_content_hash BLOB NOT NULL,
    title TEXT NOT NULL,
    body_text TEXT NOT NULL,
    sanitized_html TEXT,
    author TEXT,
    publisher TEXT,
    canonical_url TEXT,
    language TEXT,
    published_at INTEGER,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE (visibility_scope, exact_content_hash)
) STRICT;

CREATE VIRTUAL TABLE documents_fts USING fts5(
    document_id UNINDEXED, title, body_text, author,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TABLE document_curators (
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    curator_kind TEXT NOT NULL,
    curator_id TEXT NOT NULL,
    source_instance_id TEXT REFERENCES source_instances(id) ON DELETE SET NULL,
    raw_item_id TEXT REFERENCES raw_items(id) ON DELETE SET NULL,
    collection_entry_id TEXT REFERENCES collection_entries(id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    included INTEGER NOT NULL DEFAULT 1 CHECK (included IN (0, 1)),
    PRIMARY KEY (document_id, curator_kind, curator_id)
) STRICT;

CREATE TABLE stories (
    id TEXT PRIMARY KEY,
    visibility_scope TEXT NOT NULL,
    cluster_version TEXT NOT NULL,
    anchor_document_id TEXT REFERENCES documents(id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE story_memberships (
    story_id TEXT NOT NULL REFERENCES stories(id) ON DELETE CASCADE,
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    similarity REAL,
    added_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (story_id, document_id)
) STRICT;

CREATE TABLE media (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    media_kind TEXT NOT NULL,
    url TEXT NOT NULL,
    mime_type TEXT,
    width INTEGER,
    height INTEGER,
    alt_text TEXT,
    ordinal INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE canonical_urls (
    normalized_url TEXT NOT NULL,
    visibility_scope TEXT NOT NULL,
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    original_url TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (normalized_url, visibility_scope)
) STRICT;

CREATE TABLE model_providers (
    id TEXT PRIMARY KEY,
    owner_user_id TEXT REFERENCES users(id) ON DELETE CASCADE,
    provider_kind TEXT NOT NULL,
    name TEXT NOT NULL,
    config_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(config_json)),
    credential_secret_id TEXT REFERENCES encrypted_secrets(id) ON DELETE SET NULL,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    slot TEXT,
    updated_at INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE embedding_records (
    id TEXT PRIMARY KEY,
    provider_id TEXT REFERENCES model_providers(id) ON DELETE SET NULL,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    model_version TEXT NOT NULL,
    dimension INTEGER NOT NULL CHECK (dimension > 0),
    input_checksum BLOB NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    vector_f32le BLOB NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    CHECK (length(vector_f32le) = dimension * 4),
    UNIQUE (provider, model, model_version, input_checksum, entity_type, entity_id)
) STRICT;

CREATE TABLE summaries (
    id TEXT PRIMARY KEY,
    entity_type TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    model_version TEXT NOT NULL,
    input_checksum BLOB NOT NULL,
    summary_text TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE (entity_type, entity_id, provider, model, model_version, input_checksum)
) STRICT;

CREATE TABLE recommendation_runs (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    stream_id TEXT,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    config_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(config_json)),
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE recommendation_scores (
    run_id TEXT NOT NULL REFERENCES recommendation_runs(id) ON DELETE CASCADE,
    story_id TEXT NOT NULL REFERENCES stories(id) ON DELETE CASCADE,
    document_id TEXT REFERENCES documents(id) ON DELETE SET NULL,
    score REAL NOT NULL,
    rank INTEGER NOT NULL,
    explanation_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(explanation_json)),
    PRIMARY KEY (run_id, story_id)
) STRICT;

CREATE TABLE feedback_events (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    story_id TEXT NOT NULL REFERENCES stories(id) ON DELETE CASCADE,
    document_id TEXT REFERENCES documents(id) ON DELETE SET NULL,
    feedback TEXT NOT NULL CHECK (feedback IN ('like', 'dislike', 'favorite', 'none')),
    source TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE user_story_state (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    story_id TEXT NOT NULL REFERENCES stories(id) ON DELETE CASCADE,
    selected_document_id TEXT REFERENCES documents(id) ON DELETE SET NULL,
    read_at INTEGER,
    hidden_at INTEGER,
    favorite INTEGER NOT NULL DEFAULT 0 CHECK (favorite IN (0, 1)),
    explicit_feedback TEXT CHECK (explicit_feedback IN ('like', 'dislike')),
    last_impression_at INTEGER,
    reader_progress REAL CHECK (reader_progress BETWEEN 0 AND 1),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    read_version INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (user_id, story_id)
) STRICT;

CREATE TABLE source_affinity_events (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    subject_kind TEXT NOT NULL CHECK (subject_kind IN ('source', 'curator', 'publisher')),
    subject_id TEXT NOT NULL,
    signal TEXT NOT NULL,
    weight REAL NOT NULL,
    story_id TEXT REFERENCES stories(id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE streams (
    id TEXT PRIMARY KEY,
    owner_user_id TEXT REFERENCES users(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    slug TEXT NOT NULL,
    definition_text TEXT,
    ranking_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(ranking_json)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    icon TEXT,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    filter_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(filter_json)),
    ranking_instruction TEXT,
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE (owner_user_id, slug)
) STRICT;

CREATE TABLE stream_rules (
    id TEXT PRIMARY KEY,
    stream_id TEXT NOT NULL REFERENCES streams(id) ON DELETE CASCADE,
    rule_kind TEXT NOT NULL,
    rule_json TEXT NOT NULL CHECK (json_valid(rule_json)),
    ordinal INTEGER NOT NULL,
    UNIQUE (stream_id, ordinal)
) STRICT;

CREATE TABLE user_stream_state (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    stream_id TEXT NOT NULL REFERENCES streams(id) ON DELETE CASCADE,
    last_opened_at INTEGER,
    cursor_json TEXT CHECK (cursor_json IS NULL OR json_valid(cursor_json)),
    color TEXT,
    PRIMARY KEY (user_id, stream_id)
) STRICT;

CREATE TABLE action_definitions (
    id TEXT PRIMARY KEY,
    owner_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    action_kind TEXT NOT NULL,
    config_json TEXT NOT NULL CHECK (json_valid(config_json)),
    credential_secret_id TEXT REFERENCES encrypted_secrets(id) ON DELETE SET NULL,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE action_triggers (
    id TEXT PRIMARY KEY,
    action_definition_id TEXT NOT NULL REFERENCES action_definitions(id) ON DELETE CASCADE,
    event_kind TEXT NOT NULL,
    filter_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(filter_json)),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1))
) STRICT;

CREATE TABLE action_executions (
    id TEXT PRIMARY KEY,
    action_definition_id TEXT NOT NULL REFERENCES action_definitions(id) ON DELETE CASCADE,
    trigger_id TEXT REFERENCES action_triggers(id) ON DELETE SET NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    event_id TEXT NOT NULL,
    idempotency_key TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    completed_at INTEGER
) STRICT;

CREATE TABLE action_attempts (
    id TEXT PRIMARY KEY,
    execution_id TEXT NOT NULL REFERENCES action_executions(id) ON DELETE CASCADE,
    attempt_number INTEGER NOT NULL,
    status TEXT NOT NULL,
    response_class TEXT,
    error_message TEXT,
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    UNIQUE (execution_id, attempt_number)
) STRICT;

CREATE TABLE jobs (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    payload_json TEXT NOT NULL CHECK (json_valid(payload_json)),
    visibility_scope TEXT,
    priority INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL CHECK (status IN ('queued', 'leased', 'succeeded', 'dead')),
    available_at INTEGER NOT NULL,
    lease_owner TEXT,
    lease_expires_at INTEGER,
    attempt_count INTEGER NOT NULL DEFAULT 0,
    max_attempts INTEGER NOT NULL DEFAULT 5 CHECK (max_attempts > 0),
    idempotency_key TEXT UNIQUE,
    last_error_class TEXT,
    last_error_message TEXT,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    completed_at INTEGER,
    CHECK ((status = 'leased') = (lease_owner IS NOT NULL AND lease_expires_at IS NOT NULL))
) STRICT;

CREATE TABLE job_attempts (
    id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    attempt_number INTEGER NOT NULL,
    worker_id TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    outcome TEXT,
    error_class TEXT,
    error_message TEXT,
    UNIQUE (job_id, attempt_number)
) STRICT;

CREATE TABLE plugin_installations (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    version TEXT NOT NULL,
    wasm_sha256 TEXT NOT NULL,
    manifest_json TEXT NOT NULL CHECK (json_valid(manifest_json)),
    enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    installed_at INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE (name, version)
) STRICT;

CREATE TABLE plugin_permissions (
    plugin_installation_id TEXT NOT NULL REFERENCES plugin_installations(id) ON DELETE CASCADE,
    capability TEXT NOT NULL,
    constraint_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(constraint_json)),
    granted_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (plugin_installation_id, capability)
) STRICT;

CREATE TABLE cluster_evidence (
    id TEXT PRIMARY KEY,
    story_id TEXT NOT NULL REFERENCES stories(id) ON DELETE CASCADE,
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    anchor_document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    model_version TEXT NOT NULL,
    similarity REAL NOT NULL,
    decision TEXT NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE manual_cluster_overrides (
    id TEXT PRIMARY KEY,
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    target_story_id TEXT REFERENCES stories(id) ON DELETE CASCADE,
    operation TEXT NOT NULL CHECK (operation IN ('merge', 'split')),
    actor_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE plugin_components (
    plugin_installation_id TEXT PRIMARY KEY REFERENCES plugin_installations(id) ON DELETE CASCADE,
    component_bytes BLOB NOT NULL CHECK (length(component_bytes) > 0)
) STRICT;

CREATE TABLE plugin_health (
    plugin_installation_id TEXT PRIMARY KEY REFERENCES plugin_installations(id) ON DELETE CASCADE,
    last_success_at INTEGER,
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    last_error_message TEXT,
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE collection_overrides (
    parent_raw_item_id TEXT PRIMARY KEY REFERENCES raw_items(id) ON DELETE CASCADE,
    detection_mode TEXT NOT NULL CHECK (detection_mode IN ('force_collection', 'force_single')),
    actor_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE public_telegram_channels (
    source_instance_id TEXT PRIMARY KEY REFERENCES source_instances(id) ON DELETE CASCADE,
    username TEXT NOT NULL COLLATE NOCASE UNIQUE,
    telegram_chat_id INTEGER UNIQUE,
    title TEXT,
    parser_version INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE telegram_bot_bindings (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    telegram_user_id INTEGER NOT NULL UNIQUE,
    private_chat_id INTEGER NOT NULL UNIQUE,
    telegram_username TEXT,
    display_name TEXT,
    bound_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE telegram_binding_challenges (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash BLOB NOT NULL UNIQUE,
    expires_at INTEGER NOT NULL,
    consumed_at INTEGER,
    attempts_remaining INTEGER NOT NULL DEFAULT 5 CHECK (attempts_remaining >= 0),
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE telegram_bot_update_claims (
    claim_key TEXT PRIMARY KEY,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE instance_settings (
    setting_key TEXT PRIMARY KEY,
    config_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(config_json)),
    credential_secret_id TEXT REFERENCES encrypted_secrets(id) ON DELETE SET NULL,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0),
    updated_by_user_id TEXT REFERENCES users(id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE telegram_bot_rate_limits (
    scope_key TEXT PRIMARY KEY,
    window_started_at INTEGER NOT NULL,
    message_count INTEGER NOT NULL CHECK (message_count > 0),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE document_topics (
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    topic TEXT NOT NULL COLLATE NOCASE,
    confidence REAL NOT NULL CHECK (confidence >= 0 AND confidence <= 1),
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    model_version TEXT NOT NULL,
    input_checksum BLOB NOT NULL,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY ( document_id, topic, provider, model, model_version, input_checksum )
) STRICT;

CREATE TABLE user_product_state (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    default_streams_seeded INTEGER NOT NULL DEFAULT 0 CHECK (default_streams_seeded IN (0, 1)),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    ai_free_mode INTEGER NOT NULL DEFAULT 0 CHECK (ai_free_mode IN (0, 1)),
    stream_membership_mode TEXT NOT NULL DEFAULT 'multiple' CHECK (stream_membership_mode IN ('multiple', 'exclusive')),
    font_family TEXT NOT NULL DEFAULT 'sans' CHECK (font_family IN ('sans', 'serif')),
    processing_prompt TEXT NOT NULL DEFAULT '',
    summary_language TEXT NOT NULL DEFAULT ''
) STRICT;

CREATE TABLE preference_models (
    user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    model_version INTEGER NOT NULL,
    feature_version INTEGER NOT NULL,
    embedding_provider TEXT NOT NULL,
    embedding_model TEXT NOT NULL,
    embedding_version TEXT NOT NULL,
    coefficients_json TEXT NOT NULL CHECK (json_valid(coefficients_json)),
    sample_count INTEGER NOT NULL CHECK (sample_count > 1),
    positive_count INTEGER NOT NULL CHECK (positive_count > 0),
    negative_count INTEGER NOT NULL CHECK (negative_count > 0),
    trained_event_count INTEGER NOT NULL CHECK (trained_event_count >= sample_count),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE document_links (
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    normalized_url TEXT NOT NULL,
    original_url TEXT NOT NULL,
    relation TEXT NOT NULL CHECK (length(relation) BETWEEN 1 AND 32),
    title TEXT,
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    PRIMARY KEY (document_id, normalized_url)
) STRICT;

CREATE TABLE user_document_presentations (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    input_checksum BLOB NOT NULL,
    included INTEGER NOT NULL CHECK (included IN (0, 1)),
    summary_text TEXT NOT NULL,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    model_version TEXT NOT NULL,
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (user_id, document_id)
) STRICT;

CREATE TABLE decision_audit (
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    context TEXT NOT NULL,
    input_checksum BLOB NOT NULL,
    policy_checksum BLOB NOT NULL,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    model_version TEXT NOT NULL,
    answers_json TEXT NOT NULL,
    input_tokens INTEGER NOT NULL CHECK (input_tokens >= 0),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (document_id, context, input_checksum, policy_checksum, provider, model, model_version)
) STRICT;

CREATE TABLE decision_failures (
    document_id TEXT NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    context TEXT NOT NULL,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    error_class TEXT NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 1 CHECK (attempts > 0),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (document_id, context, provider, model, error_class)
) STRICT;

CREATE TABLE push_source_tokens (
    source_instance_id TEXT PRIMARY KEY REFERENCES source_instances(id) ON DELETE CASCADE,
    token_hash BLOB NOT NULL CHECK (length(token_hash) = 32)
) STRICT;

CREATE TABLE push_digest_receipts (
    source_instance_id TEXT NOT NULL REFERENCES source_instances(id) ON DELETE CASCADE,
    digest_id TEXT NOT NULL,
    content_hash BLOB NOT NULL CHECK (length(content_hash) = 32),
    PRIMARY KEY (source_instance_id, digest_id)
) STRICT;

CREATE TABLE digest_schedules (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    stream_id TEXT NOT NULL REFERENCES streams(id) ON DELETE CASCADE,
    cron TEXT NOT NULL,
    timezone TEXT NOT NULL,
    top_n INTEGER NOT NULL CHECK (top_n BETWEEN 1 AND 50),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)),
    window_start INTEGER NOT NULL,
    next_run_at INTEGER NOT NULL,
    wait_started_at INTEGER,
    revision TEXT NOT NULL,
    unlimited INTEGER NOT NULL DEFAULT 0 CHECK (unlimited IN (0,1)),
    UNIQUE(user_id, stream_id)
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

CREATE TABLE hidden_shared_sources (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    source_instance_id TEXT NOT NULL REFERENCES source_instances(id) ON DELETE CASCADE,
    PRIMARY KEY (user_id, source_instance_id)
) STRICT;

CREATE TABLE digest_read_state (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    digest_kind TEXT NOT NULL CHECK (digest_kind IN ('topic', 'source')),
    digest_id TEXT NOT NULL,
    read_at INTEGER NOT NULL DEFAULT (unixepoch()),
    read_version INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (user_id, digest_kind, digest_id)
) STRICT;

CREATE TABLE read_state_clock (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    version INTEGER NOT NULL
) STRICT;

CREATE TABLE personal_api_tokens (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
    token_hash BLOB NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    scope TEXT NOT NULL CHECK (scope IN ('read', 'setup')),
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL CHECK (expires_at > created_at),
    revoked_at INTEGER
) STRICT;

CREATE INDEX sessions_user_active ON sessions(user_id, expires_at) WHERE revoked_at IS NULL;

CREATE INDEX device_sessions_user_active ON device_sessions(user_id, expires_at) WHERE revoked_at IS NULL;

CREATE INDEX pairing_codes_active ON pairing_codes(expires_at) WHERE consumed_at IS NULL;

CREATE INDEX audit_events_user_time ON audit_events(user_id, created_at DESC);

CREATE INDEX source_instances_owner ON source_instances(owner_user_id);

CREATE INDEX raw_items_visibility_time ON raw_items(visibility_scope, published_at DESC);

CREATE INDEX documents_visibility_time ON documents(visibility_scope, published_at DESC);

CREATE INDEX document_curators_curator ON document_curators(curator_kind, curator_id);

CREATE INDEX feedback_events_user_story ON feedback_events(user_id, story_id, created_at DESC);

CREATE INDEX source_affinity_user_subject ON source_affinity_events(user_id, subject_kind, subject_id);

CREATE INDEX jobs_claim ON jobs(status, available_at, priority DESC, created_at);

CREATE INDEX cluster_evidence_document ON cluster_evidence(document_id, created_at DESC);

CREATE INDEX source_instances_audience ON source_instances(audience, enabled);

CREATE INDEX source_subscriptions_source_enabled
ON source_subscriptions(source_instance_id, enabled, user_id);

CREATE INDEX telegram_binding_challenges_active
ON telegram_binding_challenges(expires_at) WHERE consumed_at IS NULL;

CREATE UNIQUE INDEX model_providers_global_slot
ON model_providers(slot) WHERE owner_user_id IS NULL AND slot IS NOT NULL;

CREATE INDEX telegram_bot_update_claims_created_at
ON telegram_bot_update_claims(created_at);

CREATE INDEX telegram_bot_rate_limits_updated_at
ON telegram_bot_rate_limits(updated_at);

CREATE INDEX document_topics_topic
ON document_topics(topic COLLATE NOCASE, confidence DESC);

CREATE INDEX document_topics_document
ON document_topics(document_id, created_at DESC);

CREATE INDEX user_document_presentations_document
ON user_document_presentations(document_id, user_id);

CREATE INDEX embedding_records_entity_latest
ON embedding_records(
  entity_type,
  entity_id,
  provider,
  model,
  model_version,
  created_at DESC
);

CREATE INDEX personal_api_tokens_owner ON personal_api_tokens(user_id, created_at DESC);

CREATE VIEW story_topics AS
SELECT sm.story_id, dt.topic, max(dt.confidence) AS confidence
FROM story_memberships sm
JOIN document_topics dt ON dt.document_id=sm.document_id
JOIN documents d ON d.id=dt.document_id AND d.exact_content_hash=dt.input_checksum
GROUP BY sm.story_id, dt.topic;

CREATE VIEW source_access AS
SELECT si.id AS source_instance_id, u.id AS user_id
FROM source_instances si CROSS JOIN users u
WHERE si.audience='global' AND si.enabled=1 AND NOT EXISTS (
    SELECT 1 FROM hidden_shared_sources h WHERE h.user_id=u.id AND h.source_instance_id=si.id
)
UNION
SELECT id, owner_user_id FROM source_instances
WHERE audience='owner' AND enabled=1 AND owner_user_id IS NOT NULL
UNION
SELECT si.id, ss.user_id FROM source_instances si
JOIN source_subscriptions ss ON ss.source_instance_id=si.id
WHERE si.audience='subscribers' AND si.enabled=1 AND ss.enabled=1;

CREATE VIEW document_access AS
SELECT DISTINCT dc.document_id, sa.user_id
FROM document_curators dc JOIN source_access sa ON sa.source_instance_id=dc.source_instance_id
WHERE dc.included=1
UNION
SELECT d.id, NULL FROM documents d WHERE d.visibility_scope='public'
AND (NOT EXISTS (SELECT 1 FROM document_curators dc WHERE dc.document_id=d.id)
OR EXISTS (SELECT 1 FROM document_curators dc WHERE dc.document_id=d.id AND dc.source_instance_id IS NULL AND dc.included=1))
UNION
SELECT d.id, substr(d.visibility_scope,6) FROM documents d WHERE d.visibility_scope LIKE 'user:%'
AND (NOT EXISTS (SELECT 1 FROM document_curators dc WHERE dc.document_id=d.id)
OR EXISTS (SELECT 1 FROM document_curators dc WHERE dc.document_id=d.id AND dc.source_instance_id IS NULL AND dc.included=1));

CREATE TRIGGER documents_fts_insert AFTER INSERT ON documents BEGIN
    INSERT INTO documents_fts(document_id, title, body_text, author)
    VALUES (new.id, new.title, new.body_text, coalesce(new.author, ''));
END;

CREATE TRIGGER documents_fts_update AFTER UPDATE OF title, body_text, author ON documents BEGIN
    DELETE FROM documents_fts WHERE document_id = old.id;
    INSERT INTO documents_fts(document_id, title, body_text, author)
    VALUES (new.id, new.title, new.body_text, coalesce(new.author, ''));
END;

CREATE TRIGGER documents_fts_delete AFTER DELETE ON documents BEGIN
    DELETE FROM documents_fts WHERE document_id = old.id;
END;

CREATE TRIGGER source_instances_delete_content_guard
BEFORE DELETE ON source_instances BEGIN
  DELETE FROM documents
  WHERE id IN (
    SELECT dc.document_id FROM document_curators dc
    WHERE dc.source_instance_id=old.id
      AND NOT EXISTS (
        SELECT 1 FROM document_curators remaining
        WHERE remaining.document_id=dc.document_id
          AND (remaining.source_instance_id IS NULL
            OR remaining.source_instance_id!=old.id)
      )
  );
  DELETE FROM document_curators WHERE source_instance_id=old.id;
  DELETE FROM stories
  WHERE NOT EXISTS (
    SELECT 1 FROM story_memberships sm WHERE sm.story_id=stories.id
  );
END;

INSERT INTO source_definitions (id, kind, display_name, built_in)
VALUES ('builtin:telegram', 'telegram', 'Telegram public channel', 1);

INSERT INTO read_state_clock (id, version)
VALUES (1, 1);
