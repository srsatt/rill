impl IntelligenceService {
    pub fn ensure_default_streams(&self, user_id: &str) -> Result<String, IntelligenceError> {
        let defaults = [
            (
                "All",
                "all",
                0,
                "Every visible story, without subject filtering.",
                serde_json::json!({}),
                "Show newest stories first.",
            ),
            (
                "Technology",
                "technology",
                1,
                "Software, programming, security, infrastructure, devices, and the technology industry.",
                serde_json::json!({"includeTopics":["technology","software","programming","security","databases","rust","javascript","hardware"]}),
                "Prefer concrete engineering detail, useful tools, and measured results.",
            ),
            (
                "AI",
                "ai",
                2,
                "Artificial intelligence research, models, products, agents, and their social impact.",
                serde_json::json!({"includeTopics":["ai","artificial intelligence","machine learning","generative ai","llm","agents"]}),
                "Prefer substantive releases, research, evaluations, and practical implementation details over hype.",
            ),
            (
                "World",
                "world",
                3,
                "International affairs, politics, economics, cities, and major events around the world.",
                serde_json::json!({"includeTopics":["world","politics","international","economics","europe","germany","ukraine"]}),
                "Prefer consequential reporting and diverse geographic coverage.",
            ),
            (
                "Science",
                "science",
                4,
                "Science, health, climate, space, and peer-reviewed research.",
                serde_json::json!({"includeTopics":["science","research","health","climate","space","biology","physics"]}),
                "Prefer primary research, careful evidence, and clear explanations.",
            ),
        ];
        let mut pending_embeddings = Vec::new();
        let mut connection = self.pool.connection()?;
        let transaction = connection.transaction()?;
        let seeded: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM user_product_state
             WHERE user_id=?1 AND default_streams_seeded=1)",
            [user_id],
            |row| row.get(0),
        )?;
        if !seeded {
            for (name, slug, position, description, filter, ranking) in defaults {
                let id = Uuid::new_v4().to_string();
                let changed = transaction.execute(
                    "INSERT INTO streams(id, owner_user_id, name, slug, definition_text,
                     ranking_instruction, sort_order, filter_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                     ON CONFLICT(owner_user_id, slug) DO NOTHING",
                    params![
                        id,
                        user_id,
                        name,
                        slug,
                        description,
                        ranking,
                        position,
                        filter.to_string()
                    ],
                )?;
                if changed == 1 {
                    pending_embeddings.push((id, description));
                }
            }
            transaction.execute(
                "INSERT INTO user_product_state(user_id, default_streams_seeded, stream_membership_mode)
                 VALUES (?1, 1, 'exclusive') ON CONFLICT(user_id) DO UPDATE SET
                 default_streams_seeded=1, updated_at=unixepoch()",
                [user_id],
            )?;
        }
        let all = transaction.query_row(
            "SELECT id FROM streams WHERE owner_user_id = ?1 AND slug = 'all'",
            [user_id],
            |row| row.get(0),
        )?;
        transaction.commit()?;
        drop(connection);
        for (stream_id, description) in pending_embeddings {
            if let Err(error) = self.enqueue_stream_embedding(&stream_id, description) {
                warn!(error = %error, %stream_id, "default stream embedding could not be queued");
            }
        }
        Ok(all)
    }

    pub async fn create_stream(
        &self,
        user_id: &str,
        input: &CreateStreamInput,
    ) -> Result<StreamView, IntelligenceError> {
        let CreateStreamInput {
            name,
            slug,
            icon,
            filter,
            semantic_description,
            ranking_instruction,
            summary_prompt,
        } = input;
        validate_topic_prompt(summary_prompt.as_deref())?;
        validate_stream(name, slug)?;
        let id = Uuid::new_v4().to_string();
        let position: i32 = self.pool.with_connection(|connection| {
            connection.query_row(
                "SELECT coalesce(max(sort_order), -1) + 1 FROM streams WHERE owner_user_id = ?1",
                [user_id],
                |row| row.get(0),
            )
        })?;
        self.pool.with_connection(|connection| {
            connection.execute(
                "INSERT INTO streams(id, owner_user_id, name, slug, definition_text, sort_order,
                 icon, filter_json, ranking_instruction, summary_prompt) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    id,
                    user_id,
                    name.trim(),
                    slug,
                    semantic_description.as_deref(),
                    position,
                    icon.as_deref(),
                    serde_json::to_string(filter).map_err(|error| {
                        rusqlite::Error::ToSqlConversionFailure(Box::new(error))
                    })?,
                    ranking_instruction.as_deref(), summary_prompt.as_deref().unwrap_or("").trim()
                ],
            )
        })?;
        if let Some(description) = semantic_description
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            && let Err(error) = self.enqueue_stream_embedding(&id, description)
        {
            warn!(error = %error, stream_id = %id, "semantic stream embedding could not be queued");
        }
        self.refresh_topic_prompts(user_id)?;
        Ok(StreamView {
            id,
            name: name.trim().to_owned(),
            slug: slug.to_owned(),
            icon: icon.clone(),
            position,
            semantic_description: semantic_description.clone(),
            ranking_instruction: ranking_instruction.clone(),
            summary_prompt: summary_prompt.clone(),
            filter: filter.clone(),
        })
    }

    pub fn list_streams(&self, user_id: &str) -> Result<Vec<StreamView>, IntelligenceError> {
        self.ensure_default_streams(user_id)?;
        let connection = self.pool.connection()?;
        let mut statement = connection.prepare(
            "SELECT id, name, slug, icon, sort_order, definition_text, ranking_instruction,
             filter_json, nullif(summary_prompt, '') FROM streams WHERE owner_user_id = ?1 AND enabled = 1
             ORDER BY CASE WHEN slug='all' THEN 0 ELSE 1 END, sort_order, name COLLATE NOCASE",
        )?;
        let rows = statement.query_map([user_id], |row| {
            let filter_json: String = row.get(7)?;
            let filter = serde_json::from_str(&filter_json).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    filter_json.len(),
                    rusqlite::types::Type::Text,
                    Box::new(error),
                )
            })?;
            Ok(StreamView {
                id: row.get(0)?,
                name: row.get(1)?,
                slug: row.get(2)?,
                icon: row.get(3)?,
                position: row.get(4)?,
                semantic_description: row.get(5)?,
                ranking_instruction: row.get(6)?,
                summary_prompt: row.get(8)?,
                filter,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn user_preferences(
        &self,
        user_id: &str,
    ) -> Result<UserPreferences, IntelligenceError> {
        self.ensure_default_streams(user_id)?;
        self.pool.with_connection(|connection| {
            connection.query_row(
                "SELECT ai_free_mode, stream_membership_mode, font_family, processing_prompt, summary_language FROM user_product_state
                 WHERE user_id=?1",
                [user_id],
                |row| {
                    Ok(UserPreferences {
                        ai_free_mode: row.get::<_, i64>(0)? != 0,
                        stream_membership_mode: "exclusive".into(),
                        font_family: row.get(2)?,
                        processing_prompt: row.get(3)?,
                        summary_language: row.get(4)?,
                    })
                },
            )
        }).map_err(Into::into)
    }

    pub fn update_user_preferences(
        &self,
        user_id: &str,
        preferences: &UserPreferences,
    ) -> Result<UserPreferences, IntelligenceError> {
        if !matches!(preferences.stream_membership_mode.as_str(), "multiple" | "exclusive") {
            return Err(IntelligenceError::Invalid(
                "stream membership mode must be multiple or exclusive".into(),
            ));
        }
        if !matches!(preferences.font_family.as_str(), "sans" | "serif") {
            return Err(IntelligenceError::Invalid(
                "font family must be sans or serif".into(),
            ));
        }
        let processing_prompt = preferences.processing_prompt.trim();
        let summary_language = preferences.summary_language.trim();
        if summary_language.chars().count() > 80 || summary_language.chars().any(char::is_control) {
            return Err(IntelligenceError::Invalid("summary language is invalid".into()));
        }
        if processing_prompt.chars().count() > 4_000 {
            return Err(IntelligenceError::Invalid(
                "article processing instructions are too long".into(),
            ));
        }
        self.ensure_default_streams(user_id)?;
        let (changed_prompt, documents) = self.pool.with_connection(|connection| {
            let transaction = connection.unchecked_transaction()?;
            let previous: (String, String) = transaction.query_row(
                "SELECT processing_prompt, summary_language FROM user_product_state WHERE user_id=?1",
                [user_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let changed_prompt = previous.0 != processing_prompt || previous.1 != summary_language;
            transaction.execute(
                "UPDATE user_product_state SET ai_free_mode=?2, stream_membership_mode=?3,
                 font_family=?4, processing_prompt=?5, summary_language=?6,
                 updated_at=unixepoch() WHERE user_id=?1",
                params![
                    user_id,
                    preferences.ai_free_mode,
                    "exclusive",
                    preferences.font_family,
                    processing_prompt,
                    summary_language
                ],
            )?;
            if changed_prompt {
                transaction.execute(
                    "DELETE FROM user_document_presentations WHERE user_id=?1",
                    [user_id],
                )?;
            }
            let documents = if changed_prompt && (!processing_prompt.is_empty() || !summary_language.is_empty()
                || transaction.query_row("SELECT EXISTS(SELECT 1 FROM streams WHERE owner_user_id=?1 AND enabled=1 AND summary_prompt<>'')", [user_id], |row| row.get::<_, bool>(0))?) {
                let mut statement = transaction.prepare(
                    "SELECT DISTINCT document_id FROM document_access
                     WHERE user_id IS NULL OR user_id=?1",
                )?;
                statement
                    .query_map([user_id], |row| row.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            } else {
                Vec::new()
            };
            transaction.execute("DELETE FROM recommendation_runs WHERE user_id=?1", [user_id])?;
            transaction.commit()?;
            Ok::<_, rusqlite::Error>((changed_prompt, documents))
        })?;
        if changed_prompt {
            let update_id = Uuid::new_v4();
            for document_id in documents {
                self.jobs.enqueue(
                    JobKind::GenerateSummary,
                    &serde_json::to_value(crate::DocumentJobPayload {
                        document_id: document_id.clone(),
                    })?,
                    EnqueueOptions {
                        priority: -10,
                        idempotency_key: Some(format!(
                            "GenerateSummary:{document_id}:user-prompt:{update_id}"
                        )),
                        ..Default::default()
                    },
                )?;
            }
        }
        self.user_preferences(user_id)
    }

    pub async fn rank_stream(
        &self,
        user_id: &str,
        slug: &str,
        limit: usize,
        ui_mode: &str,
    ) -> Result<Vec<RankedStory>, IntelligenceError> {
        Ok(self.rank_stream_background(user_id, slug, limit, ui_mode).await?.0)
    }

    pub async fn rank_stream_background(
        &self,
        user_id: &str,
        slug: &str,
        limit: usize,
        ui_mode: &str,
    ) -> Result<(Vec<RankedStory>, bool), IntelligenceError> {
        self.rank_stream_background_filtered(user_id, slug, limit, ui_mode, false).await
    }

    pub async fn rank_unread_stream_background(
        &self,
        user_id: &str,
        slug: &str,
        limit: usize,
        ui_mode: &str,
    ) -> Result<(Vec<RankedStory>, bool), IntelligenceError> {
        self.rank_stream_background_filtered(user_id, slug, limit, ui_mode, true).await
    }

    async fn rank_stream_background_filtered(
        &self,
        user_id: &str,
        slug: &str,
        limit: usize,
        ui_mode: &str,
        unread_only: bool,
    ) -> Result<(Vec<RankedStory>, bool), IntelligenceError> {
        let mut stories = self.rank_stream_window(user_id, slug, limit, ui_mode, None, unread_only)?;
        let Some(provider) = self.recommendation.as_ref() else { return Ok((stories, false)); };
        if stories.is_empty() || self.user_preferences(user_id)?.ai_free_mode || provider.identity().provider == "rill-local" {
            return Ok((stories, false));
        }
        let stream = self.load_stream(user_id, slug)?;
        let candidates = stories.iter().take(50).map(|story| RankCandidate {
            story_id: story.story_id.clone(), title: story.title.clone(), summary: story.summary.clone(),
            topics: story.topics.clone(), publisher: story.publisher.clone(),
            freshness: story.published_at.map_or(0.0, |time| 1.0 / (1.0 + unix_now().saturating_sub(time).max(0) as f32 / 259_200.0)),
            coverage: story.coverage, local_score: story.score,
        }).collect();
        let request = RankRequest { user_key: String::new(), stream_slug: slug.to_owned(), ranking_instruction: stream.ranking_instruction,
            candidates, result_count: stories.len().min(50), ui_mode: ui_mode.to_owned() };
        let cache_material = json!({
            "user": user_id, "provider": provider.identity(), "stream": slug,
            "instruction": request.ranking_instruction, "ui": ui_mode,
            "candidates": stories.iter().take(50).map(|story| (&story.story_id, &story.title, &story.summary, &story.topics, &story.publisher, story.coverage)).collect::<Vec<_>>(),
        });
        let cache_key = format!("{:x}", Sha256::digest(serde_json::to_vec(&cache_material)?));
        let Ok(mut cache) = self.ranking_cache.lock() else { return Ok((stories, false)); };
        if let Some((_, ids)) = cache.entries.get(&cache_key).filter(|(expires, _)| *expires > std::time::Instant::now()) {
            let order: HashMap<_, _> = ids.iter().enumerate().map(|(index, id)| (id.as_str(), index)).collect();
            stories.sort_by_key(|story| order.get(story.story_id.as_str()).copied().unwrap_or(usize::MAX));
            return Ok((stories, false));
        }
        if cache.pending.insert(cache_key.clone()) {
            let provider = provider.clone();
            let cache = self.ranking_cache.clone();
            let allowed: std::collections::HashSet<_> = request.candidates.iter().map(|candidate| candidate.story_id.clone()).collect();
            tokio::spawn(async move {
                let mut seen = std::collections::HashSet::new();
                let ids = match provider.rank(request).await {
                    Ok(result) => result.ranked.into_iter().filter_map(|item| {
                        (item.score.is_finite() && (0.0..=1.0).contains(&item.score) && allowed.contains(&item.story_id) && seen.insert(item.story_id.clone())).then_some(item.story_id)
                    }).collect::<Vec<_>>(),
                    Err(error) => { warn!(%error, "ranking provider failed; using local order"); Vec::new() }
                };
                if let Ok(mut cache) = cache.lock() {
                    cache.pending.remove(&cache_key);
                    let seconds = if ids.is_empty() { 15 } else { 300 };
                    if !ids.is_empty() { tracing::info!(provider = %provider.identity().provider, model = %provider.identity().model, candidates = ids.len(), "ranking provider applied"); }
                    if cache.entries.len() >= 128 { cache.entries.clear(); }
                    cache.entries.insert(cache_key, (std::time::Instant::now() + std::time::Duration::from_secs(seconds), ids));
                }
            });
        }
        Ok((stories, true))
    }

    pub fn rank_stream_now(
        &self,
        user_id: &str,
        slug: &str,
        limit: usize,
        ui_mode: &str,
    ) -> Result<Vec<RankedStory>, IntelligenceError> {
        self.rank_stream_window(user_id, slug, limit, ui_mode, None, false)
    }

    pub fn rank_unread_stream_now(
        &self,
        user_id: &str,
        slug: &str,
        limit: usize,
        ui_mode: &str,
    ) -> Result<Vec<RankedStory>, IntelligenceError> {
        self.rank_stream_window(user_id, slug, limit, ui_mode, None, true)
    }

    pub fn stream_story_ids(&self, user_id: &str, slug: &str) -> Result<Vec<String>, IntelligenceError> {
        Ok(self.rank_stream_window(user_id, slug, usize::MAX, "digest", Some((0, i64::MAX)), false)?.into_iter().map(|story| story.story_id).collect())
    }

    pub(crate) fn rank_stream_window(
        &self,
        user_id: &str,
        slug: &str,
        limit: usize,
        ui_mode: &str,
        window: Option<(i64, i64)>,
        unread_only: bool,
    ) -> Result<Vec<RankedStory>, IntelligenceError> {
        self.ensure_default_streams(user_id)?;
        let preferences = self.user_preferences(user_id)?;
        let stream = self.load_stream(user_id, slug)?;
        let identity = self.embedding.identity();
        let affinities = load_affinity_scores(&self.pool, user_id)?;
        let mut candidates = self.load_candidates(user_id, &identity, &affinities, window, unread_only, None)?;
        if slug == "all" {
            candidates.retain(|candidate| matches_filter(candidate, &stream.filter));
        }
        if slug != "all" || window.is_none() {
            let subjects = self.list_streams(user_id)?;
            candidates.retain_mut(|candidate| {
                let topic = assigned_topic(candidate, &subjects);
                if slug != "all" && !topic.is_some_and(|winner| winner.id == stream.id) {
                    return false;
                }
                candidate.stream_slug = topic.map(|winner| winner.slug.clone());
                true
            });
        }
        if unread_only { candidates.retain(|candidate| !candidate.read); }
        if preferences.ai_free_mode {
            for candidate in &mut candidates {
                candidate.summary.clone_from(&candidate.raw_excerpt);
                candidate.topics.clear();
                candidate.vector = None;
                let age_hours = candidate.published_at.map_or(72.0, |published| {
                    unix_now().saturating_sub(published).max(0) as f32 / 3600.0
                });
                candidate.score = 1.0 / (1.0 + age_hours / 72.0);
                candidate.explanation = json!({"aiFree": true, "freshness": candidate.score});
            }
            if window.is_some() {
                candidates.sort_by(|left, right| right.score.total_cmp(&left.score).then_with(|| left.story_id.cmp(&right.story_id)));
                candidates.truncate(limit);
                return Ok(into_ranked_stories(candidates));
            }
            let selected = diversify(candidates, limit.min(100), user_id, slug);
            return Ok(into_ranked_stories(selected));
        }
        if window.is_none() && let Some(cached) =
            self.load_cached_ranking(user_id, &stream.id, limit, ui_mode, &candidates)?
        {
            return Ok(cached);
        }
        let (positive, negative) = self.preference_centroids(user_id, &identity)?;
        let preference = self.preference_model(user_id, &identity)?;
        let stream_vector = self.stream_vector(&stream.id, &identity)?;
        for candidate in &mut candidates {
            score_candidate(
                candidate,
                &affinities,
                positive.as_deref(),
                negative.as_deref(),
                stream_vector.as_deref(),
                preference.as_ref(),
            );
        }
        if window.is_some() {
            candidates.sort_by(|left, right| right.score.total_cmp(&left.score).then_with(|| left.story_id.cmp(&right.story_id)));
            candidates.truncate(limit);
            return Ok(into_ranked_stories(candidates));
        }
        let candidate_fingerprint = ranking_candidate_fingerprint(&candidates);
        let selected = diversify(candidates, limit.min(100), user_id, slug);
        self.persist_ranking(RankingPersistence {
            user_id,
            stream_id: &stream.id,
            provider: "rill-local",
            model: if preference.is_some() {
                "preference-logistic"
            } else {
                "fallback-ranker"
            },
            version: "1",
            limit,
            ui_mode,
            candidate_fingerprint: &candidate_fingerprint,
            stories: &selected,
            replace_existing: false,
        })?;
        Ok(into_ranked_stories(selected))
    }

    pub(crate) fn load_stream(&self, user_id: &str, slug: &str) -> Result<StreamView, IntelligenceError> {
        let connection = self.pool.connection()?;
        connection
            .query_row(
                "SELECT id, name, slug, icon, sort_order, definition_text, ranking_instruction,
                 filter_json, nullif(summary_prompt, '') FROM streams WHERE owner_user_id = ?1 AND slug = ?2 AND enabled = 1",
                params![user_id, slug],
                |row| {
                    let raw: String = row.get(7)?;
                    let filter = serde_json::from_str(&raw).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            raw.len(),
                            rusqlite::types::Type::Text,
                            Box::new(error),
                        )
                    })?;
                    Ok(StreamView {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        slug: row.get(2)?,
                        icon: row.get(3)?,
                        position: row.get(4)?,
                        semantic_description: row.get(5)?,
                        ranking_instruction: row.get(6)?,
                summary_prompt: row.get(8)?,
                        filter,
                    })
                },
            )
            .optional()?
            .ok_or(IntelligenceError::NotFound)
    }

    fn load_candidates(
        &self,
        user_id: &str,
        identity: &ModelIdentity,
        affinities: &AffinityScores,
        window: Option<(i64, i64)>,
        unread_only: bool,
        document: Option<&str>,
    ) -> Result<Vec<Candidate>, IntelligenceError> {
        let connection = self.pool.connection()?;
        let mut statement = connection.prepare(
            "WITH candidate_stories AS (
               SELECT s.id, coalesce(anchor.published_at, anchor.created_at) candidate_order,
                 uss.selected_document_id, uss.read_at IS NOT NULL is_read,
                 coalesce(uss.favorite, 0) is_favorite, uss.explicit_feedback
               FROM stories s JOIN documents anchor ON anchor.id=s.anchor_document_id
               LEFT JOIN user_story_state uss ON uss.user_id=?1 AND uss.story_id=s.id
               WHERE uss.hidden_at IS NULL
                 AND (?5 IS NULL OR (s.created_at >= ?5 AND s.created_at < ?6))
                 AND (?7=0 OR uss.read_at IS NULL)
                 AND (?8 IS NULL OR s.id IN (SELECT story_id FROM story_memberships WHERE document_id=?8))
                 AND EXISTS (
                 SELECT 1 FROM story_memberships visible_sm
                 JOIN documents visible_d ON visible_d.id=visible_sm.document_id
                 WHERE visible_sm.story_id=s.id AND EXISTS (
                   SELECT 1 FROM document_access da WHERE da.document_id=visible_d.id
                     AND (da.user_id IS NULL OR da.user_id=?1))
               )
               ORDER BY candidate_order DESC LIMIT CASE WHEN ?5 IS NULL AND ?7=0 THEN 500 ELSE -1 END
             ), ranked_topics AS (
               SELECT story_id, topic, row_number() OVER (
                 PARTITION BY story_id ORDER BY confidence DESC, topic COLLATE NOCASE
               ) topic_rank
               FROM story_topics
             ), topics AS (
               SELECT story_id, group_concat(topic, char(31)) topics FROM (
                 SELECT story_id, topic FROM ranked_topics WHERE topic_rank <= 8
                 ORDER BY story_id, topic_rank
               ) GROUP BY story_id
             ), visible_curators AS (
               SELECT dc.document_id, dc.source_instance_id, dc.curator_id,
                 parent.title IS NULL is_direct
               FROM document_curators dc
               LEFT JOIN collection_entries ce ON ce.id=dc.collection_entry_id
               LEFT JOIN raw_items parent ON parent.id=ce.parent_raw_item_id
               WHERE dc.included=1 AND (dc.source_instance_id IS NULL OR EXISTS (
                 SELECT 1 FROM source_access sa WHERE sa.source_instance_id=dc.source_instance_id
                   AND (sa.user_id IS NULL OR sa.user_id=?1)
               ))
             ), curators AS (
               SELECT document_id, coalesce(group_concat(source_instance_id), '') sources,
                 coalesce(group_concat(curator_id), '') curator_ids,
                 coalesce(max(is_direct), 0) is_direct
               FROM visible_curators GROUP BY document_id
             )
             SELECT cs.id, d.id, d.title,
             coalesce((SELECT udp.summary_text FROM user_document_presentations udp
               WHERE udp.user_id=?1 AND udp.document_id=d.id AND udp.included=1
                 AND udp.input_checksum=d.exact_content_hash AND EXISTS (
                   SELECT 1 FROM document_curators dc LEFT JOIN source_instances si ON si.id=dc.source_instance_id
                   WHERE dc.document_id=d.id AND dc.included=1 AND coalesce(si.summary_enabled, 1)=1
                     AND (dc.source_instance_id IS NULL OR EXISTS (SELECT 1 FROM source_access sa
                       WHERE sa.source_instance_id=dc.source_instance_id AND (sa.user_id IS NULL OR sa.user_id=?1))))),
             (SELECT su.summary_text FROM summaries su WHERE su.entity_type='document'
               AND su.entity_id=d.id AND su.input_checksum=d.exact_content_hash AND EXISTS (
                 SELECT 1 FROM document_curators dc LEFT JOIN source_instances si ON si.id=dc.source_instance_id
                 WHERE dc.document_id=d.id AND dc.included=1 AND coalesce(si.summary_enabled, 1)=1
                   AND (dc.source_instance_id IS NULL OR EXISTS (SELECT 1 FROM source_access sa
                     WHERE sa.source_instance_id=dc.source_instance_id AND (sa.user_id IS NULL OR sa.user_id=?1))))
               ORDER BY su.created_at DESC LIMIT 1), CASE
                 WHEN lower(trim(d.body_text))='comments' AND EXISTS (
                   SELECT 1 FROM document_links dl
                   WHERE dl.document_id=d.id AND dl.relation='replies'
                 ) THEN '' ELSE substr(d.body_text, 1, 600) END),
             CASE WHEN lower(trim(d.body_text))='comments' AND EXISTS (
               SELECT 1 FROM document_links dl
               WHERE dl.document_id=d.id AND dl.relation='replies'
             ) THEN '' ELSE substr(d.body_text, 1, 600) END,
             d.canonical_url, d.publisher, d.language, d.published_at,
             coalesce(cs.selected_document_id=d.id, 0), cs.is_read, cs.is_favorite,
             coalesce(topics.topics, ''), coalesce(curators.sources, ''),
             coalesce(curators.curator_ids, ''), coalesce(curators.is_direct, 0),
             d.sanitized_html IS NOT NULL, coalesce(length(d.body_text), 0), er.vector_f32le, cs.explicit_feedback
             FROM candidate_stories cs
             JOIN story_memberships sm ON sm.story_id=cs.id
             JOIN documents d ON d.id=sm.document_id
             LEFT JOIN topics ON topics.story_id=cs.id
             LEFT JOIN curators ON curators.document_id=d.id
             LEFT JOIN embedding_records er ON er.id=(SELECT latest.id FROM embedding_records latest
               WHERE latest.entity_type='document' AND latest.entity_id=d.id
               AND latest.provider=?2 AND latest.model=?3 AND latest.model_version=?4
               ORDER BY latest.created_at DESC LIMIT 1)
             WHERE EXISTS (
               SELECT 1 FROM document_access da WHERE da.document_id=d.id
                 AND (da.user_id IS NULL OR da.user_id=?1)
             )
             AND NOT EXISTS (
               SELECT 1 FROM user_document_presentations udp
               WHERE udp.user_id=?1 AND udp.document_id=d.id AND udp.included=0
                 AND udp.input_checksum=d.exact_content_hash
             )
             ORDER BY cs.candidate_order DESC, cs.id,
               coalesce(d.published_at, d.created_at), d.id",
        )?;
        let rows = statement.query_map(
            params![
                user_id,
                identity.provider,
                identity.model,
                identity.version,
                window.map(|value| value.0),
                window.map(|value| value.1),
                unread_only, document,
            ],
            |row| {
                let bytes: Option<Vec<u8>> = row.get(18)?;
                Ok(CandidateVariant {
                    candidate: Candidate {
                        story_id: row.get(0)?,
                        stream_slug: None,
                        document_id: row.get(1)?,
                        title: row.get(2)?,
                        summary: row.get(3)?,
                        raw_excerpt: row.get(4)?,
                        canonical_url: row.get(5)?,
                        publisher: row.get(6)?,
                        language: row.get(7)?,
                        published_at: row.get(8)?,
                        coverage: 0,
                        topics: control_list(row.get(12)?),
                        sources: comma_list(row.get(13)?),
                        curators: comma_list(row.get(14)?),
                        read: row.get::<_, i64>(10)? != 0,
                        favorite: row.get::<_, i64>(11)? != 0,
                        feedback: row.get(19)?,
                        vector: bytes.as_deref().and_then(decode_vector),
                        score: 0.0,
                        explanation: json!({}),
                    },
                    preferred: row.get::<_, i64>(9)? != 0,
                    direct: row.get::<_, i64>(15)? != 0,
                    readable: row.get::<_, i64>(16)? != 0,
                    body_chars: usize::try_from(row.get::<_, i64>(17)?).unwrap_or(usize::MAX),
                })
            },
        )?;
        let variants = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut grouped = Vec::<Vec<CandidateVariant>>::new();
        for variant in variants {
            if grouped.last().is_none_or(|group| {
                group[0].candidate.story_id != variant.candidate.story_id
            }) {
                grouped.push(Vec::new());
            }
            grouped.last_mut().expect("group was inserted").push(variant);
        }
        Ok(grouped
            .into_iter()
            .map(|variants| candidate_from_variants(variants, affinities))
            .collect())
    }

    pub(crate) fn story_topics(&self, story_id: &str) -> Result<Vec<String>, IntelligenceError> {
        let connection = self.pool.connection()?;
        let mut statement = connection.prepare(
            "SELECT topic FROM story_topics WHERE story_id=?1
             ORDER BY confidence DESC, topic COLLATE NOCASE LIMIT 8",
        )?;
        let rows = statement.query_map([story_id], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    fn preference_centroids(
        &self,
        user_id: &str,
        identity: &ModelIdentity,
    ) -> Result<PreferenceCentroids, IntelligenceError> {
        let connection = self.pool.connection()?;
        let mut statement = connection.prepare(
            "SELECT uss.explicit_feedback, uss.favorite, er.vector_f32le
             FROM user_story_state uss JOIN stories s ON s.id=uss.story_id
             JOIN embedding_records er ON er.entity_type='document'
               AND er.entity_id=coalesce(uss.selected_document_id, s.anchor_document_id)
             WHERE uss.user_id=?1 AND (uss.explicit_feedback IS NOT NULL OR uss.favorite=1)
               AND er.provider=?2 AND er.model=?3 AND er.model_version=?4
             ORDER BY er.created_at DESC LIMIT 500",
        )?;
        let rows = statement.query_map(
            params![user_id, identity.provider, identity.model, identity.version],
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, i64>(1)? != 0,
                    row.get::<_, Vec<u8>>(2)?,
                ))
            },
        )?;
        let mut positive = Vec::<Vec<f32>>::new();
        let mut negative = Vec::<Vec<f32>>::new();
        for row in rows {
            let (feedback, favorite, bytes) = row?;
            let Some(vector) = decode_vector(&bytes) else {
                continue;
            };
            if favorite {
                positive.push(vector.clone());
                positive.push(vector.clone());
            }
            match feedback.as_deref() {
                Some("like") => positive.push(vector),
                Some("dislike") => negative.push(vector),
                _ => {}
            }
        }
        Ok((centroid(&positive), centroid(&negative)))
    }

}

fn candidate_from_variants(
    mut variants: Vec<CandidateVariant>,
    affinities: &AffinityScores,
) -> Candidate {
    let coverage = u32::try_from(variants.len()).unwrap_or(u32::MAX);
    let selected = variants
        .iter()
        .position(|variant| variant.preferred)
        .unwrap_or_else(|| {
            let latest = variants
                .iter()
                .filter_map(|variant| variant.candidate.published_at)
                .max()
                .unwrap_or_else(unix_now);
            let mut best = (0_usize, f32::NEG_INFINITY);
            for (index, variant) in variants.iter().enumerate() {
                let candidate = &variant.candidate;
                let affinity = affinity_score_from(
                    affinities,
                    candidate.publisher.as_deref(),
                    &candidate.sources,
                    &candidate.curators,
                );
                let completeness = variant.body_chars.min(8_000) as f32 / 8_000.0;
                let freshness = candidate.published_at.map_or(0.0, |published| {
                    1.0 - (latest.saturating_sub(published).max(0) as f32
                        / (30.0 * 86_400.0))
                        .min(1.0)
                });
                let score = affinity * 0.55
                    + completeness * 0.15
                    + freshness * 0.10
                    + if variant.direct { 0.12 } else { 0.0 }
                    + if variant.readable { 0.10 } else { 0.0 }
                    + if candidate
                        .canonical_url
                        .as_deref()
                        .is_some_and(|url| url.starts_with("https://"))
                    {
                        0.08
                    } else {
                        0.0
                    };
                if score > best.1 {
                    best = (index, score);
                }
            }
            best.0
        });
    let mut candidate = variants.swap_remove(selected).candidate;
    candidate.coverage = coverage;
    candidate
}

fn into_ranked_stories(candidates: Vec<Candidate>) -> Vec<RankedStory> {
    candidates
        .into_iter()
        .map(|candidate| RankedStory {
            story_id: candidate.story_id,
            stream_slug: candidate.stream_slug,
            document_id: candidate.document_id,
            title: candidate.title,
            summary: candidate.summary,
            canonical_url: candidate.canonical_url,
            publisher: candidate.publisher,
            source_ids: candidate.sources,
            published_at: candidate.published_at,
            read: candidate.read,
            favorite: candidate.favorite,
            feedback: candidate.feedback,
            coverage: candidate.coverage,
            topics: candidate.topics,
            score: candidate.score,
            explanation: candidate.explanation,
        })
        .collect()
}
