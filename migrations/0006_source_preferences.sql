CREATE TABLE email_connections (
    id TEXT PRIMARY KEY,
    owner_user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    host TEXT NOT NULL,
    port INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
    username TEXT NOT NULL,
    password_secret_id TEXT NOT NULL REFERENCES encrypted_secrets(id) ON DELETE CASCADE
) STRICT;

INSERT INTO email_connections(id,owner_user_id,host,port,username,password_secret_id)
SELECT si.id,si.owner_user_id,si.config_json->>'$.host',coalesce(si.config_json->>'$.port',993),
       si.config_json->>'$.username',es.id
FROM source_instances si JOIN source_definitions sd ON sd.id=si.definition_id
JOIN encrypted_secrets es ON es.id=json_extract(si.config_json,'$.passwordSecretId')
    AND es.owner_user_id=si.owner_user_id AND es.purpose='email-password'
WHERE sd.kind='email';

UPDATE source_instances SET config_json=json_set(
    json_remove(config_json,'$.host','$.port','$.username','$.passwordSecretId'),
    '$.connectionId',id), credential_secret_id=NULL
WHERE id IN (SELECT id FROM email_connections);

ALTER TABLE source_instances ADD COLUMN card_types TEXT NOT NULL
    DEFAULT '["entity","text","markdown","bilingual","image"]'
    CHECK (json_valid(card_types) AND json_array_length(card_types) BETWEEN 1 AND 5);
