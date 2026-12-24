#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedDigestEntry {
    pub url: Option<String>,
    pub title: Option<String>,
    pub commentary: Option<String>,
    pub summary: Option<String>,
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
            "SELECT p.id,p.title,p.name,p.published_at, EXISTS(
                SELECT 1 FROM digest_read_state dr WHERE dr.user_id=?1 AND dr.digest_kind='source' AND dr.digest_id=p.id
             ), p.story_id FROM imported_digest_parents p WHERE p.user_id=?1
             ORDER BY p.published_at DESC,p.id")?;
        let mut digests = statement
            .query_map([user_id], |row| {
                let title: Option<String> = row.get(1)?;
                Ok(ImportedDigestView {
                    id: row.get(0)?,
                    title: title.clone(),
                    source_name: row.get(2)?,
                    published_at: row.get(3)?,
                    read: row.get(4)?,
                    entries: row.get::<_, Option<String>>(5)?.map(|story_id| ImportedDigestEntry {
                        story_id: Some(story_id), title, url: None,
                        commentary: None, summary: None, read: false, favorite: false, feedback: None,
                    }).into_iter().collect(),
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
            digest.entries.extend(entries
                .query_map(params![digest.id, user_id], |row| {
                    Ok(ImportedDigestEntry {
                        url: row.get(0)?,
                        title: row.get(1)?,
                        commentary: row.get(2)?,
                        summary: None,
                        story_id: row.get(3)?,
                        read: false,
                        favorite: false,
                        feedback: None,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?);
            for entry in &mut digest.entries {
                if let Some(story_id) = &entry.story_id {
                    if entry.commentary.as_deref().is_none_or(str::is_empty) {
                        entry.summary = connection.query_row(
                            "SELECT p.summary_text FROM user_document_presentations p
                             JOIN story_memberships sm ON sm.document_id=p.document_id
                             JOIN documents d ON d.id=p.document_id AND d.exact_content_hash=p.input_checksum
                             JOIN user_product_state u ON u.user_id=p.user_id AND u.ai_free_mode=0
                             WHERE p.user_id=?1 AND sm.story_id=?2 AND p.included=1 AND p.topic_prompt<>''
                               AND EXISTS (SELECT 1 FROM document_access da WHERE da.document_id=d.id AND (da.user_id IS NULL OR da.user_id=?1))
                             ORDER BY d.id LIMIT 1", params![user_id, story_id], |row| row.get(0)).optional()?;
                    }
                    (entry.read, entry.favorite, entry.feedback) = connection.query_row("SELECT read_at IS NOT NULL,favorite,explicit_feedback FROM user_story_state WHERE user_id=?1 AND story_id=?2", params![user_id, story_id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional()?.unwrap_or((false, false, None));
                }
            }
        }
        Ok(digests)
    }
}
