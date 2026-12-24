ALTER TABLE source_instances ADD COLUMN delivery_mode TEXT NOT NULL DEFAULT 'auto'
    CHECK (delivery_mode IN ('auto', 'feed', 'digest'));

-- Delivery changes the edition list, never the underlying stories or their identity.
CREATE VIEW imported_digest_parents AS
SELECT cx.id, ri.id AS raw_id, ri.title, si.name, coalesce(ri.published_at,ri.fetched_at) AS published_at,
       sa.user_id, NULL AS story_id
FROM collection_expansions cx
JOIN raw_items ri ON ri.id=cx.parent_raw_item_id
JOIN source_instances si ON si.id=ri.source_instance_id
JOIN source_definitions sd ON sd.id=si.definition_id
JOIN source_access sa ON sa.source_instance_id=si.id
WHERE cx.status='expanded' AND sd.kind IN ('push','email')
  AND (si.delivery_mode='digest' OR (si.delivery_mode='auto' AND coalesce(json_extract(ri.metadata_json,'$.singlePush'),0)!=1))
UNION ALL
SELECT DISTINCT ri.id, ri.id, ri.title, si.name, coalesce(ri.published_at,ri.fetched_at), sa.user_id, sm.story_id
FROM source_instances si
JOIN source_access sa ON sa.source_instance_id=si.id
JOIN raw_items ri ON ri.source_instance_id=si.id AND ri.item_kind='email-newsletter'
JOIN document_curators dc ON dc.raw_item_id=ri.id AND dc.included=1 AND dc.collection_entry_id IS NULL
JOIN story_memberships sm ON sm.document_id=dc.document_id
WHERE si.delivery_mode='digest' AND ri.deleted_at IS NULL
  AND NOT EXISTS (SELECT 1 FROM collection_expansions cx WHERE cx.parent_raw_item_id=ri.id AND cx.status='expanded')
  AND EXISTS (SELECT 1 FROM document_access da WHERE da.document_id=dc.document_id AND (da.user_id IS NULL OR da.user_id=sa.user_id));
