#[cfg(test)]
mod tests {
    use super::*;
    use rill_domain::Role;

    fn setup() -> (DbPool, IngestionService, String, SourceRegistration) {
        let pool = DbPool::open_in_memory().unwrap();
        let user_id = Uuid::new_v4().to_string();
        pool.with_connection(|connection| {
            connection.execute(
                "INSERT INTO users(id, username, role) VALUES (?1, 'alice', ?2)",
                params![user_id, Role::User.as_str()],
            )
        })
        .unwrap();
        let service = IngestionService::new(pool.clone(), 10);
        let source = service
            .register_source(
                "rss",
                "Example feed",
                Some(&user_id),
                false,
                &json!({"url":"https://feed.example/rss","enabled":true}),
            )
            .unwrap();
        (pool, service, user_id, source)
    }

    #[test]
    fn plain_email_delivery_can_change_without_losing_the_story() {
        let (pool, service, user, rss) = setup();
        pool.with_connection(|db| {
            db.execute("INSERT INTO encrypted_secrets(id,owner_user_id,key_version,nonce,ciphertext,purpose)
                VALUES ('pw',?1,1,x'01',x'02','email-password')", [&user])?;
            db.execute("INSERT INTO email_connections VALUES ('mail',?1,'imap.example.org',993,'reader','pw')", [&user])
        }).unwrap();
        let config = json!({"connectionId":"mail","folders":["News"],"tag":"Weekly"});
        assert!(service.register_email_source("Mail", "stranger", &config, DeliveryMode::Feed).is_err());
        let email = service.register_email_source("Mail", &user, &config, DeliveryMode::Digest).unwrap();
        let other = service.register_email_source("Daily", &user, &json!({"connectionId":"mail","folders":["Daily"]}), DeliveryMode::Feed).unwrap();
        let (resolved, _) = service.source_poll_state(&other.id).unwrap();
        assert_eq!(resolved["passwordSecretId"], "pw");
        assert_eq!(resolved["folders"], json!(["Daily"]));
        let mut item = article("mail-1", "https://example.com/letter", "Weekly letter");
        item.item_kind = "email-newsletter".into();
        item.source_url = None;
        item.external_urls.clear();
        service.ingest_batch(&email.id, &SourceBatch { items: vec![item], cursor: None, not_modified: false }).unwrap();
        let editions = service.list_imported_digests(&user).unwrap();
        assert_eq!(editions.len(), 1);
        assert!(editions[0].entries[0].story_id.is_some());
        assert!(service.list_imported_digests("stranger").unwrap().is_empty());
        assert!(service.set_source_delivery(&email.id, "stranger", false, DeliveryMode::Feed).is_err());
        assert!(service.set_source_delivery(&rss.id, &user, false, DeliveryMode::Digest).is_err());
        service.set_source_delivery(&email.id, &user, false, DeliveryMode::Feed).unwrap();
        assert!(service.list_imported_digests(&user).unwrap().is_empty());
        assert_eq!(service.search(&user, "Weekly letter", 10).unwrap().len(), 1);
    }

    #[test]
    fn renaming_source_preserves_identity_and_rejects_nonowners() {
        let (_, service, user_id, _) = setup();
        let source = service.create_push_source(&user_id, "Original", "Keep this prompt", &[7; 32]).unwrap();
        assert!(service.rename_source(&source, "another-user", false, "Wrong").is_err());
        assert!(service.rename_source(&source, &user_id, false, " ").is_err());
        service.rename_source(&source, &user_id, false, "Renamed").unwrap();
        let item = service.list_sources(&user_id, false).unwrap().into_iter().find(|item| item.id == source).unwrap();
        assert_eq!(item.name, "Renamed"); assert_eq!(item.processing_prompt, "Keep this prompt");
        assert_eq!(service.push_token_hash(&source).unwrap(), Some(vec![7; 32]));
    }

    #[test]
    fn push_digest_preserves_content_and_commentary_on_retry() {
        let (pool, service, user_id, _) = setup();
        let source = service.create_push_source(&user_id, "Curated", "Keep technical stories", &[7; 32]).unwrap();
        assert_eq!(service.push_token_hash(&source).unwrap(), Some(vec![7; 32]));
        let digest: PushDigest = serde_json::from_value(json!({
            "id": "issue-1", "title": "Weekly picks", "metadata": {"author": "Ada"},
            "items": [{"url": "https://example.com/push", "title": "Database notes", "commentary": "A useful read", "content": "The complete article about reliable database transactions."}]
        })).unwrap();
        assert_eq!(service.ingest_push_digest(&source, &digest).unwrap(), 1);
        pool.with_connection(|connection| connection.execute("INSERT INTO media(id,document_id,media_kind,url) SELECT 'push-media',d.id,'image','https://example.com/image' FROM documents d WHERE d.canonical_url='https://example.com/push'", [])).unwrap();
        assert_eq!(service.ingest_push_digest(&source, &digest).unwrap(), 1);
        let media_count: i64 = pool.with_connection(|connection| connection.query_row("SELECT count(*) FROM media WHERE id='push-media'", [], |row| row.get(0))).unwrap();
        assert_eq!(media_count, 1);
        let (count, commentary, body): (i64, String, String) = pool.with_connection(|connection| connection.query_row(
            "SELECT count(*), ce.commentary, d.body_text FROM collection_entries ce JOIN document_curators dc ON dc.collection_entry_id=ce.id JOIN documents d ON d.id=dc.document_id WHERE ce.commentary='A useful read'", [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)))).unwrap();
        assert_eq!(count, 1);
        assert_eq!(commentary, "A useful read");
        assert!(body.contains("reliable database transactions"));
        assert!(service.push_token_hash("missing").unwrap().is_none());
        let changed: PushDigest = serde_json::from_value(json!({"id":"issue-1", "items":[{"url":"https://example.com/other"}]})).unwrap();
        assert!(service.ingest_push_digest(&source, &changed).is_err());
        let urls_only: PushDigest = serde_json::from_value(json!({"id":"issue-2", "items":[{"url":"https://example.com/another"}]})).unwrap();
        assert_eq!(service.ingest_push_digest(&source, &urls_only).unwrap(), 1);
        let jobs: i64 = pool.with_connection(|connection| connection.query_row("SELECT count(*) FROM jobs WHERE kind='ProcessDerivedItem' AND json_extract(payload_json, '$.targetUrl')='https://example.com/another'", [], |row| row.get(0))).unwrap();
        assert_eq!(jobs, 1);
        service.set_source_enabled(&source, &user_id, false, false).unwrap();
        assert!(service.push_token_hash(&source).unwrap().is_none());
    }

    #[test]
    fn concurrent_catalog_imports_create_one_subscription() {
        let directory = tempfile::tempdir().unwrap();
        let pool = DbPool::open(&directory.path().join("catalog.db"), 4, std::time::Duration::from_secs(5)).unwrap();
        pool.with_connection(|connection| connection.execute("INSERT INTO users(id, username, role) VALUES ('reader', 'reader', 'user')", [])).unwrap();
        let service = IngestionService::new(pool.clone(), 10);
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let handles = (0..2).map(|_| {
            let service = service.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                service.register_catalog_feed("Example", "reader", &json!({"url":"https://example.com/feed","enabled":true})).unwrap()
            })
        }).collect::<Vec<_>>();
        let results = handles.into_iter().map(|thread| thread.join().unwrap()).collect::<Vec<_>>();
        assert_eq!(results[0].0.id, results[1].0.id);
        assert_ne!(results[0].1, results[1].1);
        let count: i64 = pool.with_connection(|connection| connection.query_row("SELECT count(*) FROM source_instances", [], |row| row.get(0))).unwrap();
        assert_eq!(count, 1);
    }

    fn article(external_id: &str, url: &str, title: &str) -> RawSourceItem {
        RawSourceItem {
            external_id: external_id.into(), item_kind: "article".into(), title: Some(title.into()),
            body_text: Some("A useful report about SQLite query planning and performance.".into()),
            body_html: Some("<p>A useful report about SQLite query planning and performance.</p><script>bad()</script>".into()),
            author: Some("Ada".into()), source_url: Some(url.into()), published_at: Some(1_755_432_000),
            edited_at: None, deleted_at: None, external_urls: vec![ExternalLink {
                url: url.into(), relation: LinkRelation::alternate(), title: None, ordinal: 0,
            }], media: Vec::new(),
            metadata: json!({"language":"en"}),
        }
    }

    #[test]
    fn rss_item_becomes_searchable_story_idempotently() {
        let (pool, service, user_id, source) = setup();
        let batch = SourceBatch {
            items: vec![article(
                "one",
                "https://example.com/a?utm_source=rss",
                "SQLite planner",
            )],
            cursor: None,
            not_modified: false,
        };
        let first = service.ingest_batch(&source.id, &batch).unwrap();
        let second = service.ingest_batch(&source.id, &batch).unwrap();
        assert_eq!(first.documents_created, 1);
        assert_eq!(second.documents_created, 0);
        let results = service.search(&user_id, "SQLite planning", 10).unwrap();
        assert_eq!(results.len(), 1);
        let script_count: i64 = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT count(*) FROM documents WHERE sanitized_html LIKE '%script%'",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert_eq!(script_count, 0);
    }

    #[test]
    fn feed_item_drops_mastodon_javascript_fallback() {
        let (pool, service, _user_id, source) = setup();
        let mut item = article("mastodon", "https://social.example/@graphene/1", "GrapheneOS");
        item.body_text = Some(
            "GrapheneOS is projected for high-end Motorola phones in 2027.\n\n<img alt=\"Mastodon\" src=\"/logo.svg\" /> <div>To use the Mastodon web application, please enable JavaScript. Alternatively, try one of the native apps for Mastodon for your platform.</div>".into(),
        );
        item.body_html = Some(
            "<p>GrapheneOS is projected for high-end Motorola phones in 2027.</p><img alt=\"Mastodon\" src=\"/logo.svg\"><div>To use the Mastodon web application, please enable JavaScript.</div>".into(),
        );
        service
            .ingest_batch(
                &source.id,
                &SourceBatch { items: vec![item], cursor: None, not_modified: false },
            )
            .unwrap();

        let body: String = pool
            .with_connection(|connection| {
                connection.query_row("SELECT body_text FROM documents", [], |row| row.get(0))
            })
            .unwrap();
        assert!(body.contains("Motorola phones"), "{body}");
        assert!(!body.contains("enable JavaScript"));
        let html: String = pool
            .with_connection(|connection| {
                connection.query_row("SELECT sanitized_html FROM documents", [], |row| row.get(0))
            })
            .unwrap();
        assert!(!html.contains("enable JavaScript"));
    }

    #[test]
    fn source_summary_setting_is_saved_and_requeues_documents() {
        let (pool, service, user_id, source) = setup();
        service.ingest_batch(&source.id, &SourceBatch {
            items: vec![article("summary-toggle", "https://example.com/summary-toggle", "Article")],
            cursor: None,
            not_modified: false,
        }).unwrap();
        assert!(service.set_source_summary_enabled(&source.id, &user_id, false, true, Some(&[])).is_err());
        service.set_source_summary_enabled(&source.id, &user_id, false, false, None).unwrap();
        assert!(!service.list_sources(&user_id, false).unwrap()[0].summary_enabled);
        let requeued: i64 = pool.with_connection(|connection| connection.query_row(
            "SELECT count(*) FROM jobs WHERE idempotency_key LIKE 'GenerateSummary:%:source-summary:%'", [], |row| row.get(0)
        )).unwrap();
        assert_eq!(requeued, 1);
    }

    #[test]
    fn source_processing_prompt_is_saved_and_requeues_documents() {
        let (pool, service, user_id, source) = setup();
        service
            .ingest_batch(
                &source.id,
                &SourceBatch {
                    items: vec![article("prompted", "https://example.com/prompted", "Prompted")],
                    cursor: None,
                    not_modified: false,
                },
            )
            .unwrap();

        service
            .set_source_processing_prompt(
                &source.id,
                &user_id,
                false,
                "Translate summaries to German; remove product launches.",
            )
            .unwrap();

        let sources = service.list_sources(&user_id, false).unwrap();
        assert_eq!(
            sources[0].processing_prompt,
            "Translate summaries to German; remove product launches."
        );
        let requeued: i64 = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT count(*) FROM jobs
                     WHERE idempotency_key LIKE 'GenerateSummary:%:source-prompt:%'",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert_eq!(requeued, 1);
    }

    #[test]
    fn deleted_source_item_removes_its_orphaned_story_and_keeps_tombstone() {
        let (pool, service, user_id, source) = setup();
        let original = article("gone", "https://example.com/gone", "Temporary report");
        service
            .ingest_batch(
                &source.id,
                &SourceBatch {
                    items: vec![original.clone()],
                    cursor: None,
                    not_modified: false,
                },
            )
            .unwrap();
        let deleted = RawSourceItem {
            title: Some("Deleted report".into()),
            body_text: None,
            body_html: None,
            source_url: None,
            published_at: None,
            edited_at: None,
            deleted_at: Some(1_755_500_000),
            external_urls: Vec::new(),
            media: Vec::new(),
            metadata: json!({"deleted": true}),
            ..original
        };
        service
            .ingest_batch(
                &source.id,
                &SourceBatch {
                    items: vec![deleted],
                    cursor: None,
                    not_modified: false,
                },
            )
            .unwrap();

        assert!(
            service
                .search(&user_id, "Temporary", 10)
                .unwrap()
                .is_empty()
        );
        let state: (i64, i64, i64) = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT deleted_at IS NOT NULL,
                     (SELECT count(*) FROM documents), (SELECT count(*) FROM stories)
                     FROM raw_items WHERE external_id='gone'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
            })
            .unwrap();
        assert_eq!(state, (1, 0, 0));
    }

    #[test]
    fn removing_shared_source_hides_it_only_for_the_current_reader() {
        let (pool, service, owner, _) = setup();
        let reader = Uuid::new_v4().to_string();
        pool.with_connection(|connection| connection.execute("INSERT INTO users(id,username,role) VALUES (?1,'bob','user')", [&reader])).unwrap();
        let shared = service.register_source("rss", "Shared", Some(&owner), true, &json!({"url":"https://shared.example/feed","enabled":true})).unwrap();
        service.ingest_batch(&shared.id, &SourceBatch { items: vec![article("shared-one", "https://shared.example/article", "Shared planner")], cursor: None, not_modified: false }).unwrap();
        assert_eq!(service.search(&reader, "Shared planner", 10).unwrap().len(), 1);
        service.remove_source(&shared.id, &reader, false).unwrap();
        assert!(service.list_sources(&reader, false).unwrap().iter().all(|source| source.id != shared.id));
        assert!(service.search(&reader, "Shared planner", 10).unwrap().is_empty());
        assert_eq!(service.search(&owner, "Shared planner", 10).unwrap().len(), 1);
        assert!(service.list_sources(&owner, false).unwrap().iter().any(|source| source.id == shared.id));
        assert!(service.set_source_enabled(&shared.id, &reader, false, false).is_err());
    }

    #[test]
    fn edited_collection_reconciles_removed_and_reordered_links() {
        let (pool, service, _, source) = setup();
        let mut roundup = article("edited", "https://feed.example/roundup", "Weekly links");
        roundup.body_text = Some("1. A\nhttps://one.example/a\n2. B\nhttps://two.example/b\n3. C\nhttps://three.example/c\n4. D\nhttps://four.example/d".into());
        let batch = |item| SourceBatch { items: vec![item], cursor: None, not_modified: false };
        assert_eq!(service.ingest_batch(&source.id, &batch(roundup.clone())).unwrap().collection_children, 4);
        roundup.body_text = Some("1. B\nhttps://two.example/b\n2. C\nhttps://three.example/c\n3. E\nhttps://five.example/e".into());
        service.ingest_batch(&source.id, &batch(roundup.clone())).unwrap();
        service.ingest_batch(&source.id, &batch(roundup)).unwrap();
        let urls: Vec<String> = pool.with_connection(|connection| {
            let mut statement = connection.prepare("SELECT target_url FROM collection_entries WHERE parent_raw_item_id=(SELECT id FROM raw_items WHERE source_instance_id=?1 AND external_id='edited') ORDER BY ordinal")?;
            let rows = statement.query_map([&source.id], |row| row.get(0))?;
            rows.collect()
        }).unwrap();
        assert_eq!(urls, vec!["https://two.example/b", "https://three.example/c", "https://five.example/e"]);
    }

    #[test]
    fn collection_parent_and_children_are_normalized_relationships() {
        let (pool, service, user_id, source) = setup();
        let mut roundup = article("roundup", "https://feed.example/roundup", "Weekly links");
        roundup.body_text = Some("1. One\nhttps://one.example/a\n2. Two\nhttps://two.example/b\n3. Three\nhttps://three.example/c".into());
        let report = service
            .ingest_batch(
                &source.id,
                &SourceBatch {
                    items: vec![roundup],
                    cursor: None,
                    not_modified: false,
                },
            )
            .unwrap();
        assert_eq!(report.collection_parents, 1);
        assert_eq!(report.collection_children, 3);
        let relationships: i64 = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT count(*) FROM collection_entries ce JOIN collection_expansions cx\n\
             ON cx.id = ce.expansion_id WHERE cx.parent_raw_item_id = ce.parent_raw_item_id",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert_eq!(relationships, 3);
        let parent_documents: i64 = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT count(*) FROM documents WHERE title='Weekly links'",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert_eq!(
            parent_documents, 0,
            "children_only hides the parent candidate"
        );
        let raw_item_id: String = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT id FROM raw_items WHERE external_id='roundup'",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        let debug = service
            .collection_debug(&raw_item_id, &user_id, false)
            .unwrap();
        assert_eq!(debug.expansions[0].entries.len(), 3);
        service
            .set_collection_override(&raw_item_id, &user_id, false, DetectionMode::ForceSingle)
            .unwrap();
        service.detect_raw_collection(&raw_item_id).unwrap();
        let debug = service
            .collection_debug(&raw_item_id, &user_id, false)
            .unwrap();
        assert_eq!(debug.override_mode.as_deref(), Some("force_single"));
        assert_eq!(debug.expansions[0].status, "rejected");
    }

    #[test]
    fn derived_document_keeps_per_link_commentary_in_curator_provenance() {
        let (pool, service, user_id, source) = setup();
        let mut roundup = article("commentary-roundup", "https://feed.example/roundup", "Links");
        roundup.body_text = Some(
            "1. Curator says this planner analysis is unusually clear\nhttps://one.example/a\n2. Two\nhttps://two.example/b\n3. Three\nhttps://three.example/c".into(),
        );
        service
            .ingest_batch(
                &source.id,
                &SourceBatch {
                    items: vec![roundup],
                    cursor: None,
                    not_modified: false,
                },
            )
            .unwrap();
        let parent_raw_item_id: String = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT id FROM raw_items WHERE external_id='commentary-roundup'",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap();
        pool.with_connection(|connection| connection.execute(
            "INSERT INTO digest_read_state(user_id,digest_kind,digest_id,read_version) SELECT ?1,'source',id,2 FROM collection_expansions WHERE parent_raw_item_id=?2",
            params![user_id, parent_raw_item_id],
        )).unwrap();
        let derived_identity =
            derived_identity("commentary-roundup", "https://one.example/a").unwrap();
        let document = NormalizedDocument {
            visibility_scope: source.visibility_scope.clone(),
            title: "SQLite planner analysis".into(),
            body_text: "The extracted publisher article body remains distinct from the curator note."
                .into(),
            sanitized_html: Some("<p>The extracted publisher article body.</p>".into()),
            author: Some("Publisher author".into()),
            publisher: Some("one.example".into()),
            canonical_url: Some("https://one.example/a".into()),
            links: Vec::new(),
            language: Some("en".into()),
            published_at: Some(1_755_432_000),
        };
        let existing = DedupService::new(pool.clone()).upsert_document(
            &document,
            &CuratorProvenance { curator_kind: "source".into(), curator_id: "existing".into(), source_instance_id: None, raw_item_id: None, collection_entry_id: None },
        ).unwrap();
        pool.with_connection(|connection| connection.execute(
            "INSERT INTO user_story_state(user_id,story_id,favorite) VALUES (?1,?2,1)",
            params![user_id, existing.story_id],
        )).unwrap();
        let article = ExtractedArticle {
            content_checksum: content_checksum(&document.title, &document.body_text),
            document,
            images: Vec::new(),
        };
        let payload = ProcessDerivedPayload {
            source_instance_id: source.id,
            parent_raw_item_id,
            target_url: "https://one.example/a".into(),
            derived_identity,
        };
        service.process_derived_article(&payload, &article).unwrap();

        let provenance: (String, String, String) = pool
            .with_connection(|connection| {
                connection.query_row(
                    "SELECT ce.commentary, d.title, d.body_text
                     FROM document_curators dc
                     JOIN collection_entries ce ON ce.id=dc.collection_entry_id
                     JOIN documents d ON d.id=dc.document_id
                     WHERE d.canonical_url='https://one.example/a'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
            })
            .unwrap();
        assert_eq!(
            provenance.0,
            "1. Curator says this planner analysis is unusually clear"
        );
        let read: bool = pool.with_connection(|connection| connection.query_row(
            "SELECT us.read_at IS NOT NULL FROM user_story_state us JOIN story_memberships sm ON sm.story_id=us.story_id JOIN documents d ON d.id=sm.document_id WHERE us.user_id=?1 AND d.canonical_url='https://one.example/a'",
            [&user_id], |row| row.get(0),
        )).unwrap();
        assert!(read);
        let favorite: bool = pool.with_connection(|connection| connection.query_row(
            "SELECT favorite FROM user_story_state WHERE user_id=?1 AND story_id=?2",
            params![user_id, existing.story_id], |row| row.get(0),
        )).unwrap();
        assert!(favorite);
        pool.with_connection(|connection| connection.execute(
            "UPDATE user_story_state SET read_at=NULL, read_version=3 WHERE user_id=?1 AND story_id=?2",
            params![user_id, existing.story_id],
        )).unwrap();
        service.process_derived_article(&payload, &article).unwrap();
        let unread: bool = pool.with_connection(|connection| connection.query_row(
            "SELECT read_at IS NULL FROM user_story_state WHERE user_id=?1 AND story_id=?2",
            params![user_id, existing.story_id], |row| row.get(0),
        )).unwrap();
        assert!(unread);
        assert_eq!(provenance.1, "SQLite planner analysis");
        assert!(!provenance.2.contains("Curator says"));
    }

    #[test]
    fn late_collection_detection_removes_an_already_normalized_hidden_parent() {
        let (pool, service, _user_id, source) = setup();
        let mut roundup = article("late-roundup", "https://feed.example/late", "Late links");
        roundup.body_text = Some(
            "1. One\nhttps://one.example/a\n2. Two\nhttps://two.example/b\n3. Three\nhttps://three.example/c".into(),
        );
        let raw_id = service
            .upsert_raw_item(&source.id, "user:test", &roundup)
            .unwrap();
        assert!(service.normalize_raw_item(&raw_id).unwrap());
        assert_eq!(
            pool.with_connection(|connection| connection.query_row(
                "SELECT count(*) FROM documents WHERE title='Late links'",
                [],
                |row| row.get::<_, i64>(0),
            ))
            .unwrap(),
            1
        );

        assert_eq!(service.detect_raw_collection(&raw_id).unwrap(), 3);
        assert_eq!(
            pool.with_connection(|connection| connection.query_row(
                "SELECT count(*) FROM documents WHERE title='Late links'",
                [],
                |row| row.get::<_, i64>(0),
            ))
            .unwrap(),
            0
        );
    }

    #[test]
    fn private_search_never_leaks_to_another_user() {
        let (_pool, service, owner, source) = setup();
        service
            .ingest_batch(
                &source.id,
                &SourceBatch {
                    items: vec![article(
                        "private",
                        "https://example.com/private",
                        "Private telescope",
                    )],
                    cursor: None,
                    not_modified: false,
                },
            )
            .unwrap();
        assert_eq!(
            service
                .search(&owner, "Private telescope", 10)
                .unwrap()
                .len(),
            1
        );
        assert!(
            service
                .search("different-user", "Private telescope", 10)
                .unwrap()
                .is_empty()
        );
    }
}
