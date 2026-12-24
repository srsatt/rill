#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PushDigest {
    pub id: Option<String>,
    pub title: Option<String>,
    pub published_at: Option<i64>,
    #[serde(default)]
    pub metadata: Value,
    pub items: Vec<PushItem>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PushItem {
    pub url: String,
    pub title: Option<String>,
    pub commentary: Option<String>,
    pub content: Option<String>,
}

impl IngestionService {
    pub fn create_push_source(
        &self,
        user_id: &str,
        name: &str,
        prompt: &str,
        token_hash: &[u8],
    ) -> Result<String, IngestionError> {
        self.create_push_source_with_delivery(user_id, name, prompt, token_hash, DeliveryMode::Auto)
    }

    pub fn create_push_source_with_delivery(
        &self, user_id: &str, name: &str, prompt: &str, token_hash: &[u8], delivery: DeliveryMode,
    ) -> Result<String, IngestionError> {
        let name = name.trim();
        let prompt = prompt.trim();
        if name.is_empty()
            || name.chars().count() > 200
            || prompt.chars().count() > 4000
            || token_hash.len() != 32
        {
            return Err(IngestionError::Invalid("invalid push source".into()));
        }
        let id = Uuid::new_v4().to_string();
        let mut connection = self.pool.connection()?;
        let transaction = connection.transaction()?;
        transaction.execute("INSERT INTO source_definitions(id,kind,display_name,built_in) VALUES ('builtin:push','push','Push',1) ON CONFLICT(kind) DO NOTHING", [])?;
        transaction.execute("INSERT INTO source_instances(id,definition_id,owner_user_id,name,visibility,visibility_scope,config_json,audience,processing_prompt,delivery_mode) VALUES (?1,'builtin:push',?2,?3,'private',?4,'{}','owner',?5,?6)", params![id,user_id,name,format!("user:{user_id}"),prompt,delivery.as_str()])?;
        transaction.execute(
            "INSERT INTO source_subscriptions(user_id,source_instance_id) VALUES (?1,?2)",
            params![user_id, id],
        )?;
        transaction.execute(
            "INSERT INTO push_source_tokens(source_instance_id,token_hash) VALUES (?1,?2)",
            params![id, token_hash],
        )?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn push_token_hash(&self, source_id: &str) -> Result<Option<Vec<u8>>, IngestionError> {
        Ok(self.pool.with_connection(|connection| connection.query_row(
            "SELECT pt.token_hash FROM push_source_tokens pt JOIN source_instances si ON si.id=pt.source_instance_id JOIN users u ON u.id=si.owner_user_id WHERE si.id=?1 AND si.enabled=1 AND u.disabled=0",
            [source_id], |row| row.get(0)).optional())?)
    }

    pub fn ingest_push_digest(
        &self,
        source_id: &str,
        digest: &PushDigest,
    ) -> Result<usize, IngestionError> {
        if digest.items.is_empty()
            || digest.items.len() > self.collection_policy.maximum_fan_out
            || digest
                .id
                .as_ref()
                .is_some_and(|id| id.trim().is_empty() || id.len() > 256)
            || digest
                .title
                .as_ref()
                .is_some_and(|title| title.len() > 4096)
        {
            return Err(IngestionError::Invalid("invalid digest".into()));
        }
        let mut seen = std::collections::HashSet::new();
        let mut entries = Vec::with_capacity(digest.items.len());
        for (ordinal, item) in digest.items.iter().enumerate() {
            if item.url.len() > 2048
                || item.title.as_ref().is_some_and(|v| v.len() > 4096)
                || item.commentary.as_ref().is_some_and(|v| v.len() > 65536)
                || item.content.as_ref().is_some_and(|v| v.len() > 1_000_000)
            {
                return Err(IngestionError::Invalid("push item is too large".into()));
            }
            let url = canonicalize_url(&item.url)
                .map_err(|_| IngestionError::Invalid("invalid item URL".into()))?;
            if !seen.insert(url.clone()) {
                return Err(IngestionError::Invalid("duplicate item URL".into()));
            }
            entries.push(rill_domain::CollectionEntryCandidate {
                url,
                title_hint: item.title.clone(),
                commentary: item.commentary.clone(),
                author_hint: None,
                published_at_hint: None,
                ordinal,
                confidence: 1.0,
            });
        }
        let (visibility, _) = self.source_identity(source_id)?;
        if let Some(id) = &digest.id {
            let hash = Sha256::digest(serde_json::to_vec(digest)?);
            let connection = self.pool.connection()?;
            connection.execute("INSERT INTO push_digest_receipts(source_instance_id,digest_id,content_hash) VALUES (?1,?2,?3) ON CONFLICT DO NOTHING", params![source_id,id,hash.as_slice()])?;
            let stored: Vec<u8> = connection.query_row("SELECT content_hash FROM push_digest_receipts WHERE source_instance_id=?1 AND digest_id=?2", params![source_id,id], |row| row.get(0))?;
            if stored.as_slice() != hash.as_slice() {
                return Err(IngestionError::Invalid(
                    "digest ID is already used by different content".into(),
                ));
            }
        }
        let external_id = match &digest.id {
            Some(id) => format!("push:{source_id}:{id}"),
            None => format!(
                "push:{source_id}:{:x}",
                Sha256::digest(serde_json::to_vec(digest)?)
            ),
        };
        let parent = RawSourceItem {
            external_id,
            item_kind: "push-digest".into(),
            title: digest.title.clone(),
            body_text: None,
            body_html: None,
            author: None,
            source_url: None,
            published_at: digest.published_at,
            edited_at: None,
            deleted_at: None,
            external_urls: vec![],
            media: vec![],
            metadata: digest.metadata.clone(),
        };
        let raw_id = self.upsert_raw_item(source_id, &visibility, &parent)?;
        self.store_collection(CollectionStorage {
            source_id,
            raw_id: &raw_id,
            parent: &parent,
            confidence: 1.0,
            entries: &entries,
            display_policy: ParentDisplayPolicy::ChildrenOnly,
            diagnostics: &json!({}),
            parser_kind: "push",
            parser_version: "1",
            extraction_method: "push",
        })?;
        for (entry, item) in entries.iter().zip(&digest.items) {
            let identity = derived_identity(&parent.external_id, &entry.url)
                .map_err(IngestionError::Invalid)?;
            let payload = ProcessDerivedPayload {
                source_instance_id: source_id.into(),
                parent_raw_item_id: raw_id.clone(),
                target_url: entry.url.clone(),
                derived_identity: identity.clone(),
            };
            if let Some(content) = item.content.as_deref().filter(|v| !v.trim().is_empty()) {
                let raw = RawSourceItem {
                    external_id: identity,
                    item_kind: "derived-article".into(),
                    title: item.title.clone(),
                    body_text: Some(content.into()),
                    body_html: None,
                    author: None,
                    source_url: Some(entry.url.clone()),
                    published_at: digest.published_at,
                    edited_at: None,
                    deleted_at: None,
                    external_urls: vec![],
                    media: vec![],
                    metadata: json!({}),
                };
                let document = normalize_feed_item(&raw, &visibility)?
                    .ok_or_else(|| IngestionError::Invalid("empty content".into()))?;
                let article = ExtractedArticle {
                    content_checksum: content_checksum(&document.title, &document.body_text),
                    document,
                    images: vec![],
                };
                self.process_derived_article_inner(&payload, &article, false)?;
            } else {
                self.jobs.enqueue(
                    JobKind::ProcessDerivedItem,
                    &serde_json::to_value(&payload)?,
                    EnqueueOptions {
                        idempotency_key: Some(format!("ProcessDerivedItem:{identity}")),
                        ..Default::default()
                    },
                )?;
            }
        }
        self.record_poll_success(source_id, None)?;
        Ok(entries.len())
    }
}
