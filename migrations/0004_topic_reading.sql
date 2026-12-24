ALTER TABLE streams ADD COLUMN summary_prompt TEXT NOT NULL DEFAULT '';
CREATE TABLE source_image_permissions (
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES source_instances(id) ON DELETE CASCADE,
    PRIMARY KEY (user_id,source_id)
) STRICT;
ALTER TABLE user_document_presentations ADD COLUMN topic_prompt TEXT NOT NULL DEFAULT '';
UPDATE user_product_state SET stream_membership_mode='exclusive';
