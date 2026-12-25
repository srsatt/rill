use crate::{IntelligenceError, IntelligenceService, unix_now};
use jiff::{Timestamp, tz::TimeZone};
use jiff_cron::Schedule;
use rill_model_api::{RankCandidate, RankRequest};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use uuid::Uuid;

type ScheduleRecord = (
    String,
    String,
    String,
    String,
    u32,
    i64,
    i64,
    String,
    bool,
    Option<String>,
);

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DigestJobPayload {
    pub schedule_id: String,
    pub revision: String,
    pub due_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DigestScheduleView {
    pub id: String,
    pub stream_slug: String,
    pub stream_name: String,
    pub source_id: Option<String>,
    pub cron: String,
    pub timezone: String,
    pub top_n: u32,
    pub enabled: bool,
    pub next_run_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DigestEditionItem {
    pub story_id: Option<String>,
    pub title: String,
    pub summary: String,
    pub url: Option<String>,
    pub score: f32,
    pub read: bool,
    pub favorite: bool,
    pub feedback: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DigestEditionView {
    pub id: String,
    pub stream_slug: String,
    pub stream_name: String,
    pub source_id: Option<String>,
    pub window_start: i64,
    pub window_end: i64,
    pub ranking_method: String,
    pub read: bool,
    pub items: Vec<DigestEditionItem>,
}

fn next_digest_time(cron: &str, timezone: &str, after: i64) -> Result<i64, IntelligenceError> {
    if cron.split_whitespace().count() != 5 || cron.len() > 128 || timezone.len() > 100 {
        return Err(IntelligenceError::Invalid(
            "schedule must have five cron fields".into(),
        ));
    }
    let schedule = Schedule::from_str(&format!("0 {cron}"))
        .map_err(|_| IntelligenceError::Invalid("invalid cron schedule".into()))?;
    let timezone = TimeZone::get(timezone)
        .map_err(|_| IntelligenceError::Invalid("invalid time zone".into()))?;
    let start = Timestamp::from_second(after)
        .map_err(|_| IntelligenceError::Invalid("invalid schedule time".into()))?
        .to_zoned(timezone);
    schedule
        .after(start)
        .next()
        .map(|value| value.timestamp().as_second())
        .ok_or_else(|| IntelligenceError::Invalid("schedule has no future run".into()))
}

fn queue_digest(
    transaction: &Transaction<'_>,
    payload: &DigestJobPayload,
) -> Result<(), IntelligenceError> {
    transaction.execute(
        "INSERT INTO jobs(id,kind,payload_json,status,available_at,idempotency_key) VALUES (?1,'GenerateDigest',?2,'queued',?3,?4) ON CONFLICT(idempotency_key) DO NOTHING",
        params![Uuid::new_v4().to_string(), serde_json::to_string(payload)?, payload.due_at,
            format!("GenerateDigest:{}:{}:{}", payload.schedule_id, payload.revision, payload.due_at)],
    )?;
    Ok(())
}

impl IntelligenceService {
    pub async fn suggest_digest_cron(
        &self,
        user_id: &str,
        description: &str,
        timezone: &str,
    ) -> Result<(String, i64), IntelligenceError> {
        let description = description.trim();
        if description.is_empty() || description.chars().count() > 500 {
            return Err(IntelligenceError::Invalid(
                "enter a schedule of at most 500 characters".into(),
            ));
        }
        next_digest_time("0 8 * * *", timezone, unix_now())?;
        if self.user_preferences(user_id)?.ai_free_mode
            || self.summary.identity().provider == "rill-local"
        {
            return Err(IntelligenceError::Invalid(
                "AI scheduling is unavailable; enter a cron schedule".into(),
            ));
        }
        let request = rill_model_api::SummaryRequest {
            title: "Convert a recurring schedule to cron".into(), source: None, author: None, canonical_url: None, language: None,
            text: description.into(),
            card_input: None,
            custom_instruction: Some("Return only one five-field cron expression for this recurring schedule. Do not include markdown, explanation, seconds, or a time zone. If ambiguous, return INVALID.".into()),
        };
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(20),
            self.summary.summarize(request),
        )
        .await
        .map_err(|_| {
            IntelligenceError::Invalid("AI scheduling timed out; enter a cron schedule".into())
        })??;
        let cron = result.text.trim();
        let next = next_digest_time(cron, timezone, unix_now())?;
        Ok((cron.to_owned(), next))
    }
    /// Finishing the headlines leaves every story's read state unchanged.
    pub fn set_digest_finished(
        &self,
        user_id: &str,
        kind: &str,
        digest_id: &str,
        finished: bool,
    ) -> Result<(), IntelligenceError> {
        let mut connection = self.pool.connection()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let visible = match kind {
            "topic" => "SELECT EXISTS(SELECT 1 FROM digest_editions de JOIN digest_schedules ds ON ds.id=de.schedule_id
                WHERE de.id=?1 AND de.user_id=?2 AND (ds.source_id IS NULL OR EXISTS(
                    SELECT 1 FROM source_access WHERE source_instance_id=ds.source_id AND user_id=?2)))",
            "source" => "SELECT EXISTS(SELECT 1 FROM imported_digest_parents WHERE id=?1 AND user_id=?2)",
            _ => return Err(IntelligenceError::NotFound),
        };
        if !tx.query_row(visible, params![digest_id, user_id], |row| {
            row.get::<_, bool>(0)
        })? {
            return Err(IntelligenceError::NotFound);
        }
        let sql = if finished {
            "INSERT INTO digest_read_state(user_id,digest_kind,digest_id) VALUES (?1,?2,?3) ON CONFLICT DO NOTHING"
        } else {
            "DELETE FROM digest_read_state WHERE user_id=?1 AND digest_kind=?2 AND digest_id=?3"
        };
        tx.execute(sql, params![user_id, kind, digest_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn mark_digest_read(
        &self,
        user_id: &str,
        kind: &str,
        digest_id: &str,
    ) -> Result<(), IntelligenceError> {
        let mut connection = self.pool.connection()?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let (access_sql, stories_sql) = match kind {
            "topic" => (
                "SELECT EXISTS(SELECT 1 FROM digest_editions WHERE id=?1 AND user_id=?2)",
                "SELECT di.story_id FROM digest_edition_items di WHERE di.edition_id=?1 AND di.story_id IS NOT NULL",
            ),
            "source" => (
                "SELECT EXISTS(SELECT 1 FROM collection_expansions cx JOIN raw_items ri ON ri.id=cx.parent_raw_item_id WHERE cx.id=?1 AND cx.status='expanded' AND coalesce(json_extract(ri.metadata_json,'$.singlePush'),0)!=1 AND EXISTS(SELECT 1 FROM source_access sa WHERE sa.source_instance_id=ri.source_instance_id AND (sa.user_id IS NULL OR sa.user_id=?2)))",
                "SELECT DISTINCT sm.story_id FROM collection_entries ce JOIN document_curators dc ON dc.collection_entry_id=ce.id AND dc.included=1 JOIN story_memberships sm ON sm.document_id=dc.document_id WHERE ce.expansion_id=?1",
            ),
            _ => return Err(IntelligenceError::NotFound),
        };
        if !transaction.query_row(access_sql, params![digest_id, user_id], |row| {
            row.get::<_, bool>(0)
        })? {
            return Err(IntelligenceError::NotFound);
        }
        let mut statement = transaction.prepare(stories_sql)?;
        let stories = statement
            .query_map([digest_id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(statement);
        let read_version: i64 = transaction.query_row(
            "UPDATE read_state_clock SET version=version+1 WHERE id=1 RETURNING version",
            [],
            |row| row.get(0),
        )?;
        for story_id in stories {
            transaction.execute("INSERT INTO user_story_state(user_id,story_id,read_at,read_version) SELECT ?1,?2,unixepoch(),?3 WHERE EXISTS(SELECT 1 FROM story_memberships sm JOIN document_access da ON da.document_id=sm.document_id WHERE sm.story_id=?2 AND (da.user_id IS NULL OR da.user_id=?1)) ON CONFLICT(user_id,story_id) DO UPDATE SET read_at=coalesce(user_story_state.read_at,excluded.read_at),read_version=excluded.read_version", params![user_id, story_id, read_version])?;
        }
        transaction.execute("INSERT INTO digest_read_state(user_id,digest_kind,digest_id,read_version) VALUES (?1,?2,?3,?4) ON CONFLICT(user_id,digest_kind,digest_id) DO UPDATE SET read_at=unixepoch(),read_version=excluded.read_version", params![user_id, kind, digest_id, read_version])?;
        transaction.execute(
            "DELETE FROM recommendation_runs WHERE user_id=?1",
            [user_id],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn save_digest_schedule(
        &self,
        user_id: &str,
        slug: &str,
        cron: &str,
        timezone: &str,
        top_n: u32,
    ) -> Result<DigestScheduleView, IntelligenceError> {
        if slug == "all" {
            return Err(IntelligenceError::Invalid("choose a topic stream".into()));
        }
        let stream = self.load_stream(user_id, slug)?;
        self.save_schedule(
            user_id,
            Some((stream.id, stream.slug, stream.name)),
            None,
            cron,
            timezone,
            top_n,
        )
    }

    pub fn save_source_digest_schedule(
        &self,
        user_id: &str,
        source_id: &str,
        cron: &str,
        timezone: &str,
        top_n: u32,
    ) -> Result<DigestScheduleView, IntelligenceError> {
        self.save_schedule(user_id, None, Some(source_id), cron, timezone, top_n)
    }

    fn save_schedule(
        &self,
        user_id: &str,
        stream: Option<(String, String, String)>,
        source_id: Option<&str>,
        cron: &str,
        timezone: &str,
        top_n: u32,
    ) -> Result<DigestScheduleView, IntelligenceError> {
        if top_n > 50 {
            return Err(IntelligenceError::Invalid(
                "digest limit must be between 0 and 50".into(),
            ));
        }
        let now = unix_now();
        let next = next_digest_time(cron, timezone, now)?;
        let id = Uuid::new_v4().to_string();
        let revision = Uuid::new_v4().to_string();
        let mut connection = self.pool.connection()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let (stream_id, stream_slug, stream_name) = match stream {
            Some((id, slug, name)) => (Some(id), slug, name),
            None => {
                let name = tx.query_row(
                    "SELECT si.name FROM source_instances si JOIN source_access sa ON sa.source_instance_id=si.id
                     WHERE si.id=?1 AND sa.user_id=?2", params![source_id, user_id], |row| row.get(0)
                ).optional()?.ok_or(IntelligenceError::NotFound)?;
                (None, "all".to_owned(), name)
            }
        };
        let id: String = tx.query_row(
            "INSERT INTO digest_schedules(id,user_id,stream_id,source_id,cron,timezone,top_n,window_start,next_run_at,revision,unlimited)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
             ON CONFLICT DO UPDATE SET cron=excluded.cron,timezone=excluded.timezone,
             top_n=excluded.top_n,unlimited=excluded.unlimited,
             window_start=CASE WHEN digest_schedules.enabled=0 THEN excluded.window_start ELSE digest_schedules.window_start END,
             enabled=1,next_run_at=excluded.next_run_at,wait_started_at=NULL,revision=excluded.revision
             RETURNING id",
            params![id,user_id,stream_id,source_id,cron,timezone,if top_n == 0 { 50 } else { top_n },now,next,revision,top_n == 0],
            |row| row.get(0),
        )?;
        queue_digest(
            &tx,
            &DigestJobPayload {
                schedule_id: id.clone(),
                revision,
                due_at: next,
            },
        )?;
        tx.commit()?;
        Ok(DigestScheduleView {
            id,
            stream_slug,
            stream_name,
            source_id: source_id.map(str::to_owned),
            cron: cron.into(),
            timezone: timezone.into(),
            top_n,
            enabled: true,
            next_run_at: next,
        })
    }

    pub fn list_digest_schedules(
        &self,
        user_id: &str,
    ) -> Result<Vec<DigestScheduleView>, IntelligenceError> {
        let connection = self.pool.connection()?;
        let mut statement = connection.prepare("SELECT ds.id,coalesce(s.slug,'all'),coalesce(s.name,si.name),ds.cron,ds.timezone,CASE WHEN ds.unlimited=1 THEN 0 ELSE ds.top_n END,ds.enabled,ds.next_run_at,ds.source_id FROM digest_schedules ds LEFT JOIN streams s ON s.id=ds.stream_id
            LEFT JOIN source_instances si ON si.id=ds.source_id
            WHERE (ds.source_id IS NULL OR EXISTS (SELECT 1 FROM source_access sa WHERE sa.user_id=ds.user_id AND sa.source_instance_id=ds.source_id)) AND ds.user_id=?1 ORDER BY s.sort_order,s.name")?;
        let rows = statement.query_map([user_id], |row| {
            Ok(DigestScheduleView {
                id: row.get(0)?,
                stream_slug: row.get(1)?,
                stream_name: row.get(2)?,
                cron: row.get(3)?,
                timezone: row.get(4)?,
                top_n: row.get(5)?,
                enabled: row.get(6)?,
                next_run_at: row.get(7)?,
                source_id: row.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn pause_digest_schedule(
        &self,
        user_id: &str,
        schedule_id: &str,
    ) -> Result<(), IntelligenceError> {
        let changed = self.pool.with_connection(|connection| {
            connection.execute(
                "UPDATE digest_schedules SET enabled=0,revision=?3 WHERE id=?1 AND user_id=?2",
                params![schedule_id, user_id, Uuid::new_v4().to_string()],
            )
        })?;
        if changed == 0 {
            return Err(IntelligenceError::NotFound);
        }
        Ok(())
    }

    pub fn list_digest_editions(
        &self,
        user_id: &str,
    ) -> Result<Vec<DigestEditionView>, IntelligenceError> {
        let connection = self.pool.connection()?;
        let mut statement = connection.prepare("SELECT de.id,coalesce(s.slug,'all'),coalesce(s.name,si.name),de.window_start,de.window_end,de.ranking_method, EXISTS(SELECT 1 FROM digest_read_state dr WHERE dr.user_id=?1 AND dr.digest_kind='topic' AND dr.digest_id=de.id),ds.source_id FROM digest_editions de JOIN digest_schedules ds ON ds.id=de.schedule_id LEFT JOIN streams s ON s.id=ds.stream_id
            LEFT JOIN source_instances si ON si.id=ds.source_id
            WHERE (ds.source_id IS NULL OR EXISTS (SELECT 1 FROM source_access sa WHERE sa.user_id=ds.user_id AND sa.source_instance_id=ds.source_id)) AND de.user_id=?1 ORDER BY de.window_end DESC,s.sort_order")?;
        let rows = statement.query_map([user_id], |row| {
            Ok(DigestEditionView {
                id: row.get(0)?,
                stream_slug: row.get(1)?,
                stream_name: row.get(2)?,
                window_start: row.get(3)?,
                window_end: row.get(4)?,
                ranking_method: row.get(5)?,
                read: row.get(6)?,
                source_id: row.get(7)?,
                items: vec![],
            })
        })?;
        let mut editions = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        for edition in &mut editions {
            let mut items = connection.prepare("SELECT di.story_id,di.title,di.summary,di.url,di.score,uss.read_at IS NOT NULL,coalesce(uss.favorite,0),uss.explicit_feedback FROM digest_edition_items di LEFT JOIN user_story_state uss ON uss.story_id=di.story_id AND uss.user_id=?2 WHERE di.edition_id=?1 ORDER BY di.position")?;
            edition.items = items
                .query_map(params![edition.id, user_id], |row| {
                    Ok(DigestEditionItem {
                        story_id: row.get(0)?,
                        title: row.get(1)?,
                        summary: row.get(2)?,
                        url: row.get(3)?,
                        score: row.get(4)?,
                        read: row.get(5)?,
                        favorite: row.get(6)?,
                        feedback: row.get(7)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
        }
        Ok(editions)
    }

    pub async fn generate_digest(
        &self,
        payload: &DigestJobPayload,
    ) -> Result<(), IntelligenceError> {
        let record: Option<ScheduleRecord> = self.pool.with_connection(|connection| connection.query_row(
            "SELECT ds.user_id,coalesce(s.slug,'all'),ds.cron,ds.timezone,CASE WHEN ds.unlimited=1 THEN 0 ELSE ds.top_n END,ds.window_start,ds.next_run_at,ds.revision,(u.disabled=0 AND (coalesce(s.enabled,0)=1 OR EXISTS (
             SELECT 1 FROM source_access sa WHERE sa.user_id=ds.user_id AND sa.source_instance_id=ds.source_id))),
             ds.source_id FROM digest_schedules ds LEFT JOIN streams s ON s.id=ds.stream_id JOIN users u ON u.id=ds.user_id WHERE ds.id=?1 AND ds.enabled=1", [&payload.schedule_id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?,row.get(5)?,row.get(6)?,row.get(7)?,row.get(8)?,row.get(9)?))).optional())?;
        let Some((user, slug, cron, timezone, top_n, start, due, revision, active, source_id)) =
            record
        else {
            return Ok(());
        };
        if due != payload.due_at || revision != payload.revision {
            return Ok(());
        }
        if !active {
            let next = next_digest_time(&cron, &timezone, due)?;
            let mut connection = self.pool.connection()?;
            let tx =
                connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let changed = tx.execute("UPDATE digest_schedules SET next_run_at=?4 WHERE id=?1 AND revision=?2 AND next_run_at=?3 AND enabled=1", params![payload.schedule_id,revision,due,next])?;
            if changed == 1 {
                queue_digest(
                    &tx,
                    &DigestJobPayload {
                        schedule_id: payload.schedule_id.clone(),
                        revision,
                        due_at: next,
                    },
                )?;
            }
            tx.commit()?;
            return Ok(());
        }
        let pending: bool = self.pool.with_connection(|connection| connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM jobs j JOIN story_memberships sm ON sm.document_id=json_extract(j.payload_json,'$.documentId') JOIN stories s ON s.id=sm.story_id WHERE j.kind IN ('GenerateSummary','GenerateEmbedding','ClusterStory') AND j.status IN ('queued','leased') AND s.created_at>=?2 AND s.created_at<?3 AND EXISTS (SELECT 1 FROM document_access da WHERE da.document_id=sm.document_id AND (da.user_id IS NULL OR da.user_id=?1)))",
            params![user,start,due], |row| row.get(0)))?;
        if pending {
            let now = unix_now();
            let mut connection = self.pool.connection()?;
            let tx =
                connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let changed = tx.execute("UPDATE digest_schedules SET wait_started_at=coalesce(wait_started_at,?4) WHERE id=?1 AND revision=?2 AND next_run_at=?3 AND enabled=1", params![payload.schedule_id,revision,due,now])?;
            if changed == 0 {
                tx.commit()?;
                return Ok(());
            }
            let started: i64 = tx.query_row(
                "SELECT wait_started_at FROM digest_schedules WHERE id=?1",
                [&payload.schedule_id],
                |row| row.get(0),
            )?;
            if now.saturating_sub(started) < 300 {
                let available = now.max(due).saturating_add(15);
                tx.execute("INSERT INTO jobs(id,kind,payload_json,status,available_at,idempotency_key) VALUES (?1,'GenerateDigest',?2,'queued',?3,?4) ON CONFLICT(idempotency_key) DO NOTHING", params![Uuid::new_v4().to_string(),serde_json::to_string(payload)?,available,format!("GenerateDigest:{}:{}:{}:wait:{}",payload.schedule_id,payload.revision,due,available / 15)])?;
                tx.commit()?;
                return Ok(());
            }
            tx.commit()?;
        }
        let mut stories = self.rank_stream_window(
            &user,
            &slug,
            if top_n == 0 || source_id.is_some() {
                usize::MAX
            } else {
                100
            },
            "digest",
            Some((start, due)),
            false,
        )?;
        if let Some(source_id) = &source_id {
            stories.retain(|story| story.source_ids.contains(source_id));
        }
        let mut method = "local";
        if !stories.is_empty()
            && !self.user_preferences(&user)?.ai_free_mode
            && let Some(provider) = &self.recommendation
            && provider.identity().provider != "rill-local"
        {
            let stream = self.load_stream(&user, &slug)?;
            let candidates = stories
                .iter()
                .take(50)
                .map(|story| RankCandidate {
                    story_id: story.story_id.clone(),
                    title: story.title.clone(),
                    summary: story.summary.clone(),
                    topics: story.topics.clone(),
                    publisher: story.publisher.clone(),
                    freshness: story.published_at.map_or(0.0, |time| {
                        1.0 / (1.0 + due.saturating_sub(time).max(0) as f32 / 259_200.0)
                    }),
                    coverage: story.coverage,
                    local_score: story.score,
                })
                .collect();
            let request = RankRequest {
                user_key: String::new(),
                stream_slug: slug.clone(),
                ranking_instruction: stream.ranking_instruction,
                candidates,
                result_count: if top_n == 0 {
                    50
                } else {
                    usize::try_from(top_n).unwrap_or(50)
                },
                ui_mode: "digest".into(),
            };
            if let Ok(Ok(response)) =
                tokio::time::timeout(std::time::Duration::from_secs(20), provider.rank(request))
                    .await
            {
                let mut valid = std::collections::HashMap::new();
                for (index, item) in response.ranked.iter().enumerate() {
                    if item.score.is_finite()
                        && (0.0..=1.0).contains(&item.score)
                        && stories
                            .iter()
                            .take(50)
                            .any(|story| story.story_id == item.story_id)
                    {
                        valid.entry(item.story_id.as_str()).or_insert(index);
                    }
                }
                if !valid.is_empty() {
                    stories.sort_by_key(|story| {
                        valid
                            .get(story.story_id.as_str())
                            .copied()
                            .unwrap_or(usize::MAX)
                    });
                    method = "model";
                }
            }
        }
        if top_n != 0 {
            stories.truncate(top_n as usize);
        }
        let method = if pending {
            format!("{method}_partial")
        } else {
            method.to_owned()
        };
        let next = next_digest_time(&cron, &timezone, due)?;
        let mut connection = self.pool.connection()?;
        let tx = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let valid: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM digest_schedules WHERE id=?1 AND revision=?2 AND next_run_at=?3 AND window_start=?4)", params![payload.schedule_id,revision,due,start], |row| row.get(0))?;
        if !valid {
            tx.commit()?;
            return Ok(());
        }
        if !stories.is_empty() {
            let edition = Uuid::new_v4().to_string();
            tx.execute("INSERT INTO digest_editions(id,schedule_id,user_id,window_start,window_end,ranking_method) VALUES (?1,?2,?3,?4,?5,?6)", params![edition,payload.schedule_id,user,start,due,method])?;
            for (position, story) in stories.iter().enumerate() {
                tx.execute("INSERT INTO digest_edition_items(edition_id,position,story_id,title,summary,url,score) VALUES (?1,?2,(SELECT id FROM stories WHERE id=?3),?4,?5,?6,?7)", params![edition,position as i64,story.story_id,story.title,story.summary,story.canonical_url,story.score])?;
            }
        }
        tx.execute(
            "UPDATE digest_schedules SET window_start=?2,next_run_at=?3,wait_started_at=NULL WHERE id=?1",
            params![payload.schedule_id, due, next],
        )?;
        queue_digest(
            &tx,
            &DigestJobPayload {
                schedule_id: payload.schedule_id.clone(),
                revision,
                due_at: next,
            },
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod schedule_tests {
    use super::*;

    #[test]
    fn schedule_uses_named_zone_across_spring_clock_change() {
        let before = chrono::DateTime::parse_from_rfc3339("2026-03-29T00:00:00Z")
            .unwrap()
            .timestamp();
        let after = next_digest_time("30 2 * * *", "Europe/Berlin", before).unwrap();
        let expected = chrono::DateTime::parse_from_rfc3339("2026-03-30T00:30:00Z")
            .unwrap()
            .timestamp();
        assert_eq!(after, expected);
    }
}
