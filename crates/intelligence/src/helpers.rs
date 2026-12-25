#[derive(Debug, Clone)]
pub(crate) struct StoredDocument {
    id: String,
    visibility_scope: String,
    title: String,
    body_text: String,
    author: Option<String>,
    publisher: Option<String>,
    canonical_url: Option<String>,
    language: Option<String>,
    published_at: Option<i64>,
    input_checksum: Vec<u8>,
    has_image: bool,
}

type SummarySetting = (String, bool, Option<String>);

impl StoredDocument {
    fn card_input(&self, settings: &[SummarySetting]) -> rill_model_api::CardInput {
        let mut kinds: Vec<String> = rill_model_api::CARD_KINDS.into_iter().map(String::from).collect();
        // A shared document has a single presentation, so every enabled source must allow it.
        for (_, enabled, types) in settings {
            if *enabled && let Some(types) = types {
                let allowed = serde_json::from_str::<Vec<String>>(types).unwrap_or_default();
                kinds.retain(|kind| allowed.contains(kind));
            }
        }
        rill_model_api::CardInput { has_image: self.has_image, kinds }
    }

    fn card_json(&self, presentation: Option<serde_json::Value>, input: &rill_model_api::CardInput) -> Option<String> {
        let value = presentation.filter(|value| input.allows(value))?;
        let card = &value["card"];
        if let Some(sentences) = card["sentences"].as_array() {
            let mut rest = self.body_text.as_str();
            for sentence in sentences {
                rest = rest.split_once(sentence["original"].as_str()?)?.1;
            }
        }
        Some(value.to_string())
    }
}

fn document_matches_current(connection: &rusqlite::Connection, document: &StoredDocument) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM documents WHERE id=?1 AND title=?2 AND body_text=?3)",
        params![&document.id, &document.title, &document.body_text],
        |row| row.get(0),
    )
}

fn document_source_prompts(connection: &rusqlite::Connection, document_id: &str) -> rusqlite::Result<Vec<(String, String)>> {
    let mut statement = connection.prepare(
        "SELECT DISTINCT coalesce(dc.source_instance_id, ''), coalesce(si.processing_prompt, '')
         FROM document_curators dc LEFT JOIN source_instances si ON si.id=dc.source_instance_id
         WHERE dc.document_id=?1 ORDER BY dc.source_instance_id",
    )?;
    let rows = statement.query_map([document_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
    rows.collect()
}

fn document_summary_settings(connection: &rusqlite::Connection, document_id: &str) -> rusqlite::Result<Vec<SummarySetting>> {
    let mut statement = connection.prepare(
        "SELECT DISTINCT coalesce(dc.source_instance_id, ''), coalesce(si.summary_enabled, 1), si.card_types
         FROM document_curators dc LEFT JOIN source_instances si ON si.id=dc.source_instance_id
         WHERE dc.document_id=?1 ORDER BY dc.source_instance_id",
    )?;
    statement.query_map([document_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?.collect()
}

fn document_user_prompts(connection: &rusqlite::Connection, document_id: &str) -> rusqlite::Result<Vec<(String, String, String, String)>> {
    let mut statement = connection.prepare(
        "SELECT ups.user_id, ups.processing_prompt, ups.summary_language,
            (SELECT json_group_array(json_array(id, filter_json, summary_prompt, sort_order) ORDER BY sort_order, name)
             FROM streams WHERE owner_user_id=ups.user_id AND enabled=1)
         FROM user_product_state ups
         WHERE ups.ai_free_mode=0 AND (trim(ups.processing_prompt) != '' OR trim(ups.summary_language) != ''
           OR EXISTS (SELECT 1 FROM streams WHERE owner_user_id=ups.user_id AND enabled=1 AND summary_prompt<>'')
         ) AND EXISTS (
           SELECT 1 FROM document_access da WHERE da.document_id=?1
             AND (da.user_id IS NULL OR da.user_id=ups.user_id)
         ) ORDER BY ups.user_id",
    )?;
    let rows = statement.query_map([document_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))?;
    rows.collect()
}

fn insert_affinity(
    transaction: &rusqlite::Transaction<'_>,
    user_id: &str,
    subject_kind: &str,
    subject_id: &str,
    signal: &str,
    weight: f64,
    story_id: &str,
) -> rusqlite::Result<()> {
    transaction.execute(
        "INSERT INTO source_affinity_events(id, user_id, subject_kind, subject_id, signal,
         weight, story_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            Uuid::new_v4().to_string(),
            user_id,
            subject_kind,
            subject_id,
            signal,
            weight,
            story_id
        ],
    )?;
    Ok(())
}

pub(crate) fn encode_vector(vector: &[f32]) -> Vec<u8> {
    vector
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

pub(crate) fn decode_vector(bytes: &[u8]) -> Option<Vec<f32>> {
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut vector = Vec::with_capacity(bytes.len() / 4);
    for chunk in bytes.chunks_exact(4) {
        vector.push(f32::from_le_bytes(chunk.try_into().ok()?));
    }
    Some(vector)
}

pub(crate) fn cosine(left: &[f32], right: &[f32]) -> Option<f32> {
    if left.len() != right.len() || left.is_empty() {
        return None;
    }
    let dot = left.iter().zip(right).map(|(a, b)| a * b).sum::<f32>();
    let left_norm = left.iter().map(|value| value * value).sum::<f32>().sqrt();
    let right_norm = right.iter().map(|value| value * value).sum::<f32>().sqrt();
    (left_norm > 0.0 && right_norm > 0.0).then_some(dot / (left_norm * right_norm))
}

fn bounded_text(text: &str, maximum_chars: usize) -> String {
    text.chars().take(maximum_chars).collect()
}

pub(crate) fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_secs()).ok())
        .unwrap_or(0)
}
