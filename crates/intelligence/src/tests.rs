#[cfg(test)]
mod tests {
    use super::*;
    use rill_dedup::{CuratorProvenance, DedupService};
    use rill_model_api::{
        ExtractiveSummaryProvider, FeatureHashEmbeddingProvider, ModelError, ModelHealth,
        ModelIdentity, RankRequest, RankResponse, RecommendationFeedbackEvent,
        RecommendationProvider, SummaryProvider, SummaryRequest, SummaryResponse, TopicTag,
    };

    struct FailingRecommendation;

    struct SourceInstructionSummary;

    struct UserInstructionSummary;
    struct ScheduleSummary;

    #[async_trait::async_trait]
    impl SummaryProvider for ScheduleSummary {
        fn identity(&self) -> ModelIdentity { ModelIdentity { provider: "fixture".into(), model: "schedule".into(), version: "1".into() } }
        async fn summarize(&self, request: SummaryRequest) -> Result<SummaryResponse, ModelError> {
            Ok(SummaryResponse { presentation: None, text: if request.text == "morning" { "0 8 * * *" } else { "not a cron schedule" }.into(), tags: vec![], include: true })
        }
        async fn health(&self) -> Result<ModelHealth, ModelError> { Ok(ModelHealth { ready: true, detail: "ready".into() }) }
    }

    struct ReverseRecommendation(Arc<std::sync::atomic::AtomicUsize>, Arc<tokio::sync::Notify>);
    #[async_trait::async_trait]
    impl RecommendationProvider for ReverseRecommendation {
        fn identity(&self) -> ModelIdentity { ModelIdentity { provider: "fixture".into(), model: "reverse".into(), version: "1".into() } }
        async fn rank(&self, request: RankRequest) -> Result<RankResponse, ModelError> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.1.notified().await;
            assert!(request.user_key.is_empty());
            Ok(RankResponse { request_id: "fixture".into(), ranked: request.candidates.into_iter().rev().map(|candidate| rill_model_api::RankedCandidate { story_id: candidate.story_id, score: 0.9, features: Default::default() }).collect() })
        }
        async fn submit_feedback(&self, _: &[RecommendationFeedbackEvent]) -> Result<(), ModelError> { Ok(()) }
        async fn health(&self) -> Result<ModelHealth, ModelError> { Ok(ModelHealth { ready: true, detail: "ready".into() }) }
    }

    #[async_trait::async_trait]
    impl SummaryProvider for SourceInstructionSummary {
        fn identity(&self) -> ModelIdentity {
            ModelIdentity {
                provider: "test".into(),
                model: "source-instructions".into(),
                version: "1".into(),
            }
        }

        async fn summarize(&self, request: SummaryRequest) -> Result<SummaryResponse, ModelError> {
            let include = !request
                .custom_instruction
                .as_deref()
                .unwrap_or_default()
                .contains("Remove product launches");
            Ok(SummaryResponse {
                presentation: None,
                text: "Processed summary.".into(),
                tags: vec![TopicTag { label: "technology".into(), confidence: 0.9 }],
                include,
            })
        }

        async fn health(&self) -> Result<ModelHealth, ModelError> {
            Ok(ModelHealth { ready: true, detail: "ready".into() })
        }
    }

    #[async_trait::async_trait]
    impl SummaryProvider for UserInstructionSummary {
        fn identity(&self) -> ModelIdentity {
            ModelIdentity {
                provider: "test".into(),
                model: "user-instructions".into(),
                version: "1".into(),
            }
        }

        async fn summarize(&self, request: SummaryRequest) -> Result<SummaryResponse, ModelError> {
            let instruction = request.custom_instruction.unwrap_or_default();
            let include = !instruction.contains("Exclude procurement");
            let text = if instruction.contains("Write the summary in Russian.") {
                "Русское изложение."
            } else if instruction.contains("Translate German into English") {
                "Translated presentation."
            } else if instruction.is_empty() {
                "Default presentation."
            } else {
                "Filtered presentation."
            };
            Ok(SummaryResponse {
                presentation: Some(serde_json::json!({"version":1,"card":{"kind":"text","text":text}})),
                text: text.into(),
                tags: vec![TopicTag {
                    label: "technology".into(),
                    confidence: 0.9,
                }],
                include,
            })
        }

        async fn health(&self) -> Result<ModelHealth, ModelError> {
            Ok(ModelHealth {
                ready: true,
                detail: "ready".into(),
            })
        }
    }

    #[async_trait::async_trait]
    impl RecommendationProvider for FailingRecommendation {
        fn identity(&self) -> ModelIdentity {
            ModelIdentity {
                provider: "test".into(),
                model: "always-fails".into(),
                version: "1".into(),
            }
        }

        async fn rank(&self, _: RankRequest) -> Result<RankResponse, ModelError> {
            Err(ModelError::Unavailable("fixture outage".into()))
        }

        async fn submit_feedback(
            &self,
            _: &[RecommendationFeedbackEvent],
        ) -> Result<(), ModelError> {
            Err(ModelError::Unavailable("fixture outage".into()))
        }

        async fn health(&self) -> Result<ModelHealth, ModelError> {
            Ok(ModelHealth {
                ready: false,
                detail: "fixture outage".into(),
            })
        }
    }

    fn service() -> (DbPool, IntelligenceService, String, String) {
        let pool = DbPool::open_in_memory().unwrap();
        service_with_pool(pool)
    }

    fn service_with_pool(pool: DbPool) -> (DbPool, IntelligenceService, String, String) {
        let connection = pool.connection().unwrap();
        let user_id = Uuid::new_v4().to_string();
        connection
            .execute(
                "INSERT INTO users(id, username, role) VALUES (?1, 'reader', 'user')",
                [&user_id],
            )
            .unwrap();
        drop(connection);
        let document = rill_domain_fixture();
        let result = DedupService::new(pool.clone())
            .upsert_document(
                &document,
                &CuratorProvenance {
                    curator_kind: "source".into(),
                    curator_id: "feed".into(),
                    source_instance_id: None,
                    raw_item_id: None,
                    collection_entry_id: None,
                },
            )
            .unwrap();
        let service = IntelligenceService::new(
            pool.clone(),
            Arc::new(FeatureHashEmbeddingProvider::new(32).unwrap()),
            Arc::new(ExtractiveSummaryProvider),
            None,
        );
        (pool, service, user_id, result.document_id)
    }

    fn story_id(pool: &DbPool, document_id: &str) -> String {
        pool.with_connection(|connection| {
            connection.query_row(
                "SELECT story_id FROM story_memberships WHERE document_id=?1",
                [document_id],
                |row| row.get(0),
            )
        })
        .unwrap()
    }

    fn rill_domain_fixture() -> rill_domain::NormalizedDocument {
        rill_domain::NormalizedDocument {
            visibility_scope: "public".into(),
            title: "Germany changes public software procurement".into(),
            body_text: "Germany approved a new public software procurement rule on Tuesday. The first office-suite migrations begin in October and include open document formats.".into(),
            sanitized_html: None,
            author: Some("Reporter".into()),
            publisher: Some("example.test".into()),
            canonical_url: Some("https://example.test/article".into()),
            links: Vec::new(),
            language: Some("en".into()),
            published_at: Some(unix_now()),
        }
    }

    fn variant_fixture(
        visibility_scope: &str,
        publisher: &str,
        title: &str,
        url: &str,
    ) -> rill_domain::NormalizedDocument {
        rill_domain::NormalizedDocument {
            visibility_scope: visibility_scope.into(),
            title: title.into(),
            body_text: format!(
                "{title}. This independently reported variant contains enough readable article text for representative selection."
            ),
            sanitized_html: Some(format!("<p>{title}</p>")),
            author: Some("Another reporter".into()),
            publisher: Some(publisher.into()),
            canonical_url: Some(url.into()),
            links: Vec::new(),
            language: Some("en".into()),
            published_at: Some(unix_now()),
        }
    }

    #[tokio::test]
    async fn reader_summary_language_is_saved_per_profile() {
        let (pool, _, user_id, document_id) = service();
        let service = IntelligenceService::new(pool.clone(), Arc::new(FeatureHashEmbeddingProvider::new(32).unwrap()), Arc::new(UserInstructionSummary), None);
        let other_user = Uuid::new_v4().to_string();
        pool.with_connection(|connection| connection.execute("INSERT INTO users(id, username, role) VALUES (?1, 'other-reader', 'user')", [&other_user])).unwrap();
        let mut preferences = service.user_preferences(&user_id).unwrap();
        preferences.summary_language = "Russian".into();
        service.update_user_preferences(&user_id, &preferences).unwrap();
        assert_eq!(service.user_preferences(&user_id).unwrap().summary_language, "Russian");
        assert_eq!(service.user_preferences(&other_user).unwrap().summary_language, "");
        service.process_summary(&document_id).await.unwrap();
        let text: String = pool.with_connection(|connection| connection.query_row(
            "SELECT summary_text FROM user_document_presentations WHERE user_id=?1 AND document_id=?2",
            params![user_id, document_id], |row| row.get(0)
        )).unwrap();
        assert_eq!(text, "Русское изложение.");
        let card: String = pool.with_connection(|db| db.query_row(
            "SELECT json_extract(card_json,'$.card.text') FROM user_document_presentations WHERE user_id=?1 AND document_id=?2",
            params![user_id, document_id], |row| row.get(0)
        )).unwrap();
        assert_eq!(card, text);
        pool.with_connection(|db| db.execute_batch(r#"
            INSERT INTO source_instances(id,definition_id,name,visibility,visibility_scope,audience,card_types)
                VALUES ('feed','builtin:telegram','News','public','public','global','["markdown"]');
            UPDATE document_curators SET source_instance_id='feed' WHERE curator_id='feed';
        "#)).unwrap();
        service.process_summary(&document_id).await.unwrap();
        let suppressed: bool = pool.with_connection(|db| db.query_row(
            "SELECT p.card_json IS NULL AND s.card_json IS NULL AND p.summary_text=?3
             FROM user_document_presentations p JOIN summaries s ON s.entity_id=p.document_id
             WHERE p.user_id=?1 AND p.document_id=?2",
            params![user_id, document_id, text], |row| row.get(0)
        )).unwrap();
        assert!(suppressed);
    }

    #[tokio::test]
    async fn disabled_source_uses_local_excerpt_instead_of_ai_summary() {
        let pool = DbPool::open_in_memory().unwrap();
        pool.with_connection(|connection| connection.execute_batch(
            "INSERT INTO source_definitions(id,kind,display_name) VALUES ('fixture:rss','fixture-rss','Fixture');
             INSERT INTO source_instances(id,definition_id,name,visibility,visibility_scope,audience,summary_enabled)
             VALUES ('feed','fixture:rss','Feed','public','public','global',0);"
        )).unwrap();
        let document_id = DedupService::new(pool.clone()).upsert_document(&rill_domain_fixture(), &CuratorProvenance {
            curator_kind: "source".into(), curator_id: "feed".into(), source_instance_id: Some("feed".into()), raw_item_id: None, collection_entry_id: None,
        }).unwrap().document_id;
        let service = IntelligenceService::new(pool.clone(), Arc::new(FeatureHashEmbeddingProvider::new(32).unwrap()), Arc::new(UserInstructionSummary), None);
        service.process_summary(&document_id).await.unwrap();
        let provider: String = pool.with_connection(|connection| connection.query_row(
            "SELECT provider FROM summaries WHERE entity_id=?1", [&document_id], |row| row.get(0)
        )).unwrap();
        assert_eq!(provider, "rill-local");
    }

    #[tokio::test]
    async fn persists_summary_and_embedding_with_model_identity() {
        let (pool, service, _, document_id) = service();
        service.process_summary(&document_id).await.unwrap();
        service.process_embedding(&document_id).await.unwrap();
        let connection = pool.connection().unwrap();
        let summaries: i64 = connection
            .query_row("SELECT count(*) FROM summaries", [], |row| row.get(0))
            .unwrap();
        let topics: i64 = connection
            .query_row("SELECT count(*) FROM document_topics", [], |row| row.get(0))
            .unwrap();
        let embeddings: i64 = connection
            .query_row("SELECT count(*) FROM embedding_records", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!((summaries, topics, embeddings), (1, 6, 1));
    }

    #[tokio::test]
    async fn decision_topics_are_cached_and_private_documents_stay_local() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 16384];
            assert!(stream.read(&mut request).unwrap() > 0);
            let answers = ["technology", "ai", "world", "science", "business", "culture", "health", "environment"].iter().map(|name| serde_json::json!({"type":"predicate","name":name,"probability":if *name == "world" {0.9} else {0.1}})).collect::<Vec<_>>();
            let body = serde_json::json!({"model":"gpt-6-luna","answers":answers,"usage":{"input_tokens":42}}).to_string();
            write!(stream, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", body.len(), body).unwrap();
        });
        let (pool, service, _, document_id) = service();
        let config = rill_model_api::HttpProviderConfig::new(
            ModelIdentity { provider: "fixture".into(), model: "gpt-6-luna".into(), version: "1".into() },
            url::Url::parse(&format!("http://{address}/v1/")).unwrap(),
        );
        let service = service.configure_decisions(Some(Arc::new(DecisionsProvider::new(config).unwrap())), None, false);
        service.process_summary(&document_id).await.unwrap();
        server.join().unwrap();
        service.process_summary(&document_id).await.unwrap();
        let (count, tokens, topic): (i64, i64, String) = pool.with_connection(|connection| {
            connection.query_row("SELECT count(*), max(input_tokens), (SELECT topic FROM document_topics WHERE document_id=?1 AND provider='fixture:decisions') FROM decision_audit WHERE document_id=?1", [&document_id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)))
        }).unwrap();
        assert_eq!((count, tokens, topic.as_str()), (1, 42, "world"));
        pool.with_connection(|connection| connection.execute("UPDATE documents SET visibility_scope='user:private' WHERE id=?1", [&document_id])).unwrap();
        assert!(service.classify_document(&service.load_document(&document_id).unwrap(), "private", None).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn decision_cache_invalidates_when_article_body_changes() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 16384];
                assert!(stream.read(&mut request).unwrap() > 0);
                let answers = ["technology", "ai", "world", "science", "business", "culture", "health", "environment"].iter().map(|name| serde_json::json!({"type":"predicate","name":name,"probability":0.5})).collect::<Vec<_>>();
                let body = serde_json::json!({"model":"gpt-6-luna","answers":answers,"usage":{"input_tokens":42}}).to_string();
                write!(stream, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", body.len(), body).unwrap();
            }
        });
        let (pool, service, _, document_id) = service();
        let mut config = rill_model_api::HttpProviderConfig::new(ModelIdentity { provider: "fixture".into(), model: "gpt-6-luna".into(), version: "1".into() }, url::Url::parse(&format!("http://{address}/v1/")).unwrap());
        config.timeout = std::time::Duration::from_secs(2);
        let service = service.configure_decisions(Some(Arc::new(DecisionsProvider::new(config).unwrap())), None, false);
        service.process_summary(&document_id).await.unwrap();
        pool.with_connection(|connection| connection.execute("UPDATE documents SET body_text=body_text || ' The extracted article adds a substantially different detail.' WHERE id=?1", [&document_id])).unwrap();
        service.process_summary(&document_id).await.unwrap();
        let count: i64 = pool.with_connection(|connection| connection.query_row("SELECT count(*) FROM decision_audit WHERE document_id=?1", [&document_id], |row| row.get(0))).unwrap();
        assert_eq!(count, 2);
        server.join().unwrap();
    }

    #[tokio::test]
    async fn stale_decision_does_not_replace_newer_article_results() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (ready_send, ready_recv) = std::sync::mpsc::channel();
        let (continue_send, continue_recv) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 16384];
            assert!(stream.read(&mut request).unwrap() > 0);
            ready_send.send(()).unwrap();
            continue_recv.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            let answers = ["technology", "ai", "world", "science", "business", "culture", "health", "environment"].iter().map(|name| serde_json::json!({"type":"predicate","name":name,"probability":0.5})).collect::<Vec<_>>();
            let body = serde_json::json!({"model":"gpt-6-luna","answers":answers,"usage":{"input_tokens":42}}).to_string();
            write!(stream, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", body.len(), body).unwrap();
        });
        let (pool, service, _, document_id) = service();
        let mut config = rill_model_api::HttpProviderConfig::new(ModelIdentity { provider: "fixture".into(), model: "gpt-6-luna".into(), version: "1".into() }, url::Url::parse(&format!("http://{address}/v1/")).unwrap());
        config.timeout = std::time::Duration::from_secs(5);
        let service = service.configure_decisions(Some(Arc::new(DecisionsProvider::new(config).unwrap())), None, false);
        let task_document = document_id.clone();
        let processing = tokio::spawn(async move { service.process_summary(&task_document).await });
        tokio::task::spawn_blocking(move || ready_recv.recv_timeout(std::time::Duration::from_secs(5)).unwrap()).await.unwrap();
        pool.with_connection(|connection| connection.execute("UPDATE documents SET body_text=body_text || ' A later article revision changes the story.' WHERE id=?1", [&document_id])).unwrap();
        continue_send.send(()).unwrap();
        processing.await.unwrap().unwrap();
        server.join().unwrap();
        let count: i64 = pool.with_connection(|connection| connection.query_row("SELECT count(*) FROM document_topics WHERE document_id=?1 AND provider='fixture:decisions'", [&document_id], |row| row.get(0))).unwrap();
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn stale_embedding_does_not_replace_newer_article_results() {
        struct PausedEmbedding {
            ready: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
            resume: Arc<tokio::sync::Notify>,
        }
        #[async_trait::async_trait]
        impl EmbeddingProvider for PausedEmbedding {
            fn identity(&self) -> ModelIdentity {
                ModelIdentity { provider: "fixture".into(), model: "paused".into(), version: "1".into() }
            }
            async fn embed(&self, input: &[EmbeddingInput]) -> Result<Vec<rill_model_api::EmbeddingOutput>, ModelError> {
                self.ready.lock().unwrap().take().unwrap().send(()).unwrap();
                self.resume.notified().await;
                Ok(vec![rill_model_api::EmbeddingOutput { id: input[0].id.clone(), vector: vec![0.5, 0.5] }])
            }
            async fn health(&self) -> Result<ModelHealth, ModelError> {
                Ok(ModelHealth { ready: true, detail: "ready".into() })
            }
        }
        let (pool, _, _, document_id) = service();
        let (ready_send, ready_recv) = tokio::sync::oneshot::channel();
        let resume = Arc::new(tokio::sync::Notify::new());
        let embedding = Arc::new(PausedEmbedding { ready: std::sync::Mutex::new(Some(ready_send)), resume: resume.clone() });
        let service = IntelligenceService::new(pool.clone(), embedding, Arc::new(ExtractiveSummaryProvider), None);
        let task_document = document_id.clone();
        let processing = tokio::spawn(async move { service.process_embedding(&task_document).await });
        ready_recv.await.unwrap();
        pool.with_connection(|connection| connection.execute("UPDATE documents SET body_text=body_text || ' A later article revision changes the story.' WHERE id=?1", [&document_id])).unwrap();
        resume.notify_one();
        processing.await.unwrap().unwrap();
        let count: i64 = pool.with_connection(|connection| connection.query_row("SELECT count(*) FROM embedding_records WHERE entity_id=?1", [&document_id], |row| row.get(0))).unwrap();
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn stale_decision_does_not_override_changed_reader_instructions() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (ready_send, ready_recv) = std::sync::mpsc::channel();
        let (continue_send, continue_recv) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            for attempt in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 16384];
                assert!(stream.read(&mut request).unwrap() > 0);
                if attempt == 1 {
                    ready_send.send(()).unwrap();
                    continue_recv.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
                }
                let mut answers = ["technology", "ai", "world", "science", "business", "culture", "health", "environment"].iter().map(|name| serde_json::json!({"type":"predicate","name":name,"probability":0.5})).collect::<Vec<_>>();
                if attempt == 1 { answers.push(serde_json::json!({"type":"predicate","name":"exclude","probability":0.99})); }
                let body = serde_json::json!({"model":"gpt-6-luna","answers":answers,"usage":{"input_tokens":42}}).to_string();
                write!(stream, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", body.len(), body).unwrap();
            }
        });
        let (pool, _, user_id, document_id) = service();
        let mut config = rill_model_api::HttpProviderConfig::new(ModelIdentity { provider: "fixture".into(), model: "gpt-6-luna".into(), version: "1".into() }, url::Url::parse(&format!("http://{address}/v1/")).unwrap());
        config.timeout = std::time::Duration::from_secs(5);
        let service = IntelligenceService::new(pool.clone(), Arc::new(FeatureHashEmbeddingProvider::new(32).unwrap()), Arc::new(UserInstructionSummary), None)
            .configure_decisions(Some(Arc::new(DecisionsProvider::new(config).unwrap())), Some(0.1), false);
        service.update_user_preferences(&user_id, &UserPreferences { ai_free_mode: false, stream_membership_mode: "multiple".into(), font_family: "sans".into(), processing_prompt: "Exclude procurement".into(), summary_language: String::new() }).unwrap();
        let task_document = document_id.clone();
        let processing = tokio::spawn(async move { service.process_summary(&task_document).await });
        tokio::task::spawn_blocking(move || ready_recv.recv_timeout(std::time::Duration::from_secs(5)).unwrap()).await.unwrap();
        pool.with_connection(|connection| {
            connection.execute("UPDATE user_product_state SET processing_prompt='Include procurement' WHERE user_id=?1", [&user_id])?;
            connection.execute("INSERT INTO user_document_presentations(user_id,document_id,input_checksum,included,summary_text,provider,model,model_version) SELECT ?1,id,exact_content_hash,1,'New presentation','fixture','model','1' FROM documents WHERE id=?2", params![&user_id,&document_id])?;
            Ok::<_, rusqlite::Error>(())
        }).unwrap();
        continue_send.send(()).unwrap();
        processing.await.unwrap().unwrap();
        server.join().unwrap();
        let presentation: (bool, String) = pool.with_connection(|connection| connection.query_row("SELECT included,summary_text FROM user_document_presentations WHERE user_id=?1 AND document_id=?2", params![&user_id,&document_id], |row| Ok((row.get(0)?,row.get(1)?)))).unwrap();
        assert_eq!(presentation, (true, "New presentation".into()));
    }

    #[tokio::test]
    async fn stale_decision_does_not_override_changed_source_instructions() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (ready_send, ready_recv) = std::sync::mpsc::channel();
        let (continue_send, continue_recv) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 16384];
            assert!(stream.read(&mut request).unwrap() > 0);
            ready_send.send(()).unwrap();
            continue_recv.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            let mut answers = ["technology", "ai", "world", "science", "business", "culture", "health", "environment"].iter().map(|name| serde_json::json!({"type":"predicate","name":name,"probability":0.5})).collect::<Vec<_>>();
            answers.push(serde_json::json!({"type":"predicate","name":"exclude","probability":0.99}));
            let body = serde_json::json!({"model":"gpt-6-luna","answers":answers,"usage":{"input_tokens":42}}).to_string();
            write!(stream, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", body.len(), body).unwrap();
        });
        let pool = DbPool::open_in_memory().unwrap();
        pool.with_connection(|connection| {
            connection.execute_batch("INSERT INTO source_definitions(id,kind,display_name) VALUES ('fixture:rss','fixture-rss','Fixture RSS'); INSERT INTO source_instances(id,definition_id,name,visibility,visibility_scope,processing_prompt,audience) VALUES ('feed','fixture:rss','Feed','public','public','Remove product launches','global');")?;
            Ok::<_, rusqlite::Error>(())
        }).unwrap();
        let document_id = DedupService::new(pool.clone()).upsert_document(&rill_domain_fixture(), &CuratorProvenance { curator_kind: "source".into(), curator_id: "feed".into(), source_instance_id: Some("feed".into()), raw_item_id: None, collection_entry_id: None }).unwrap().document_id;
        let mut config = rill_model_api::HttpProviderConfig::new(ModelIdentity { provider: "fixture".into(), model: "gpt-6-luna".into(), version: "1".into() }, url::Url::parse(&format!("http://{address}/v1/")).unwrap());
        config.timeout = std::time::Duration::from_secs(5);
        let service = IntelligenceService::new(pool.clone(), Arc::new(FeatureHashEmbeddingProvider::new(32).unwrap()), Arc::new(SourceInstructionSummary), None)
            .configure_decisions(Some(Arc::new(DecisionsProvider::new(config).unwrap())), Some(0.1), false);
        let task_document = document_id.clone();
        let processing = tokio::spawn(async move { service.process_summary(&task_document).await });
        tokio::task::spawn_blocking(move || ready_recv.recv_timeout(std::time::Duration::from_secs(5)).unwrap()).await.unwrap();
        pool.with_connection(|connection| connection.execute("UPDATE source_instances SET processing_prompt='' WHERE id='feed'", [])).unwrap();
        continue_send.send(()).unwrap();
        processing.await.unwrap().unwrap();
        server.join().unwrap();
        let included: bool = pool.with_connection(|connection| connection.query_row("SELECT included FROM document_curators WHERE document_id=?1 AND source_instance_id='feed'", [&document_id], |row| row.get(0))).unwrap();
        assert!(included);
    }

    #[tokio::test]
    async fn decision_filters_are_scoped_to_each_reader() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for _ in 0..4 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                loop {
                    let length = stream.read(&mut buffer).unwrap();
                    request.extend_from_slice(&buffer[..length]);
                    if let Some(end) = request.windows(4).position(|part| part == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&request[..end]);
                        let body_length = headers.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length: ").and_then(|value| value.parse::<usize>().ok())).unwrap();
                        if request.len() >= end + 4 + body_length { break; }
                    }
                    assert!(length > 0);
                }
                let request = String::from_utf8(request).unwrap();
                let mut answers = ["technology", "ai", "world", "science", "business", "culture", "health", "environment"].iter().map(|name| serde_json::json!({"type":"predicate","name":name,"probability":0.5})).collect::<Vec<_>>();
                if request.contains("\"name\":\"exclude\"") {
                    answers.push(serde_json::json!({"type":"predicate","name":"exclude","probability":if request.contains("Exclude procurement") {0.99} else if request.contains("Boundary instruction") {0.9} else {0.01}}));
                }
                let body = serde_json::json!({"model":"gpt-6-luna","answers":answers,"usage":{"input_tokens":42}}).to_string();
                write!(stream, "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", body.len(), body).unwrap();
            }
        });
        let (pool, service, first, document_id) = service();
        let second = Uuid::new_v4().to_string();
        let third = Uuid::new_v4().to_string();
        pool.with_connection(|connection| connection.execute("INSERT INTO users(id, username, role) VALUES (?1, 'other-reader', 'user')", [&second])).unwrap();
        pool.with_connection(|connection| connection.execute("INSERT INTO users(id, username, role) VALUES (?1, 'boundary-reader', 'user')", [&third])).unwrap();
        for (user, prompt) in [(&first, "Include procurement"), (&second, "Exclude procurement"), (&third, "Boundary instruction")] {
            service.update_user_preferences(user, &UserPreferences { ai_free_mode: false, stream_membership_mode: "multiple".into(), font_family: "sans".into(), processing_prompt: prompt.into(), summary_language: String::new() }).unwrap();
        }
        let config = rill_model_api::HttpProviderConfig::new(ModelIdentity { provider: "fixture".into(), model: "gpt-6-luna".into(), version: "1".into() }, url::Url::parse(&format!("http://{address}/v1/")).unwrap());
        let service = service.configure_decisions(Some(Arc::new(DecisionsProvider::new(config).unwrap())), Some(0.1), false);
        service.process_summary(&document_id).await.unwrap();
        server.join().unwrap();
        let connection = pool.connection().unwrap();
        let included = |user: &str| connection.query_row("SELECT included FROM user_document_presentations WHERE user_id=?1 AND document_id=?2", params![user, &document_id], |row| row.get::<_, bool>(0)).unwrap();
        assert!(included(&first));
        assert!(!included(&second));
        assert!(included(&third));
    }

    #[tokio::test]
    async fn decision_failure_keeps_reader_item_visible() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 16384];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            }
        });
        let (pool, _, user_id, document_id) = service();
        let mut config = rill_model_api::HttpProviderConfig::new(ModelIdentity { provider: "fixture".into(), model: "gpt-6-luna".into(), version: "1".into() }, url::Url::parse(&format!("http://{address}/v1/")).unwrap());
        config.retries = 0;
        let service = IntelligenceService::new(pool.clone(), Arc::new(FeatureHashEmbeddingProvider::new(32).unwrap()), Arc::new(UserInstructionSummary), None)
            .configure_decisions(Some(Arc::new(DecisionsProvider::new(config).unwrap())), Some(0.1), false);
        service.update_user_preferences(&user_id, &UserPreferences { ai_free_mode: false, stream_membership_mode: "multiple".into(), font_family: "sans".into(), processing_prompt: "Exclude procurement".into(), summary_language: String::new() }).unwrap();
        service.process_summary(&document_id).await.unwrap();
        server.join().unwrap();
        let visible: bool = pool.with_connection(|connection| connection.query_row("SELECT included FROM user_document_presentations WHERE user_id=?1 AND document_id=?2", params![&user_id, &document_id], |row| row.get(0))).unwrap();
        assert!(visible);
    }

    #[tokio::test]
    async fn source_instruction_can_filter_document_from_feed() {
        let pool = DbPool::open_in_memory().unwrap();
        let user_id = Uuid::new_v4().to_string();
        pool.with_connection(|connection| {
            connection.execute(
                "INSERT INTO users(id, username, role) VALUES (?1, 'reader', 'user')",
                [&user_id],
            )?;
            connection.execute_batch(
                "INSERT INTO source_definitions(id, kind, display_name) VALUES
                   ('fixture:rss', 'fixture-rss', 'Fixture RSS');",
            )?;
            connection.execute(
                "INSERT INTO source_instances(
                   id, definition_id, owner_user_id, name, visibility, visibility_scope,
                   processing_prompt, audience
                 ) VALUES ('feed', 'fixture:rss', ?1, 'Feed', 'private', ?2,
                   'Remove product launches from the feed', 'owner')",
                params![user_id, format!("user:{user_id}")],
            )?;
            Ok::<_, rusqlite::Error>(())
        })
        .unwrap();
        let mut source_document = rill_domain_fixture();
        source_document.visibility_scope = format!("user:{user_id}");
        let document = DedupService::new(pool.clone())
            .upsert_document(
                &source_document,
                &CuratorProvenance {
                    curator_kind: "source".into(),
                    curator_id: "feed".into(),
                    source_instance_id: Some("feed".into()),
                    raw_item_id: None,
                    collection_entry_id: None,
                },
            )
            .unwrap();
        let service = IntelligenceService::new(
            pool.clone(),
            Arc::new(FeatureHashEmbeddingProvider::new(32).unwrap()),
            Arc::new(SourceInstructionSummary),
            None,
        );

        service.process_summary(&document.document_id).await.unwrap();

        let visible: i64 = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT count(*) FROM document_access WHERE document_id=?1",
                    [&document.document_id],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert_eq!(visible, 0);
        assert!(
            service
                .rank_stream_now(&user_id, "all", 20, "test")
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn user_processing_instructions_create_private_presentations_and_filters() {
        let (pool, _, first_user_id, document_id) = service();
        let second_user_id = Uuid::new_v4().to_string();
        let third_user_id = Uuid::new_v4().to_string();
        pool.with_connection(|connection| {
            connection.execute(
                "INSERT INTO users(id, username, role) VALUES (?1, 'second-reader', 'user')",
                [&second_user_id],
            )?;
            connection.execute(
                "INSERT INTO users(id, username, role) VALUES (?1, 'third-reader', 'user')",
                [&third_user_id],
            )?;
            Ok::<_, rusqlite::Error>(())
        })
        .unwrap();
        let intelligence = IntelligenceService::new(
            pool.clone(),
            Arc::new(FeatureHashEmbeddingProvider::new(32).unwrap()),
            Arc::new(UserInstructionSummary),
            None,
        );
        intelligence
            .update_user_preferences(
                &first_user_id,
                &UserPreferences {
                    ai_free_mode: false,
                    stream_membership_mode: "multiple".into(),
                    font_family: "sans".into(),
                    processing_prompt: "Translate German into English".into(), summary_language: String::new(),
                },
            )
            .unwrap();
        intelligence
            .update_user_preferences(
                &second_user_id,
                &UserPreferences {
                    ai_free_mode: false,
                    stream_membership_mode: "multiple".into(),
                    font_family: "sans".into(),
                    processing_prompt: "Exclude procurement".into(), summary_language: String::new(),
                },
            )
            .unwrap();
        intelligence.ensure_default_streams(&third_user_id).unwrap();
        let reprocessing_jobs: (i64, i64, i64) = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT count(*), min(priority), max(priority) FROM jobs
                     WHERE kind='GenerateSummary'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
            })
            .unwrap();
        assert_eq!(reprocessing_jobs, (2, -10, -10));

        intelligence.process_summary(&document_id).await.unwrap();

        let presentation_count: i64 = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT count(*) FROM user_document_presentations WHERE document_id=?1",
                    [&document_id],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert_eq!(presentation_count, 2);
        let first_feed = intelligence
            .rank_stream_now(&first_user_id, "all", 20, "test")
            .unwrap();
        assert_eq!(first_feed[0].summary, "Translated presentation.");
        assert!(
            intelligence
                .rank_stream_now(&second_user_id, "all", 20, "test")
                .unwrap()
                .is_empty()
        );
        let third_feed = intelligence
            .rank_stream_now(&third_user_id, "all", 20, "test")
            .unwrap();
        assert_eq!(third_feed[0].summary, "Default presentation.");
    }

    #[tokio::test]
    async fn recurring_posts_from_one_publisher_do_not_become_coverage() {
        let (pool, service, _, first_document_id) = service();
        service.process_embedding(&first_document_id).await.unwrap();
        let mut recurring = rill_domain_fixture();
        recurring.title.push_str(" — daily edition");
        recurring.body_text.push_str(" Daily edition.");
        recurring.canonical_url = Some("https://example.test/article-2".into());
        let second = DedupService::new(pool.clone())
            .upsert_document(
                &recurring,
                &CuratorProvenance {
                    curator_kind: "source".into(), curator_id: "feed".into(),
                    source_instance_id: None, raw_item_id: None, collection_entry_id: None,
                },
            )
            .unwrap();
        service.process_embedding(&second.document_id).await.unwrap();

        assert_ne!(story_id(&pool, &first_document_id), story_id(&pool, &second.document_id));
    }

    #[tokio::test]
    async fn reprocessing_old_documents_does_not_cluster_with_future_stories() {
        let (pool, service, _, first_document_id) = service();
        service.process_embedding(&first_document_id).await.unwrap();
        let mut old = rill_domain_fixture();
        old.title.push_str(" — archived report");
        old.body_text.push_str(" Archived report.");
        old.publisher = Some("archive.test".into());
        old.canonical_url = Some("https://archive.test/article".into());
        old.published_at = Some(unix_now() - 10 * 24 * 60 * 60);
        let second = DedupService::new(pool.clone())
            .upsert_document(
                &old,
                &CuratorProvenance {
                    curator_kind: "source".into(), curator_id: "archive".into(),
                    source_instance_id: None, raw_item_id: None, collection_entry_id: None,
                },
            )
            .unwrap();
        service.process_embedding(&second.document_id).await.unwrap();

        assert_ne!(story_id(&pool, &first_document_id), story_id(&pool, &second.document_id));
    }

    #[tokio::test]
    async fn schedule_suggestions_are_validated_and_stream_colors_are_private() {
        let (pool, _, user_id, _) = service();
        let intelligence = IntelligenceService::new(pool.clone(), Arc::new(FeatureHashEmbeddingProvider::new(32).unwrap()), Arc::new(ScheduleSummary), None);
        let (cron, next) = intelligence.suggest_digest_cron(&user_id, "morning", "UTC").await.unwrap();
        assert_eq!(cron, "0 8 * * *"); assert!(next > unix_now());
        assert!(intelligence.suggest_digest_cron(&user_id, "ambiguous", "UTC").await.is_err());
        assert!(intelligence.suggest_digest_cron(&user_id, "morning", "Not/AZone").await.is_err());
        intelligence.create_stream(&user_id, &CreateStreamInput { name: "Private".into(), slug: "private-color".into(), icon: None, filter: StreamFilter::default(), semantic_description: None, summary_prompt: None, ranking_instruction: None }).await.unwrap();
        intelligence.set_stream_color(&user_id, "private-color", "#123abc").unwrap();
        assert_eq!(intelligence.stream_colors(&user_id).unwrap().get("private-color").map(String::as_str), Some("#123abc"));
        assert!(intelligence.set_stream_color(&user_id, "private-color", "red").is_err());
        assert!(intelligence.stream_colors("another-user").unwrap().is_empty());
        assert!(intelligence.set_stream_color("another-user", "private-color", "#123abc").is_err());
    }

    #[tokio::test]
    async fn source_digest_limits_visible_stories_and_survives_retries() {
        let (pool, service, user, _) = service();
        pool.with_connection(|db| db.execute_batch(
            "INSERT INTO source_definitions(id,kind,display_name) VALUES ('rss','fixture-rss','Fixture');
             INSERT INTO source_instances(id,definition_id,name,visibility,visibility_scope,audience)
             VALUES ('first','rss','First','public','public','global'),('other','rss','Other','public','public','global');"
        )).unwrap();
        assert!(service.save_source_digest_schedule(&user, "missing", "* * * * *", "UTC", 1).is_err());
        let schedule = service.save_source_digest_schedule(&user, "first", "* * * * *", "UTC", 1).unwrap();
        let other = service.save_source_digest_schedule(&user, "other", "* * * * *", "UTC", 3).unwrap();
        assert_ne!(schedule.id, other.id);
        for (index, source) in ["first", "first", "other"].iter().enumerate() {
            let mut item = rill_domain_fixture();
            item.title = format!("{source} story {index}");
            item.body_text = format!("Report {index} from {source}");
            item.canonical_url = Some(format!("https://example.test/{index}"));
            DedupService::new(pool.clone()).upsert_document(&item, &CuratorProvenance {
                curator_kind: "source".into(), curator_id: source.to_string(),
                source_instance_id: Some(source.to_string()), raw_item_id: None, collection_entry_id: None,
            }).unwrap();
        }
        let revision = pool.with_connection(|db| db.query_row("SELECT revision FROM digest_schedules WHERE id=?1", [&schedule.id], |row| row.get(0))).unwrap();
        let job = crate::DigestJobPayload { schedule_id: schedule.id.clone(), revision, due_at: schedule.next_run_at };
        service.generate_digest(&job).await.unwrap();
        service.generate_digest(&job).await.unwrap();
        let editions = service.list_digest_editions(&user).unwrap();
        assert_eq!(editions.len(), 1);
        assert_eq!(editions[0].source_id.as_deref(), Some("first"));
        assert_eq!(editions[0].items.len(), 1);
        assert!(editions[0].items[0].title.starts_with("first"));
        service.pause_digest_schedule(&user, &schedule.id).unwrap();
        assert_eq!(service.list_digest_editions(&user).unwrap().len(), 1);
        pool.with_connection(|db| db.execute("INSERT INTO hidden_shared_sources(user_id,source_instance_id) VALUES (?1,'first')", [&user])).unwrap();
        assert!(service.list_digest_editions(&user).unwrap().is_empty());
        assert!(service.save_source_digest_schedule(&user, "first", "* * * * *", "UTC", 1).is_err());
    }

    #[tokio::test]
    async fn empty_digest_advances_without_creating_an_edition() {
        let (pool, intelligence, user_id, _) = service();
        let filter = StreamFilter { include_topics: vec!["never-matching-topic".into()], ..Default::default() };
        intelligence.create_stream(&user_id, &CreateStreamInput { name: "Empty".into(), slug: "empty-topic".into(), icon: None, filter, semantic_description: None, summary_prompt: None, ranking_instruction: None }).await.unwrap();
        let schedule = intelligence.save_digest_schedule(&user_id, "empty-topic", "* * * * *", "UTC", 3).unwrap();
        let revision: String = pool.with_connection(|connection| connection.query_row("SELECT revision FROM digest_schedules WHERE id=?1", [&schedule.id], |row| row.get(0))).unwrap();
        let payload = crate::DigestJobPayload { schedule_id: schedule.id.clone(), revision, due_at: schedule.next_run_at };
        intelligence.generate_digest(&payload).await.unwrap(); intelligence.generate_digest(&payload).await.unwrap();
        assert!(intelligence.list_digest_editions(&user_id).unwrap().is_empty());
        let (start, next): (i64, i64) = pool.with_connection(|connection| connection.query_row("SELECT window_start,next_run_at FROM digest_schedules WHERE id=?1", [&schedule.id], |row| Ok((row.get(0)?,row.get(1)?)))).unwrap();
        assert_eq!(start, schedule.next_run_at); assert!(next > start);
    }

    #[tokio::test]
    async fn unlimited_digest_includes_more_than_one_hundred_stories() {
        let (pool, intelligence, user_id, _) = service();
        intelligence.create_stream(&user_id, &CreateStreamInput { name: "Unlimited".into(), slug: "unlimited".into(), icon: None, filter: StreamFilter::default(), semantic_description: None, summary_prompt: None, ranking_instruction: None }).await.unwrap();
        let schedule = intelligence.save_digest_schedule(&user_id, "unlimited", "* * * * *", "UTC", 0).unwrap();
        assert_eq!(intelligence.list_digest_schedules(&user_id).unwrap().iter().find(|item| item.id == schedule.id).unwrap().top_n, 0);
        for index in 0..105 {
            let mut item = rill_domain_fixture();
            item.title = format!("Story {index}");
            item.body_text = format!("Distinct report number {index} about recent events.");
            item.canonical_url = Some(format!("https://example.test/unlimited/{index}"));
            DedupService::new(pool.clone()).upsert_document(&item, &CuratorProvenance { curator_kind: "source".into(), curator_id: "feed".into(), source_instance_id: None, raw_item_id: None, collection_entry_id: None }).unwrap();
        }
        let revision: String = pool.with_connection(|connection| connection.query_row("SELECT revision FROM digest_schedules WHERE id=?1", [&schedule.id], |row| row.get(0))).unwrap();
        intelligence.generate_digest(&crate::DigestJobPayload { schedule_id: schedule.id.clone(), revision, due_at: schedule.next_run_at }).await.unwrap();
        let editions = intelligence.list_digest_editions(&user_id).unwrap();
        assert!(editions[0].items.len() >= 105);
    }

    #[tokio::test]
    async fn scheduled_digest_is_idempotent_and_keeps_its_edition() {
        let (pool, intelligence, user_id, document_id) = service();
        intelligence.create_stream(&user_id, &CreateStreamInput { name: "My topic".into(), slug: "my-topic".into(), icon: None, filter: StreamFilter::default(), semantic_description: None, summary_prompt: None, ranking_instruction: None }).await.unwrap();
        let schedule = intelligence.save_digest_schedule(&user_id, "my-topic", "* * * * *", "Europe/Berlin", 3).unwrap();
        assert!(intelligence.save_digest_schedule(&user_id, "my-topic", "bad cron", "Europe/Berlin", 3).is_err());
        assert!(intelligence.save_digest_schedule(&user_id, "my-topic", "* * * * *", "Not/AZone", 3).is_err());
        let revision: String = pool.with_connection(|connection| connection.query_row("SELECT revision FROM digest_schedules WHERE id=?1", [&schedule.id], |row| row.get(0))).unwrap();
        let payload = crate::DigestJobPayload { schedule_id: schedule.id.clone(), revision, due_at: schedule.next_run_at };
        intelligence.generate_digest(&payload).await.unwrap();
        intelligence.generate_digest(&payload).await.unwrap();
        let editions = intelligence.list_digest_editions(&user_id).unwrap();
        assert_eq!(editions.len(), 1);
        assert_eq!(editions[0].items.len(), 1);
        assert_eq!(editions[0].items[0].story_id.as_deref(), Some(story_id(&pool, &document_id).as_str()));
        assert!(!editions[0].read);
        assert!(intelligence.set_digest_finished("other-user", "topic", &editions[0].id, true).is_err());
        for finished in [true, true, false] {
            intelligence.set_digest_finished(&user_id, "topic", &editions[0].id, finished).unwrap();
            let saved = intelligence.list_digest_editions(&user_id).unwrap();
            assert_eq!(saved[0].read, finished);
            assert!(!saved[0].items[0].read);
        }
        assert!(intelligence.mark_digest_read("other-user", "topic", &editions[0].id).is_err());
        intelligence.mark_digest_read(&user_id, "topic", &editions[0].id).unwrap();
        intelligence.mark_digest_read(&user_id, "topic", &editions[0].id).unwrap();
        let marked = intelligence.list_digest_editions(&user_id).unwrap();
        assert!(marked[0].read && marked[0].items[0].read);
        let story = story_id(&pool, &document_id);
        intelligence.set_story_read(&user_id, &story, false).unwrap();
        assert!(!intelligence.list_digest_editions(&user_id).unwrap()[0].items[0].read);
        intelligence.mark_digest_read(&user_id, "topic", &editions[0].id).unwrap();
        assert!(intelligence.list_digest_editions(&user_id).unwrap()[0].items[0].read);
        let jobs: i64 = pool.with_connection(|connection| connection.query_row("SELECT count(*) FROM jobs WHERE kind='GenerateDigest'", [], |row| row.get(0))).unwrap();
        assert_eq!(jobs, 2);
        assert!(intelligence.list_digest_editions("other-user").unwrap().is_empty());
    }

    #[tokio::test]
    async fn digest_waits_for_article_processing_before_selecting() {
        let (pool, intelligence, user_id, document_id) = service();
        intelligence.create_stream(&user_id, &CreateStreamInput { name: "Topic".into(), slug: "waiting-topic".into(), icon: None, filter: StreamFilter::default(), semantic_description: None, summary_prompt: None, ranking_instruction: None }).await.unwrap();
        let schedule = intelligence.save_digest_schedule(&user_id, "waiting-topic", "* * * * *", "Europe/Berlin", 2).unwrap();
        let revision: String = pool.with_connection(|connection| connection.query_row("SELECT revision FROM digest_schedules WHERE id=?1", [&schedule.id], |row| row.get(0))).unwrap();
        let pending = Uuid::new_v4().to_string();
        pool.with_connection(|connection| connection.execute("INSERT INTO jobs(id,kind,payload_json,status,available_at) VALUES (?1,'GenerateSummary',?2,'queued',0)", params![pending,serde_json::json!({"documentId":document_id}).to_string()])).unwrap();
        let payload = crate::DigestJobPayload { schedule_id: schedule.id.clone(), revision, due_at: schedule.next_run_at };
        intelligence.generate_digest(&payload).await.unwrap();
        assert!(intelligence.list_digest_editions(&user_id).unwrap().is_empty());
        let delayed: i64 = pool.with_connection(|connection| connection.query_row("SELECT count(*) FROM jobs WHERE kind='GenerateDigest' AND status='queued'", [], |row| row.get(0))).unwrap();
        assert_eq!(delayed, 2);
        pool.with_connection(|connection| connection.execute("UPDATE jobs SET status='succeeded' WHERE id=?1", [&pending])).unwrap();
        intelligence.generate_digest(&payload).await.unwrap();
        assert_eq!(intelligence.list_digest_editions(&user_id).unwrap().len(), 1);
    }

    #[tokio::test]
    async fn digest_marks_edition_partial_after_processing_wait_limit() {
        let (pool, intelligence, user_id, document_id) = service();
        intelligence.create_stream(&user_id, &CreateStreamInput { name: "Topic".into(), slug: "partial-topic".into(), icon: None, filter: StreamFilter::default(), semantic_description: None, summary_prompt: None, ranking_instruction: None }).await.unwrap();
        let schedule = intelligence.save_digest_schedule(&user_id, "partial-topic", "* * * * *", "Europe/Berlin", 2).unwrap();
        let revision: String = pool.with_connection(|connection| connection.query_row("SELECT revision FROM digest_schedules WHERE id=?1", [&schedule.id], |row| row.get(0))).unwrap();
        pool.with_connection(|connection| {
            connection.execute("INSERT INTO jobs(id,kind,payload_json,status,available_at) VALUES (?1,'GenerateSummary',?2,'queued',0)", params![Uuid::new_v4().to_string(),serde_json::json!({"documentId":document_id}).to_string()])?;
            connection.execute("UPDATE digest_schedules SET wait_started_at=unixepoch()-301 WHERE id=?1", [&schedule.id])?;
            Ok(())
        }).unwrap();
        intelligence.generate_digest(&crate::DigestJobPayload { schedule_id: schedule.id, revision, due_at: schedule.next_run_at }).await.unwrap();
        let editions = intelligence.list_digest_editions(&user_id).unwrap();
        assert_eq!(editions.len(), 1);
        assert_eq!(editions[0].ranking_method, "local_partial");
    }

    #[tokio::test]
    async fn digest_uses_model_order_after_personalized_candidate_ranking() {
        let (pool, _, user_id, first_document) = service();
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let resume = Arc::new(tokio::sync::Notify::new());
        let intelligence = IntelligenceService::new(pool.clone(), Arc::new(FeatureHashEmbeddingProvider::new(32).unwrap()), Arc::new(ExtractiveSummaryProvider), Some(Arc::new(ReverseRecommendation(calls.clone(), resume.clone()))));
        intelligence.create_stream(&user_id, &CreateStreamInput { name: "Topic".into(), slug: "ranked-topic".into(), icon: None, filter: StreamFilter::default(), semantic_description: None, summary_prompt: None, ranking_instruction: None }).await.unwrap();
        let mut second = rill_domain_fixture();
        second.title = "A second different story".into();
        second.body_text = "Different article content about a separate subject.".into();
        second.canonical_url = Some("https://example.test/second".into());
        let added = DedupService::new(pool.clone()).upsert_document(&second, &CuratorProvenance { curator_kind: "source".into(), curator_id: "feed".into(), source_instance_id: None, raw_item_id: None, collection_entry_id: None }).unwrap();
        let schedule = intelligence.save_digest_schedule(&user_id, "ranked-topic", "* * * * *", "Europe/Berlin", 1).unwrap();
        let (start, revision): (i64, String) = pool.with_connection(|connection| connection.query_row("SELECT window_start,revision FROM digest_schedules WHERE id=?1", [&schedule.id], |row| Ok((row.get(0)?,row.get(1)?)))).unwrap();
        let first_story = story_id(&pool, &first_document);
        let second_story = story_id(&pool, &added.document_id);
        pool.with_connection(|connection| { connection.execute("UPDATE stories SET created_at=?3 WHERE id IN (?1,?2)", params![first_story,second_story,start])?; Ok(()) }).unwrap();
        let baseline = intelligence.rank_stream_window(&user_id, "ranked-topic", 100, "digest", Some((start,schedule.next_run_at)), false).unwrap();
        assert_eq!(baseline.len(), 2);
        let expected = baseline[1].story_id.clone();
        let payload = crate::DigestJobPayload { schedule_id: schedule.id, revision, due_at: schedule.next_run_at };
        let service = intelligence.clone();
        let task = tokio::spawn(async move { service.generate_digest(&payload).await });
        tokio::time::timeout(std::time::Duration::from_secs(2), async { while calls.load(std::sync::atomic::Ordering::SeqCst) == 0 { tokio::task::yield_now().await; } }).await.unwrap();
        resume.notify_one();
        task.await.unwrap().unwrap();
        let editions = intelligence.list_digest_editions(&user_id).unwrap();
        assert_eq!(editions[0].ranking_method, "model");
        assert_eq!(editions[0].items.len(), 1);
        assert_eq!(editions[0].items[0].story_id.as_deref(), Some(expected.as_str()));
    }

    #[tokio::test]
    async fn digest_limits_the_window_and_falls_back_when_model_fails() {
        let (pool, _, user_id, old_document) = service();
        let intelligence = IntelligenceService::new(pool.clone(), Arc::new(FeatureHashEmbeddingProvider::new(32).unwrap()), Arc::new(ExtractiveSummaryProvider), Some(Arc::new(FailingRecommendation)));
        intelligence.create_stream(&user_id, &CreateStreamInput { name: "Topic".into(), slug: "digest-topic".into(), icon: None, filter: StreamFilter::default(), semantic_description: None, summary_prompt: None, ranking_instruction: None }).await.unwrap();
        let mut fresh = rill_domain_fixture();
        fresh.title = "A different fresh story".into();
        fresh.body_text = "Fresh information about a different subject with details.".into();
        fresh.canonical_url = Some("https://example.test/fresh".into());
        let added = DedupService::new(pool.clone()).upsert_document(&fresh, &CuratorProvenance { curator_kind: "source".into(), curator_id: "feed".into(), source_instance_id: None, raw_item_id: None, collection_entry_id: None }).unwrap();
        let schedule = intelligence.save_digest_schedule(&user_id, "digest-topic", "* * * * *", "Europe/Berlin", 1).unwrap();
        let (start, revision): (i64, String) = pool.with_connection(|connection| connection.query_row("SELECT window_start,revision FROM digest_schedules WHERE id=?1", [&schedule.id], |row| Ok((row.get(0)?,row.get(1)?)))).unwrap();
        let old_story = story_id(&pool, &old_document);
        let fresh_story = story_id(&pool, &added.document_id);
        pool.with_connection(|connection| {
            connection.execute("UPDATE stories SET created_at=?2 WHERE id=?1", params![old_story, start - 1])?;
            connection.execute("UPDATE stories SET created_at=?2 WHERE id=?1", params![fresh_story, start])?;
            Ok(())
        }).unwrap();
        let payload = crate::DigestJobPayload { schedule_id: schedule.id.clone(), revision, due_at: schedule.next_run_at };
        intelligence.generate_digest(&payload).await.unwrap();
        let editions = intelligence.list_digest_editions(&user_id).unwrap();
        assert_eq!(editions.len(), 1);
        assert_eq!(editions[0].ranking_method, "local");
        assert_eq!(editions[0].items.len(), 1);
        assert_eq!(editions[0].items[0].title, "A different fresh story");
        let first_edition_id = editions[0].id.clone();
        let mut later = rill_domain_fixture();
        later.title = "A story for the next edition".into();
        later.body_text = "New information for a later digest window.".into();
        later.canonical_url = Some("https://example.test/later".into());
        let later_document = DedupService::new(pool.clone()).upsert_document(&later, &CuratorProvenance { curator_kind: "source".into(), curator_id: "feed".into(), source_instance_id: None, raw_item_id: None, collection_entry_id: None }).unwrap();
        let later_story = story_id(&pool, &later_document.document_id);
        let next_due: i64 = pool.with_connection(|connection| {
            connection.execute("UPDATE stories SET created_at=?2 WHERE id=?1", params![later_story, schedule.next_run_at])?;
            connection.execute("UPDATE documents SET title='Changed after first edition' WHERE id=?1", [&added.document_id])?;
            connection.query_row("SELECT next_run_at FROM digest_schedules WHERE id=?1", [&schedule.id], |row| row.get(0))
        }).unwrap();
        intelligence.generate_digest(&crate::DigestJobPayload { schedule_id: schedule.id.clone(), revision: payload.revision.clone(), due_at: next_due }).await.unwrap();
        let editions = intelligence.list_digest_editions(&user_id).unwrap();
        assert_eq!(editions.len(), 2);
        let first = editions.iter().find(|edition| edition.id == first_edition_id).unwrap();
        let second = editions.iter().find(|edition| edition.id != first_edition_id).unwrap();
        assert_eq!(first.items[0].title, "A different fresh story");
        assert_eq!(second.window_start, first.window_end);
        assert_eq!(second.items.len(), 1);
        assert_eq!(second.items[0].title, "A story for the next edition");
        intelligence.pause_digest_schedule(&user_id, &schedule.id).unwrap();
        assert!(!intelligence.list_digest_schedules(&user_id).unwrap()[0].enabled);
        intelligence.save_digest_schedule(&user_id, "digest-topic", "* * * * *", "Europe/Berlin", 1).unwrap();
        assert_eq!(intelligence.list_digest_editions(&user_id).unwrap().len(), 2);
    }

    #[tokio::test]
    async fn stream_topic_filters_use_persisted_enrichment_tags() {
        let (_, intelligence, user_id, document_id) = service();
        intelligence.process_summary(&document_id).await.unwrap();
        intelligence
            .create_stream(
                &user_id,
                &CreateStreamInput {
                    name: "Germany".into(),
                    slug: "germany".into(),
                    icon: None,
                    filter: StreamFilter {
                        include_topics: vec!["GERMANY".into()],
                        ..Default::default()
                    },
                    semantic_description: None,
                    summary_prompt: None, ranking_instruction: None,
                },
            )
            .await
            .unwrap();

        let feed = intelligence
            .rank_stream(&user_id, "germany", 20, "test")
            .await
            .unwrap();
        assert_eq!(feed.len(), 1);
        assert!(feed[0].topics.iter().any(|topic| topic == "germany"));
    }

    #[tokio::test]
    async fn ai_free_mode_uses_raw_text_without_topics_or_model_ranking() {
        let (_, intelligence, user_id, document_id) = service();
        intelligence.process_summary(&document_id).await.unwrap();
        intelligence
            .update_user_preferences(
                &user_id,
                &UserPreferences {
                    ai_free_mode: true,
                    stream_membership_mode: "multiple".into(),
                    font_family: "sans".into(),
                    processing_prompt: String::new(), summary_language: String::new(),
                },
            )
            .unwrap();

        let feed = intelligence.rank_stream_now(&user_id, "all", 20, "test").unwrap();
        assert_eq!(feed.len(), 1);
        assert!(feed[0].topics.is_empty());
        assert_eq!(feed[0].explanation["aiFree"], true);
        assert!(feed[0].summary.starts_with("Germany approved"));
    }

    #[test]
    fn comments_only_rss_metadata_is_not_a_feed_summary() {
        let (pool, intelligence, user_id, document_id) = service();
        pool.with_connection(|connection| {
            connection.execute(
                "UPDATE documents SET body_text='Comments' WHERE id=?1",
                [&document_id],
            )?;
            Ok::<_, rusqlite::Error>(())
        })
        .unwrap();

        let ordinary_text = intelligence
            .rank_stream_now(&user_id, "all", 20, "test")
            .unwrap();
        assert_eq!(ordinary_text[0].summary, "Comments");

        pool.with_connection(|connection| {
            connection.execute(
                "INSERT INTO document_links(document_id, normalized_url, original_url, relation,
                 title, ordinal) VALUES (?1, 'https://example.test/comments',
                 'https://example.test/comments', 'replies', NULL, 1)",
                [&document_id],
            )?;
            Ok::<_, rusqlite::Error>(())
        })
        .unwrap();

        let rss_metadata = intelligence
            .rank_stream_now(&user_id, "all", 20, "test")
            .unwrap();
        assert!(rss_metadata[0].summary.is_empty());
    }

    #[tokio::test]
    async fn topic_writing_follows_the_first_match_without_changing_canonical_text() {
        let (pool, mut service, user, doc) = service();
        service.summary = Arc::new(UserInstructionSummary);
        service.ensure_default_streams(&user).unwrap();
        service.create_stream(&user, &CreateStreamInput {
            name: "Translation".into(), slug: "translation".into(), icon: None,
            filter: StreamFilter::default(), semantic_description: None,
            summary_prompt: Some("Translate German into English".into()), ranking_instruction: None,
        }).await.unwrap();
        service.process_summary(&doc).await.unwrap();
        let summary = || service.rank_stream_now(&user, "all", 10, "test").unwrap()[0].summary.clone();
        assert_eq!(summary(), "Default presentation.");
        let mut order: Vec<_> = service.list_streams(&user).unwrap().into_iter().map(|s| s.slug).collect();
        let last = order.pop().unwrap();
        order.insert(1, last);
        service.reorder_streams(&user, &order).unwrap();
        service.refresh_presentation(&doc, &user).await.unwrap();
        assert_eq!(summary(), "Translated presentation.");
        assert!(service.stream_story_ids(&user, "technology").unwrap().is_empty());
        assert_eq!(service.stream_story_ids(&user, "translation").unwrap().len(), 1);
        let canonical: String = pool.connection().unwrap().query_row(
            "SELECT summary_text FROM summaries WHERE entity_id=?1", [&doc], |row| row.get(0)).unwrap();
        assert_eq!(canonical, "Default presentation.");
        service.delete_stream(&user, "translation").unwrap();
        service.refresh_presentation(&doc, &user).await.unwrap();
        assert_eq!(summary(), "Default presentation.");
    }

    #[tokio::test]
    async fn exclusive_stream_mode_assigns_to_first_matching_subject_stream() {
        let (pool, intelligence, user_id, document_id) = service();
        pool.with_connection(|connection| {
            connection.execute(
                "INSERT INTO document_topics(document_id, topic, confidence, provider, model,
                 model_version, input_checksum)
                 SELECT id, 'aardvark', 0.9, 'fixture', 'topics', '1', exact_content_hash
                 FROM documents WHERE id=?1",
                [&document_id],
            )
        })
        .unwrap();
        for slug in ["first", "second"] {
            intelligence
                .create_stream(
                    &user_id,
                    &CreateStreamInput {
                        name: slug.into(), slug: slug.into(), icon: None,
                        filter: StreamFilter { include_topics: vec!["aardvark".into()], ..Default::default() },
                        semantic_description: None, summary_prompt: None, ranking_instruction: None,
                    },
                )
                .await
                .unwrap();
        }
        intelligence
            .update_user_preferences(
                &user_id,
                &UserPreferences {
                    ai_free_mode: false,
                    stream_membership_mode: "multiple".into(),
                    font_family: "sans".into(),
                    processing_prompt: String::new(), summary_language: String::new(),
                },
            )
            .unwrap();

        assert_eq!(intelligence.user_preferences(&user_id).unwrap().stream_membership_mode, "exclusive");
        assert_eq!(intelligence.rank_stream_now(&user_id, "first", 20, "test").unwrap().len(), 1);
        assert!(intelligence.rank_stream_now(&user_id, "second", 20, "test").unwrap().is_empty());
        for slug in ["first", "all", "all"] {
            let feed = intelligence.rank_stream_now(&user_id, slug, 20, "test").unwrap();
            assert_eq!(feed[0].stream_slug.as_deref(), Some("first"));
        }
    }

    #[tokio::test]
    async fn topic_library_matches_persisted_tags_case_insensitively() {
        let (_, intelligence, user_id, document_id) = service();
        intelligence.process_summary(&document_id).await.unwrap();

        let stories = intelligence.topic_stories(&user_id, "GERMANY", 20).unwrap();

        assert_eq!(stories.len(), 1);
        assert!(stories[0].topics.iter().any(|topic| topic == "germany"));
        assert!(intelligence
            .topic_stories(&user_id, "missing-topic", 20)
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn stream_topic_filters_include_tags_from_non_representative_variants() {
        let (pool, intelligence, user_id, first_document_id) = service();
        let story_id: String = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT story_id FROM story_memberships WHERE document_id=?1",
                    [&first_document_id],
                    |row| row.get(0),
                )
            })
            .unwrap();
        let tagged = DedupService::new(pool.clone())
            .upsert_document(
                &variant_fixture(
                    "public",
                    "javascript.example",
                    "JavaScript compiler implementation",
                    "https://javascript.example/compiler",
                ),
                &CuratorProvenance {
                    curator_kind: "source".into(),
                    curator_id: "javascript-feed".into(),
                    source_instance_id: None,
                    raw_item_id: None,
                    collection_entry_id: None,
                },
            )
            .unwrap();
        intelligence
            .manual_merge(&user_id, &tagged.document_id, &story_id)
            .unwrap();
        intelligence
            .select_story_variant(&user_id, &story_id, &first_document_id)
            .unwrap();
        pool.with_connection(|connection| {
            connection.execute(
                "INSERT INTO document_topics(document_id, topic, confidence, provider, model,
                 model_version, input_checksum)
                 SELECT id, 'javascript', 0.9, 'fixture', 'topics', '1', exact_content_hash
                 FROM documents WHERE id=?1",
                [&tagged.document_id],
            )
        })
        .unwrap();
        intelligence
            .create_stream(
                &user_id,
                &CreateStreamInput {
                    name: "JavaScript".into(),
                    slug: "javascript".into(),
                    icon: None,
                    filter: StreamFilter {
                        include_topics: vec!["javascript".into()],
                        ..Default::default()
                    },
                    semantic_description: None,
                    summary_prompt: None, ranking_instruction: None,
                },
            )
            .await
            .unwrap();

        let feed = intelligence
            .rank_stream(&user_id, "javascript", 20, "test")
            .await
            .unwrap();
        assert_eq!(feed.len(), 1);
        assert_eq!(feed[0].document_id, first_document_id);
        assert!(feed[0].topics.iter().any(|topic| topic == "javascript"));
    }

    #[test]
    fn feedback_replacement_keeps_one_explicit_state() {
        let (pool, service, user_id, document_id) = service();
        let story_id: String = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT story_id FROM story_memberships WHERE document_id = ?1",
                    [&document_id],
                    |row| row.get(0),
                )
            })
            .unwrap();
        service
            .record_feedback(&user_id, &story_id, FeedbackKind::Like, "test")
            .unwrap();
        service
            .record_feedback(&user_id, &story_id, FeedbackKind::Dislike, "test")
            .unwrap();
        let connection = pool.connection().unwrap();
        let state: String = connection
            .query_row(
                "SELECT explicit_feedback FROM user_story_state WHERE user_id = ?1 AND story_id = ?2",
                params![user_id, story_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(state, "dislike");
        let raw_events: i64 = connection
            .query_row("SELECT count(*) FROM feedback_events", [], |row| row.get(0))
            .unwrap();
        assert_eq!(raw_events, 2);
    }

    #[tokio::test]
    async fn configured_recommendation_provider_changes_feed_order() {
        let (pool, local, user_id, _) = service();
        let mut second = rill_domain_fixture();
        second.title = "Second distinct story".into();
        second.canonical_url = Some("https://example.com/second-story".into());
        second.body_text = "Another unique article about science.".into();
        DedupService::new(pool.clone()).upsert_document(&second, &CuratorProvenance { curator_kind: "source".into(), curator_id: "other".into(), source_instance_id: None, raw_item_id: None, collection_entry_id: None }).unwrap();
        let baseline = local.rank_stream(&user_id, "all", 20, "test").await.unwrap();
        assert_eq!(baseline.len(), 2);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let resume = Arc::new(tokio::sync::Notify::new());
        let intelligence = IntelligenceService::new(pool, Arc::new(FeatureHashEmbeddingProvider::new(32).unwrap()), Arc::new(ExtractiveSummaryProvider), Some(Arc::new(ReverseRecommendation(calls.clone(), resume.clone()))));
        let (initial, pending) = intelligence.rank_stream_background(&user_id, "all", 20, "test").await.unwrap();
        assert!(pending);
        assert_eq!(initial[0].story_id, baseline[0].story_id);
        assert!(intelligence.rank_stream_background(&user_id, "all", 20, "test").await.unwrap().1);
        resume.notify_one();
        let ranked = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let (ranked, pending) = intelligence.rank_stream_background(&user_id, "all", 20, "test").await.unwrap();
                if !pending { break ranked; }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        assert_eq!(ranked[0].story_id, baseline[1].story_id);
        assert_eq!(ranked[1].story_id, baseline[0].story_id);
        let repeated = intelligence.rank_stream(&user_id, "all", 20, "test").await.unwrap();
        assert_eq!(repeated[0].story_id, ranked[0].story_id);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn unavailable_recommendation_provider_falls_back_to_local() {
        let (pool, _, user_id, _) = service();
        let intelligence = IntelligenceService::new(
            pool.clone(),
            Arc::new(FeatureHashEmbeddingProvider::new(32).unwrap()),
            Arc::new(ExtractiveSummaryProvider),
            Some(Arc::new(FailingRecommendation)),
        );

        let feed = intelligence
            .rank_stream(&user_id, "all", 20, "test")
            .await
            .unwrap();
        assert_eq!(feed.len(), 1);
        let provider: String = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT provider FROM recommendation_runs ORDER BY created_at DESC LIMIT 1",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert_eq!(provider, "rill-local");
    }

    #[tokio::test]
    async fn preference_model_cold_start_and_one_class_fall_back() {
        let (pool, intelligence, user_id, document_id) = service();
        let identity = intelligence.embedding.identity();
        assert!(intelligence.preference_model(&user_id, &identity).unwrap().is_none());
        intelligence.process_embedding(&document_id).await.unwrap();
        let story_id = story_id(&pool, &document_id);
        for _ in 0..5 {
            intelligence
                .record_feedback(&user_id, &story_id, FeedbackKind::Like, "test")
                .unwrap();
        }
        assert!(!intelligence.refit_preference_model(&user_id).unwrap());
        assert!(intelligence.preference_model(&user_id, &identity).unwrap().is_none());
    }

    #[test]
    fn preference_refit_is_queued_at_configured_threshold() {
        let (pool, intelligence, user_id, document_id) = service();
        let intelligence = intelligence.configure_preference_model(5, 500);
        let story_id = story_id(&pool, &document_id);
        for _ in 0..4 {
            intelligence
                .record_feedback(&user_id, &story_id, FeedbackKind::Like, "test")
                .unwrap();
        }
        let queued = || {
            pool.with_connection(|connection| {
                connection.query_row(
                    "SELECT count(*) FROM jobs WHERE kind='RefitPreferenceModel'",
                    [],
                    |row| row.get::<_, i64>(0),
                )
            })
            .unwrap()
        };
        assert_eq!(queued(), 0);
        intelligence
            .record_feedback(&user_id, &story_id, FeedbackKind::Dislike, "test")
            .unwrap();
        assert_eq!(queued(), 1);
    }

    #[tokio::test]
    async fn preference_model_refits_and_survives_restart() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rill.db");
        let pool = DbPool::open(&path, 1, std::time::Duration::from_secs(1)).unwrap();
        let (pool, intelligence, user_id, document_id) = service_with_pool(pool);
        intelligence.process_embedding(&document_id).await.unwrap();
        let story_id = story_id(&pool, &document_id);
        for feedback in [
            FeedbackKind::Like,
            FeedbackKind::Like,
            FeedbackKind::Dislike,
            FeedbackKind::Like,
            FeedbackKind::Dislike,
        ] {
            intelligence
                .record_feedback(&user_id, &story_id, feedback, "test")
                .unwrap();
        }
        assert!(intelligence.refit_preference_model(&user_id).unwrap());
        let feed = intelligence
            .rank_stream(&user_id, "all", 20, "test")
            .await
            .unwrap();
        assert_eq!(feed[0].explanation["fallback"], false);
        drop(intelligence);
        drop(pool);

        let pool = DbPool::open(&path, 1, std::time::Duration::from_secs(1)).unwrap();
        let intelligence = IntelligenceService::new(
            pool.clone(),
            Arc::new(FeatureHashEmbeddingProvider::new(32).unwrap()),
            Arc::new(ExtractiveSummaryProvider),
            None,
        );
        assert!(
            intelligence
                .preference_model(&user_id, &intelligence.embedding.identity())
                .unwrap()
                .is_some()
        );
        let durable: (i64, i64) = pool
            .with_connection(|connection| {
                Ok::<_, rusqlite::Error>((
                    connection.query_row("SELECT count(*) FROM feedback_events", [], |row| {
                        row.get(0)
                    })?,
                    connection.query_row("SELECT count(*) FROM embedding_records", [], |row| {
                        row.get(0)
                    })?,
                ))
            })
            .unwrap();
        assert_eq!(durable.0, 5);
        assert!(durable.1 > 0);
    }

    #[tokio::test]
    async fn corrupt_preference_model_falls_back() {
        let (pool, intelligence, user_id, _) = service();
        let identity = intelligence.embedding.identity();
        pool.with_connection(|connection| {
            connection.execute(
                "INSERT INTO preference_models(user_id, model_version, feature_version,
                 embedding_provider, embedding_model, embedding_version, coefficients_json,
                 sample_count, positive_count, negative_count, trained_event_count)
                 VALUES (?1, 1, 1, ?2, ?3, ?4, '[]', 2, 1, 1, 2)",
                params![user_id, identity.provider, identity.model, identity.version],
            )
        })
        .unwrap();
        let feed = intelligence
            .rank_stream(&user_id, "all", 20, "test")
            .await
            .unwrap();
        assert_eq!(feed[0].explanation["fallback"], true);
    }

    #[tokio::test]
    async fn recommendation_cache_is_reused_and_candidate_changes_invalidate_it() {
        let (pool, intelligence, user_id, document_id) = service();
        let story_id: String = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT story_id FROM story_memberships WHERE document_id=?1",
                    [&document_id],
                    |row| row.get(0),
                )
            })
            .unwrap();

        intelligence
            .rank_stream(&user_id, "all", 20, "test")
            .await
            .unwrap();
        intelligence
            .rank_stream(&user_id, "all", 20, "test")
            .await
            .unwrap();
        let runs: i64 = pool
            .with_connection(|connection| {
                connection.query_row("SELECT count(*) FROM recommendation_runs", [], |row| {
                    row.get(0)
                })
            })
            .unwrap();
        assert_eq!(runs, 1);

        let added = DedupService::new(pool.clone())
            .upsert_document(
                &variant_fixture(
                    "public",
                    "second.example",
                    "A second independent story",
                    "https://second.example/article",
                ),
                &CuratorProvenance {
                    curator_kind: "source".into(),
                    curator_id: "second-feed".into(),
                    source_instance_id: None,
                    raw_item_id: None,
                    collection_entry_id: None,
                },
            )
            .unwrap();
        let refreshed = intelligence
            .rank_stream(&user_id, "all", 20, "test")
            .await
            .unwrap();
        assert_eq!(refreshed.len(), 2);
        assert!(
            refreshed
                .iter()
                .any(|story| story.document_id == added.document_id)
        );

        intelligence
            .record_feedback(&user_id, &story_id, FeedbackKind::Like, "test")
            .unwrap();
        intelligence
            .rank_stream(&user_id, "all", 20, "test")
            .await
            .unwrap();
        let runs: i64 = pool
            .with_connection(|connection| {
                connection.query_row("SELECT count(*) FROM recommendation_runs", [], |row| {
                    row.get(0)
                })
            })
            .unwrap();
        assert_eq!(runs, 1);
    }

    #[tokio::test]
    async fn streams_can_be_updated_reordered_and_deleted() {
        let (_, intelligence, user_id, _) = service();
        intelligence.ensure_default_streams(&user_id).unwrap();
        intelligence
            .create_stream(
                &user_id,
                &CreateStreamInput {
                    name: "Local AI".into(),
                    slug: "local-ai".into(),
                    icon: None,
                    filter: StreamFilter::default(),
                    semantic_description: Some("Technical AI research".into()),
                    summary_prompt: None, ranking_instruction: None,
                },
            )
            .await
            .unwrap();
        let updated = intelligence
            .update_stream(
                &user_id,
                "local-ai",
                &UpdateStreamInput {
                    name: "Applied AI".into(),
                    icon: Some("spark".into()),
                    filter: StreamFilter::default(),
                    semantic_description: None,
                    summary_prompt: None, ranking_instruction: Some("Prefer implementation details".into()),
                },
        )
            .await
            .unwrap();
        assert_eq!(updated.name, "Applied AI");
        let mut slugs = intelligence
            .list_streams(&user_id)
            .unwrap()
            .into_iter()
            .map(|stream| stream.slug)
            .collect::<Vec<_>>();
        slugs.retain(|slug| slug != "local-ai");
        slugs.insert(1, "local-ai".into());
        intelligence
            .reorder_streams(&user_id, &slugs)
            .unwrap();
        assert_eq!(
            intelligence.list_streams(&user_id).unwrap()[1].slug,
            "local-ai"
        );
        let mut invalid = slugs.clone();
        invalid.swap(0, 1);
        assert!(intelligence.reorder_streams(&user_id, &invalid).is_err());
        intelligence.delete_stream(&user_id, "local-ai").unwrap();
        assert_eq!(intelligence.list_streams(&user_id).unwrap().len(), 5);
        assert!(intelligence.delete_stream(&user_id, "all").is_err());
    }

    #[test]
    fn first_stream_listing_seeds_default_streams_once() {
        let (pool, intelligence, user_id, _) = service();
        let streams = intelligence.list_streams(&user_id).unwrap();
        assert_eq!(
            streams
                .iter()
                .map(|stream| stream.slug.as_str())
                .collect::<Vec<_>>(),
            ["all", "technology", "ai", "world", "science"]
        );
        assert_eq!(intelligence.list_streams(&user_id).unwrap().len(), 5);
        let queued: i64 = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT count(*) FROM jobs WHERE kind='EmbedStream' AND status='queued'",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert_eq!(queued, 5);
    }

    #[tokio::test]
    async fn high_level_stream_matches_specific_topic_family() {
        let (pool, intelligence, user_id, document_id) = service();
        pool.with_connection(|connection| {
            connection.execute(
                "INSERT INTO document_topics(document_id, topic, confidence, provider, model,
                 model_version, input_checksum)
                 SELECT id, 'ai hardware', 0.9, 'fixture', 'topics', '1', exact_content_hash
                 FROM documents WHERE id=?1",
                [&document_id],
            )
        })
        .unwrap();

        let feed = intelligence
            .rank_stream(&user_id, "ai", 20, "test")
            .await
            .unwrap();
        assert_eq!(feed.len(), 1);
        assert_eq!(feed[0].topics, ["ai hardware"]);
    }

    #[test]
    fn representative_uses_affinity_without_changing_story_anchor() {
        let (pool, service, user_id, first_document_id) = service();
        let story_id: String = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT story_id FROM story_memberships WHERE document_id=?1",
                    [&first_document_id],
                    |row| row.get(0),
                )
            })
            .unwrap();
        let second = DedupService::new(pool.clone())
            .upsert_document(
                &variant_fixture(
                    "public",
                    "trusted.test",
                    "Trusted outlet reports procurement change",
                    "https://trusted.test/report",
                ),
                &CuratorProvenance {
                    curator_kind: "source".into(),
                    curator_id: "trusted-feed".into(),
                    source_instance_id: None,
                    raw_item_id: None,
                    collection_entry_id: None,
                },
            )
            .unwrap();
        service
            .manual_merge(&user_id, &second.document_id, &story_id)
            .unwrap();
        let anchor_before: String = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT anchor_document_id FROM stories WHERE id=?1",
                    [&story_id],
                    |row| row.get(0),
                )
            })
            .unwrap();
        pool.with_connection(|connection| {
            connection.execute(
                "INSERT INTO source_affinity_events(id, user_id, subject_kind, subject_id,
                 signal, weight, story_id) VALUES (?1, ?2, 'publisher', 'trusted.test',
                 'like', 40, ?3)",
                params![Uuid::new_v4().to_string(), user_id, story_id],
            )
        })
        .unwrap();

        let detail = service.story_detail(&user_id, &story_id).unwrap();
        assert_eq!(detail.coverage_count, 2);
        assert_eq!(detail.representative.document_id, second.document_id);
        assert_eq!(
            service.rank_stream_now(&user_id, "all", 20, "test").unwrap()[0].document_id,
            second.document_id
        );
        assert!(
            detail
                .variants
                .iter()
                .all(|variant| !variant.title.is_empty())
        );
        let anchor_after: String = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT anchor_document_id FROM stories WHERE id=?1",
                    [&story_id],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert_eq!(anchor_after, anchor_before);

        service
            .select_story_variant(&user_id, &story_id, &first_document_id)
            .unwrap();
        assert_eq!(
            service
                .story_detail(&user_id, &story_id)
                .unwrap()
                .representative
                .document_id,
            first_document_id
        );
        assert_eq!(
            service.rank_stream_now(&user_id, "all", 20, "test").unwrap()[0].document_id,
            first_document_id
        );
    }

    #[test]
    fn private_story_is_not_visible_to_another_user() {
        let (pool, service, owner_id, _) = service();
        let other_id = Uuid::new_v4().to_string();
        pool.with_connection(|connection| {
            connection.execute(
                "INSERT INTO users(id, username, role) VALUES (?1, 'other', 'user')",
                [&other_id],
            )
        })
        .unwrap();
        let private = DedupService::new(pool.clone())
            .upsert_document(
                &variant_fixture(
                    &format!("user:{owner_id}"),
                    "private.test",
                    "Private newsletter item",
                    "https://private.test/item",
                ),
                &CuratorProvenance {
                    curator_kind: "newsletter".into(),
                    curator_id: "private-letter".into(),
                    source_instance_id: None,
                    raw_item_id: None,
                    collection_entry_id: None,
                },
            )
            .unwrap();
        let story_id: String = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT story_id FROM story_memberships WHERE document_id=?1",
                    [&private.document_id],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert!(service.story_detail(&owner_id, &story_id).is_ok());
        assert!(matches!(
            service.story_detail(&other_id, &story_id),
            Err(IntelligenceError::NotFound)
        ));
    }
}
