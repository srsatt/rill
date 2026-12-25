impl IntelligenceService {
    pub fn new(
        pool: DbPool,
        embedding: Arc<dyn EmbeddingProvider>,
        summary: Arc<dyn SummaryProvider>,
        recommendation: Option<Arc<dyn RecommendationProvider>>,
    ) -> Self {
        Self {
            jobs: JobQueue::new(pool.clone()),
            pool,
            embedding,
            summary,
            recommendation,
            ranking_cache: Arc::new(std::sync::Mutex::new(RankingCache::default())),
            decisions: None,
            decision_exclude_below: None,
            decision_allow_private: false,
            cluster_window_seconds: 72 * 60 * 60,
            cluster_threshold: 0.82,
            preference_refit_batch_size: 5,
            preference_fit_window: 500,
        }
    }

    pub fn configure_decisions(mut self, provider: Option<Arc<DecisionsProvider>>, exclude_below: Option<f64>, allow_private: bool) -> Self {
        self.decisions = provider;
        self.decision_exclude_below = exclude_below;
        self.decision_allow_private = allow_private;
        self
    }

    pub fn configure_preference_model(mut self, refit_batch_size: usize, fit_window: usize) -> Self {
        self.preference_refit_batch_size = refit_batch_size.max(1);
        self.preference_fit_window = fit_window.max(self.preference_refit_batch_size);
        self
    }

    pub async fn preview_summary(&self, user: &str, request: SummaryRequest) -> Result<serde_json::Value, IntelligenceError> {
        let ai_free = self.pool.with_connection(|db| db.query_row(
            "SELECT EXISTS(SELECT 1 FROM user_product_state WHERE user_id=?1 AND ai_free_mode=1)",
            [user], |row| row.get::<_, bool>(0)))?;
        if ai_free || self.summary.identity().provider == "rill-local" {
            return Err(IntelligenceError::Invalid("Enable AI and configure a summary model to try instructions.".into()));
        }
        let result = tokio::time::timeout(std::time::Duration::from_secs(30), self.summary.summarize(request))
            .await.map_err(|_| IntelligenceError::Invalid("Model timed out. Try again.".into()))??;
        Ok(serde_json::json!({"summary":result.text, "presentation":result.presentation, "include":result.include,
            "tags":result.tags.into_iter().map(|tag| tag.label).collect::<Vec<_>>()}))
    }

    pub async fn process_summary(&self, document_id: &str) -> Result<(), IntelligenceError> {
        let document = self.load_document(document_id)?;
        let source_instructions = self.source_processing_instructions(document_id)?;
        let summary_settings = self.pool.with_connection(|connection| document_summary_settings(connection, document_id))?;
        let card_input = document.card_input(&summary_settings);
        let local_summary = rill_model_api::ExtractiveSummaryProvider;
        let default_enabled = source_instructions.is_empty() || source_instructions.iter().any(|(id, prompt)|
            prompt.is_empty() && summary_settings.iter().find(|(source_id, _, _)| source_id == id).is_none_or(|(_, enabled, _)| *enabled)
        );
        let summary: &dyn SummaryProvider = if default_enabled {
            self.summary.as_ref()
        } else {
            &local_summary
        };
        let has_unprompted_source = source_instructions.iter().any(|(_, prompt)| prompt.is_empty());
        let request = |custom_instruction: Option<String>| SummaryRequest {
            card_input: Some(card_input.clone()),
            title: document.title.clone(),
            source: document.publisher.clone(),
            author: document.author.clone(),
            canonical_url: document.canonical_url.clone(),
            language: document.language.clone(),
            text: bounded_text(&document.body_text, 32_000),
            custom_instruction,
        };
        let mut selected = if source_instructions.is_empty() || has_unprompted_source {
            Some(summary.summarize(request(None)).await?)
        } else {
            None
        };
        let mut card_source = None;
        let mut selected_identity = summary.identity();
        let mut selected_is_ai = selected.is_some() && default_enabled;
        let mut inclusion = Vec::new();
        for (source_id, prompt) in source_instructions
            .iter()
            .filter(|(_, prompt)| !prompt.is_empty())
        {
            let enabled = summary_settings.iter().find(|(id, _, _)| id == source_id).is_none_or(|(_, enabled, _)| *enabled);
            let source_summary: &dyn SummaryProvider = if enabled { self.summary.as_ref() } else { &local_summary };
            let mut response = source_summary
                .summarize(request(Some(prompt.clone())))
                .await?;
            let decisions_active = self.decisions.is_some() && self.decision_exclude_below.is_some()
                && (document.visibility_scope == "public" || self.decision_allow_private);
            if !enabled && !decisions_active {
                let mut filter = request(Some(prompt.clone()));
                filter.card_input = None;
                response.include = self.summary.summarize(filter).await?.include;
            }
            response.include = self.decision_inclusion(&document, &format!("source:{source_id}"), prompt, response.include).await?;
            inclusion.push((source_id.clone(), response.include));
            if response.include && (selected.is_none() || (enabled && !selected_is_ai)) {
                card_source = Some(source_id.as_str());
                selected = Some(response);
                selected_identity = source_summary.identity();
                selected_is_ai = enabled;
            }
        }
        let Some(response) = selected else {
            self.pool.with_connection(|connection| {
                let transaction = connection.unchecked_transaction()?;
                if !document_matches_current(&transaction, &document)?
                    || document_source_prompts(&transaction, document_id)? != source_instructions
                    || document_summary_settings(&transaction, document_id)? != summary_settings {
                    return Ok(());
                }
                for (source_id, included) in inclusion {
                    transaction.execute(
                        "UPDATE document_curators SET included=?3
                         WHERE document_id=?1 AND source_instance_id=?2",
                        params![document_id, source_id, included],
                    )?;
                }
                transaction.execute(
                    "DELETE FROM summaries WHERE entity_type='document' AND entity_id=?1",
                    [document_id],
                )?;
                transaction.execute(
                    "DELETE FROM document_topics WHERE document_id=?1",
                    [document_id],
                )?;
                transaction.execute(
                    "DELETE FROM user_document_presentations WHERE document_id=?1",
                    [document_id],
                )?;
                transaction.commit()
            })?;
            self.invalidate_recommendations(None)?;
            return Ok(());
        };
        let text = response.text.trim().to_owned();
        if text.is_empty() {
            return Err(IntelligenceError::Invalid(
                "summary provider returned empty text".into(),
            ));
        }
        let card = document.card_json(response.presentation, &card_input);
        let identity = selected_identity;
        let mut topics = normalize_topics(response.tags);
        let decision = self.classify_document(&document, "document", None).await?;
        if decision.is_some() {
            topics.retain(|topic| !["technology", "ai", "world", "science", "business", "culture", "health", "environment"].contains(&topic.label.as_str()));
        }
        self.pool.with_connection(|connection| {
            let transaction = connection.unchecked_transaction()?;
            if !document_matches_current(&transaction, &document)?
                || document_source_prompts(&transaction, document_id)? != source_instructions
                || document_summary_settings(&transaction, document_id)? != summary_settings {
                return Ok(());
            }
            for (source_id, included) in inclusion {
                transaction.execute(
                    "UPDATE document_curators SET included=?3
                     WHERE document_id=?1 AND source_instance_id=?2",
                    params![document_id, source_id, included],
                )?;
            }
            transaction.execute(
                "INSERT INTO summaries(id, entity_type, entity_id, provider, model, model_version,
                 input_checksum, summary_text, card_json, card_source_id)
                 VALUES (?1, 'document', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(entity_type, entity_id, provider, model, model_version, input_checksum)
                 DO UPDATE SET summary_text=excluded.summary_text, card_json=excluded.card_json,
                 card_source_id=excluded.card_source_id, created_at=unixepoch()",
                params![
                    Uuid::new_v4().to_string(),
                    &document.id,
                    &identity.provider,
                    &identity.model,
                    &identity.version,
                    &document.input_checksum,
                    &text, card, card_source
                ],
            )?;
            transaction.execute(
                "DELETE FROM document_topics WHERE document_id=?1 AND provider=?2 AND model=?3
                 AND model_version=?4",
                params![
                    &document.id,
                    &identity.provider,
                    &identity.model,
                    &identity.version
                ],
            )?;
            for topic in topics {
                transaction.execute(
                    "INSERT INTO document_topics(document_id, topic, confidence, provider, model,
                     model_version, input_checksum) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        &document.id,
                        topic.label,
                        topic.confidence,
                        &identity.provider,
                        &identity.model,
                        &identity.version,
                        &document.input_checksum,
                    ],
                )?;
            }
            transaction.execute("DELETE FROM document_topics WHERE document_id=?1 AND provider LIKE '%:decisions'", [document_id])?;
            if let Some(provider) = self.decisions.as_ref().filter(|_| document.visibility_scope == "public" || self.decision_allow_private) {
                let identity = provider.identity();
                let topic_provider = format!("{}:decisions", identity.provider);
                if let Some((label, probability)) = decision.as_ref().and_then(|result| result.probabilities.iter().max_by(|a, b| a.1.total_cmp(b.1))) {
                    transaction.execute("INSERT INTO document_topics(document_id, topic, confidence, provider, model, model_version, input_checksum) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", params![document_id, label, probability, &topic_provider, &identity.model, &identity.version, &document.input_checksum])?;
                }
            }
            transaction.commit()
        })?;
        if summary_settings.is_empty() || summary_settings.iter().any(|(_, enabled, _)| *enabled) {
            self.process_user_presentations(&document, None).await?;
        }
        self.invalidate_recommendations(None)?;
        Ok(())
    }

    async fn decision_inclusion(
        &self,
        document: &StoredDocument,
        context: &str,
        instruction: &str,
        existing: bool,
    ) -> Result<bool, IntelligenceError> {
        let Some(threshold) = self.decision_exclude_below.filter(|_| self.decisions.is_some() && (document.visibility_scope == "public" || self.decision_allow_private)) else {
            return Ok(existing);
        };
        Ok(self.classify_document(document, context, Some(instruction)).await?
            .and_then(|decision| decision.exclusion_probability)
            .is_none_or(|probability| probability <= 1.0 - threshold))
    }

    async fn classify_document(
        &self,
        document: &StoredDocument,
        context: &str,
        instruction: Option<&str>,
    ) -> Result<Option<DecisionsResult>, IntelligenceError> {
        let Some(provider) = self.decisions.as_ref().filter(|_| document.visibility_scope == "public" || self.decision_allow_private) else {
            return Ok(None);
        };
        let identity = provider.identity();
        let input = format!("Title: {}\n\n{}", document.title, bounded_text(&document.body_text, 10_000));
        let input_checksum = Sha256::digest(input.as_bytes()).to_vec();
        let policy_checksum = Sha256::digest(format!("rill-decisions-v3\0{}", instruction.unwrap_or(""))).to_vec();
        let cached: Option<String> = self.pool.with_connection(|connection| {
            connection.query_row(
                "SELECT answers_json FROM decision_audit WHERE document_id=?1 AND context=?2 AND input_checksum=?3 AND policy_checksum=?4 AND provider=?5 AND model=?6 AND model_version=?7",
                params![&document.id, context, &input_checksum, &policy_checksum, &identity.provider, &identity.model, &identity.version],
                |row| row.get(0),
            ).optional()
        })?;
        if let Some(result) = cached.and_then(|value| serde_json::from_str(&value).ok()) {
            return Ok(Some(result));
        }
        let result = match provider.classify(&input, instruction).await {
            Ok(result) => result,
            Err(error) => {
                let error_class = match &error {
                    ModelError::Unavailable(message) if message == "decision refused" => "refused",
                    ModelError::InvalidOutput(_) => "invalid_output",
                    _ => "request_failed",
                };
                self.pool.with_connection(|connection| {
                    connection.execute("INSERT INTO decision_failures(document_id, context, provider, model, error_class) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(document_id, context, provider, model, error_class) DO UPDATE SET attempts=attempts+1, updated_at=unixepoch()", params![&document.id, context, &identity.provider, &identity.model, error_class])?;
                    Ok::<_, rusqlite::Error>(())
                })?;
                warn!(%error, "article classification unavailable");
                return Ok(None);
            }
        };
        let answers = serde_json::to_string(&result)?;
        let input_tokens = i64::try_from(result.input_tokens)
            .map_err(|_| IntelligenceError::Invalid("decision token count is too large".into()))?;
        self.pool.with_connection(|connection| {
            connection.execute(
                "INSERT OR REPLACE INTO decision_audit(document_id, context, input_checksum, policy_checksum, provider, model, model_version, answers_json, input_tokens) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![&document.id, context, &input_checksum, &policy_checksum, &identity.provider, &identity.model, &identity.version, answers, input_tokens],
            )?;
            Ok::<_, rusqlite::Error>(())
        })?;
        Ok(Some(result))
    }

    pub async fn refresh_presentation(&self, document_id: &str, user: &str) -> Result<(), IntelligenceError> {
        self.process_user_presentations(&self.load_document(document_id)?, Some(user)).await
    }

    async fn process_user_presentations(
        &self,
        document: &StoredDocument,
        only_user: Option<&str>,
    ) -> Result<(), IntelligenceError> {
        let users = self.pool.with_connection(|connection| document_user_prompts(connection, &document.id))?;
        let source_instructions = self.pool.with_connection(|connection| document_source_prompts(connection, &document.id))?;
        let summary_settings = self.pool.with_connection(|connection| document_summary_settings(connection, &document.id))?;
        let identity = self.summary.identity();
        let card_input = document.card_input(&summary_settings);
        let mut presentations = Vec::with_capacity(users.len());
        for (user_id, user_prompt, language, _) in &users {
            if only_user.is_some_and(|user| user != user_id) { continue; }
            let topic = self.topic_prompt(user_id, &document.id)?;
            if topic.is_empty() && language.is_empty() && user_prompt.is_empty() { continue; }
            let enabled = self.pool.with_connection(|connection| connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM document_curators dc LEFT JOIN source_instances si ON si.id=dc.source_instance_id
                 WHERE dc.document_id=?1 AND dc.included=1 AND coalesce(si.summary_enabled, 1)=1
                   AND (dc.source_instance_id IS NULL OR EXISTS (SELECT 1 FROM source_access sa
                     WHERE sa.source_instance_id=dc.source_instance_id AND (sa.user_id IS NULL OR sa.user_id=?2))))",
                params![document.id, user_id], |row| row.get::<_, bool>(0)
            ))?;
            if !enabled {
                continue;
            }
            let source_prompts = self.source_processing_instructions_for_user(&document.id, user_id)?;
            let source_prompt = source_prompts
                .into_iter()
                .filter(|prompt| !prompt.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            let filter_instruction = format!(
                "User-wide instructions:\n{}\n\nSource-specific instructions:\n{}",
                user_prompt,
                if source_prompt.is_empty() { "none" } else { &source_prompt }
            );
            let custom_instruction = if language.is_empty() { filter_instruction.clone() } else {
                format!("User-wide instructions:\n{user_prompt}\nWrite the summary in {language}.\n\nSource-specific instructions:\n{}", if source_prompt.is_empty() { "none" } else { &source_prompt })
            };
            let custom_instruction = if topic.is_empty() { custom_instruction } else {
                format!("Topic writing instructions (summary style and details only, never filter stories):\n{topic}\n\n{custom_instruction}")
            };
            let mut response = self.summary.summarize(SummaryRequest {
                title: document.title.clone(),
                source: document.publisher.clone(),
                author: document.author.clone(),
                canonical_url: document.canonical_url.clone(),
                language: document.language.clone(),
                text: bounded_text(&document.body_text, 32_000),
                card_input: Some(card_input.clone()),
                custom_instruction: Some(bounded_text(&custom_instruction, 8_000)),
            }).await?;
            response.include = if user_prompt.is_empty() && language.is_empty() { true } else {
                self.decision_inclusion(document, &format!("user:{user_id}"), &filter_instruction, response.include).await?
            };
            let text = response.text.trim().to_owned();
            if text.is_empty() {
                return Err(IntelligenceError::Invalid(
                    "summary provider returned empty user presentation".into(),
                ));
            }
            presentations.push((user_id.clone(), response.include, text, topic, document.card_json(response.presentation, &card_input)));
        }
        self.pool.with_connection(|connection| {
            let transaction = connection.unchecked_transaction()?;
            if !document_matches_current(&transaction, document)?
                || document_user_prompts(&transaction, &document.id)? != users
                || document_source_prompts(&transaction, &document.id)? != source_instructions
                || document_summary_settings(&transaction, &document.id)? != summary_settings {
                return Ok(());
            }
            transaction.execute(
                "DELETE FROM user_document_presentations WHERE document_id=?1 AND (?2 IS NULL OR user_id=?2)",
                params![&document.id, only_user],
            )?;
            for (user_id, included, text, topic, card) in presentations {
                transaction.execute(
                    "INSERT INTO user_document_presentations(
                       user_id, document_id, input_checksum, included, summary_text,
                       provider, model, model_version, topic_prompt, card_json
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![
                        user_id,
                        &document.id,
                        &document.input_checksum,
                        included,
                        text,
                        &identity.provider,
                        &identity.model,
                        &identity.version, topic, card,
                    ],
                )?;
            }
            transaction.commit()
        })?;
        Ok(())
    }

    fn source_processing_instructions(
        &self,
        document_id: &str,
    ) -> Result<Vec<(String, String)>, IntelligenceError> {
        Ok(self.pool.with_connection(|connection| document_source_prompts(connection, document_id))?)
    }

    fn source_processing_instructions_for_user(
        &self,
        document_id: &str,
        user_id: &str,
    ) -> Result<Vec<String>, IntelligenceError> {
        let connection = self.pool.connection()?;
        let mut statement = connection.prepare(
            "SELECT DISTINCT coalesce(si.processing_prompt, '')
             FROM document_curators dc
             LEFT JOIN source_instances si ON si.id=dc.source_instance_id
             WHERE dc.document_id=?1 AND dc.included=1 AND (
               dc.source_instance_id IS NULL OR EXISTS (
                 SELECT 1 FROM source_access sa
                 WHERE sa.source_instance_id=dc.source_instance_id
                   AND (sa.user_id IS NULL OR sa.user_id=?2)
               )
             ) ORDER BY coalesce(si.processing_prompt, '')",
        )?;
        let rows = statement.query_map(params![document_id, user_id], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub async fn process_embedding(&self, document_id: &str) -> Result<(), IntelligenceError> {
        let document = self.load_document(document_id)?;
        let input = format!(
            "{}\n\n{}",
            document.title,
            bounded_text(&document.body_text, 48_000)
        );
        let mut output = self
            .embedding
            .embed(&[EmbeddingInput {
                id: document.id.clone(),
                text: input,
            }])
            .await?;
        let output = output.pop().ok_or_else(|| {
            IntelligenceError::Invalid("embedding provider returned no vector".into())
        })?;
        if output.id != document.id || output.vector.is_empty() || output.vector.len() > 4096 {
            return Err(IntelligenceError::Invalid(
                "embedding provider returned an invalid vector".into(),
            ));
        }
        if output.vector.iter().any(|value| !value.is_finite()) {
            return Err(IntelligenceError::Invalid(
                "embedding vector contains non-finite values".into(),
            ));
        }
        let identity = self.embedding.identity();
        let vector_bytes = encode_vector(&output.vector);
        let stored = self.pool.with_connection(|connection| {
            let transaction = connection.unchecked_transaction()?;
            if !document_matches_current(&transaction, &document)? {
                return Ok(false);
            }
            transaction.execute(
                "INSERT INTO embedding_records(id, provider, model, model_version, dimension,
                 input_checksum, entity_type, entity_id, vector_f32le)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'document', ?7, ?8)
                 ON CONFLICT(provider, model, model_version, input_checksum, entity_type, entity_id)
                 DO UPDATE SET vector_f32le=excluded.vector_f32le, dimension=excluded.dimension,
                 created_at=unixepoch()",
                params![
                    Uuid::new_v4().to_string(),
                    identity.provider,
                    identity.model,
                    identity.version,
                    i64::try_from(output.vector.len()).unwrap_or(i64::MAX),
                    document.input_checksum,
                    document.id,
                    vector_bytes
                ],
            )?;
            transaction.commit()?;
            Ok(true)
        })?;
        if !stored {
            return Ok(());
        }
        clustering::cluster_document(self, &document, &output.vector, &identity)?;
        self.invalidate_recommendations(None)?;
        self.enqueue_preference_refits_for_document(&document.id);
        Ok(())
    }

    pub fn record_feedback(
        &self,
        user_id: &str,
        story_id: &str,
        feedback: FeedbackKind,
        source: &str,
    ) -> Result<String, IntelligenceError> {
        self.record_feedback_with_read(user_id, story_id, feedback, source, false)
    }

    pub fn record_feedback_with_read(
        &self,
        user_id: &str,
        story_id: &str,
        feedback: FeedbackKind,
        source: &str,
        mark_read: bool,
    ) -> Result<String, IntelligenceError> {
        let document_id = self.representative_document_id(user_id, story_id)?;

        let mut connection = self.pool.connection()?;
        let transaction = connection.transaction()?;
        let (mut favorite, mut explicit): (bool, Option<String>) = transaction
            .query_row(
                "SELECT favorite, explicit_feedback FROM user_story_state
                 WHERE user_id = ?1 AND story_id = ?2",
                params![user_id, story_id],
                |row| Ok((row.get::<_, i64>(0)? != 0, row.get(1)?)),
            )
            .optional()?
            .unwrap_or((false, None));
        match feedback {
            FeedbackKind::Like => explicit = Some("like".into()),
            FeedbackKind::Dislike => explicit = Some("dislike".into()),
            FeedbackKind::Favorite => favorite = true,
            FeedbackKind::None => {
                favorite = false;
                explicit = None;
            }
        }
        let event_id = Uuid::new_v4().to_string();
        transaction.execute(
            "INSERT INTO feedback_events(id, user_id, story_id, document_id, feedback, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                event_id,
                user_id,
                story_id,
                document_id,
                feedback.as_str(),
                source
            ],
        )?;
        transaction.execute(
            "INSERT INTO user_story_state(user_id, story_id, favorite, explicit_feedback)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(user_id, story_id) DO UPDATE SET favorite=excluded.favorite,
             explicit_feedback=excluded.explicit_feedback, updated_at=unixepoch()",
            params![user_id, story_id, favorite, explicit],
        )?;
        if mark_read {
            Self::write_read_state(&transaction, user_id, story_id, true)?;
        }
        self.insert_affinity_events(&transaction, user_id, story_id, &document_id, feedback)?;
        transaction.execute(
            "DELETE FROM recommendation_runs WHERE user_id=?1",
            [user_id],
        )?;
        transaction.commit()?;
        drop(connection);

        if matches!(feedback, FeedbackKind::Like | FeedbackKind::Dislike)
            && let Err(error) = self.enqueue_preference_refit_if_due(user_id)
        {
            warn!(error = %error, %user_id, "preference refit could not be queued");
        }
        Ok(event_id)
    }

    pub fn manual_merge(
        &self,
        actor_user_id: &str,
        document_id: &str,
        target_story_id: &str,
    ) -> Result<(), IntelligenceError> {
        clustering::manual_merge(self, actor_user_id, document_id, target_story_id)
    }

    pub fn manual_split(
        &self,
        actor_user_id: &str,
        document_id: &str,
    ) -> Result<String, IntelligenceError> {
        clustering::manual_split(self, actor_user_id, document_id)
    }

    pub fn invalidate_recommendations(
        &self,
        user_id: Option<&str>,
    ) -> Result<usize, IntelligenceError> {
        let changed = self.pool.with_connection(|connection| match user_id {
            Some(user_id) => connection.execute(
                "DELETE FROM recommendation_runs WHERE user_id=?1",
                [user_id],
            ),
            None => connection.execute("DELETE FROM recommendation_runs", []),
        })?;
        Ok(changed)
    }

    pub fn enqueue_reembedding(
        &self,
        document_id: Option<&str>,
    ) -> Result<usize, IntelligenceError> {
        let identity = self.embedding.identity();
        let connection = self.pool.connection()?;
        let mut statement = connection.prepare(
            "SELECT d.id, d.exact_content_hash FROM documents d
             WHERE (?1 IS NULL OR d.id=?1)
               AND NOT EXISTS(
                 SELECT 1 FROM embedding_records er WHERE er.entity_type='document'
                   AND er.entity_id=d.id AND er.provider=?2 AND er.model=?3
                   AND er.model_version=?4 AND er.input_checksum=d.exact_content_hash
               )
             ORDER BY d.created_at LIMIT 1000",
        )?;
        let rows = statement.query_map(
            params![
                document_id,
                identity.provider,
                identity.model,
                identity.version
            ],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?)),
        )?;
        let documents = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        drop(statement);
        drop(connection);
        for (document_id, checksum) in &documents {
            let checksum = checksum
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            self.jobs.enqueue(
                JobKind::GenerateEmbedding,
                &serde_json::to_value(DocumentJobPayload {
                    document_id: document_id.clone(),
                })?,
                EnqueueOptions {
                    idempotency_key: Some(format!(
                        "GenerateEmbedding:{document_id}:{}:{}:{}:{checksum}",
                        identity.provider, identity.model, identity.version
                    )),
                    ..Default::default()
                },
            )?;
        }
        Ok(documents.len())
    }

    fn insert_affinity_events(
        &self,
        transaction: &rusqlite::Transaction<'_>,
        user_id: &str,
        story_id: &str,
        document_id: &str,
        feedback: FeedbackKind,
    ) -> rusqlite::Result<()> {
        let base = match feedback {
            FeedbackKind::Like => 1.0,
            FeedbackKind::Dislike => -1.0,
            FeedbackKind::Favorite => 2.0,
            FeedbackKind::None => 0.0,
        };
        if base == 0.0 {
            return Ok(());
        }
        let (publisher, curated): (Option<String>, bool) = transaction.query_row(
            "SELECT d.publisher, EXISTS(SELECT 1 FROM document_curators dc
             WHERE dc.document_id = d.id AND dc.included=1 AND dc.collection_entry_id IS NOT NULL
               AND (dc.source_instance_id IS NULL OR EXISTS (
                 SELECT 1 FROM source_access sa WHERE sa.source_instance_id=dc.source_instance_id
                   AND (sa.user_id IS NULL OR sa.user_id=?2))))
             FROM documents d WHERE d.id = ?1",
            params![document_id, user_id],
            |row| Ok((row.get(0)?, row.get::<_, i64>(1)? != 0)),
        )?;
        let signal = feedback.as_str();
        if let Some(publisher) = publisher {
            insert_affinity(
                transaction,
                user_id,
                "publisher",
                &publisher,
                signal,
                if curated { base * 0.25 } else { base },
                story_id,
            )?;
        }
        let mut statement = transaction.prepare(
            "SELECT curator_id, source_instance_id FROM document_curators
             WHERE document_id = ?1 AND included=1 AND (source_instance_id IS NULL OR EXISTS (
               SELECT 1 FROM source_access sa WHERE sa.source_instance_id=document_curators.source_instance_id
                 AND (sa.user_id IS NULL OR sa.user_id=?2)))",
        )?;
        let rows = statement.query_map(params![document_id, user_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        })?;
        for row in rows {
            let (curator, source_id) = row?;
            insert_affinity(
                transaction,
                user_id,
                "curator",
                &curator,
                signal,
                base,
                story_id,
            )?;
            if let Some(source_id) = source_id {
                insert_affinity(
                    transaction,
                    user_id,
                    "source",
                    &source_id,
                    signal,
                    base,
                    story_id,
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn load_document(
        &self,
        document_id: &str,
    ) -> Result<StoredDocument, IntelligenceError> {
        let document = self
            .pool
            .with_connection(|connection| {
                connection
                    .query_row(
                        "SELECT id, visibility_scope, title, body_text, author, publisher,
                         canonical_url, language, published_at, exact_content_hash,
                         EXISTS (SELECT 1 FROM media WHERE document_id=?1 AND media_kind='image'
                            AND url LIKE 'https://%' AND coalesce(width,320)>=120 AND coalesce(height,180)>=80)
                         FROM documents WHERE id = ?1",
                        [document_id],
                        |row| {
                            Ok(StoredDocument {
                                id: row.get(0)?,
                                visibility_scope: row.get(1)?,
                                title: row.get(2)?,
                                body_text: row.get(3)?,
                                author: row.get(4)?,
                                publisher: row.get(5)?,
                                canonical_url: row.get(6)?,
                                language: row.get(7)?,
                                published_at: row.get(8)?,
                                input_checksum: row.get(9)?,
                                has_image: row.get(10)?,
                            })
                        },
                    )
                    .optional()
            })?
            .ok_or(IntelligenceError::NotFound)?;
        Ok(document)
    }
}

fn normalize_topics(topics: Vec<rill_model_api::TopicTag>) -> Vec<rill_model_api::TopicTag> {
    let mut seen = std::collections::HashSet::new();
    topics
        .into_iter()
        .filter_map(|topic| {
            let label = topic
                .label
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            (label.chars().count() >= 2
                && label.chars().count() <= 40
                && topic.confidence.is_finite()
                && (0.0..=1.0).contains(&topic.confidence)
                && seen.insert(label.clone()))
            .then_some(rill_model_api::TopicTag {
                label,
                confidence: topic.confidence,
            })
        })
        .take(8)
        .collect()
}
