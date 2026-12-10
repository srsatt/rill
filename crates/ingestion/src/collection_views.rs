#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedDigestEntry {
    pub url: String,
    pub title: Option<String>,
    pub commentary: Option<String>,
    pub story_id: Option<String>,
    pub read: bool,
    pub favorite: bool,
    pub feedback: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedDigestView {
    pub id: String,
    pub title: Option<String>,
    pub source_name: String,
    pub published_at: Option<i64>,
    pub read: bool,
    pub entries: Vec<ImportedDigestEntry>,
}

impl IngestionService {
    pub fn list_imported_digests(
        &self,
        user_id: &str,
    ) -> Result<Vec<ImportedDigestView>, IngestionError> {
        let connection = self.pool.connection()?;
        let mut statement = connection.prepare(
            "SELECT cx.id,ri.title,si.name,coalesce(ri.published_at,ri.fetched_at), EXISTS(SELECT 1 FROM digest_read_state dr WHERE dr.user_id=?1 AND dr.digest_kind='source' AND dr.digest_id=cx.id) FROM collection_expansions cx
             JOIN raw_items ri ON ri.id=cx.parent_raw_item_id
             JOIN source_instances si ON si.id=ri.source_instance_id
             WHERE cx.status='expanded' AND coalesce(json_extract(ri.metadata_json,'$.singlePush'),0)!=1
             AND EXISTS (SELECT 1 FROM source_access sa WHERE sa.source_instance_id=si.id AND (sa.user_id IS NULL OR sa.user_id=?1))
             ORDER BY coalesce(ri.published_at,ri.fetched_at) DESC,cx.id")?;
        let mut digests = statement
            .query_map([user_id], |row| {
                Ok(ImportedDigestView {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    source_name: row.get(2)?,
                    published_at: row.get(3)?,
                    read: row.get(4)?,
                    entries: vec![],
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for digest in &mut digests {
            let mut entries = connection.prepare(
                "SELECT ce.target_url,ce.title_hint,ce.commentary,
                   (SELECT sm.story_id FROM document_curators dc JOIN story_memberships sm ON sm.document_id=dc.document_id
                    WHERE dc.collection_entry_id=ce.id AND dc.included=1 AND EXISTS
                      (SELECT 1 FROM document_access da WHERE da.document_id=dc.document_id AND (da.user_id IS NULL OR da.user_id=?2)) LIMIT 1)
                 FROM collection_entries ce WHERE ce.expansion_id=?1 ORDER BY ce.ordinal")?;
            digest.entries = entries
                .query_map(params![digest.id, user_id], |row| {
                    Ok(ImportedDigestEntry {
                        url: row.get(0)?,
                        title: row.get(1)?,
                        commentary: row.get(2)?,
                        story_id: row.get(3)?,
                        read: false,
                        favorite: false,
                        feedback: None,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for entry in &mut digest.entries {
                if let Some(story_id) = &entry.story_id {
                    (entry.read, entry.favorite, entry.feedback) = connection.query_row("SELECT read_at IS NOT NULL,favorite,explicit_feedback FROM user_story_state WHERE user_id=?1 AND story_id=?2", params![user_id, story_id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional()?.unwrap_or((false, false, None));
                }
            }
        }
        Ok(digests)
    }
}
