mod http_tests {
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    use tokio::{net::TcpListener, task::JoinHandle};

    use super::*;
    use crate::RankCandidate;

    struct MockServer {
        url: Url,
        requests: Arc<AtomicUsize>,
        received: Arc<Mutex<Vec<String>>>,
        task: JoinHandle<()>,
    }

    impl Drop for MockServer {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    async fn mock_server(responses: Vec<(u16, String)>) -> MockServer {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(AtomicUsize::new(0));
        let received = Arc::new(Mutex::new(Vec::new()));
        let requests_task = requests.clone();
        let received_task = received.clone();
        let task = tokio::spawn(async move {
            for (status, body) in responses {
                let (stream, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                loop {
                    stream.readable().await.unwrap();
                    let mut chunk = [0_u8; 16 * 1024];
                    match stream.try_read(&mut chunk) {
                        Ok(0) => break,
                        Ok(read) => {
                            request.extend_from_slice(&chunk[..read]);
                            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                                break;
                            }
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => continue,
                        Err(error) => panic!("mock read failed: {error}"),
                    }
                }
                requests_task.fetch_add(1, Ordering::SeqCst);
                received_task
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&request).into_owned());
                let reason = if status == 200 { "OK" } else { "Error" };
                let response = format!(
                    "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let bytes = response.as_bytes();
                let mut written = 0;
                while written < bytes.len() {
                    stream.writable().await.unwrap();
                    match stream.try_write(&bytes[written..]) {
                        Ok(0) => break,
                        Ok(count) => written += count,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => continue,
                        Err(error) => panic!("mock write failed: {error}"),
                    }
                }
            }
        });
        MockServer {
            url: Url::parse(&format!("http://{address}/v1/")).unwrap(),
            requests,
            received,
            task,
        }
    }

    fn config(url: Url) -> HttpProviderConfig {
        let mut config = HttpProviderConfig::new(
            ModelIdentity {
                provider: "fixture".into(),
                model: "fixture-model".into(),
                version: "1".into(),
            },
            url,
        );
        config.api_key = Some("fixture-key".into());
        config.timeout = Duration::from_secs(2);
        config
    }

    #[tokio::test]
    async fn decisions_classifies_topics_and_preserves_usage() {
        let server = mock_server(vec![(200, r#"{"model":"gpt-6-luna","answers":[{"type":"predicate","name":"ai","probability":0.91},{"type":"predicate","name":"technology","probability":0.82},{"type":"predicate","name":"world","probability":0.1},{"type":"predicate","name":"science","probability":0.1},{"type":"predicate","name":"business","probability":0.1},{"type":"predicate","name":"culture","probability":0.1},{"type":"predicate","name":"health","probability":0.1},{"type":"predicate","name":"environment","probability":0.1},{"type":"predicate","name":"exclude","probability":0.88}],"usage":{"input_tokens":120,"output_tokens":0,"total_tokens":120}}"#.into())]).await;
        let mut settings = config(server.url.clone());
        settings.identity.model = "gpt-6-luna".into();
        let provider = DecisionsProvider::new(settings).unwrap();
        let result = provider.classify("A new AI chip", Some("Exclude product launches")).await.unwrap();
        assert_eq!(result.probabilities.get("ai"), Some(&0.91));
        assert_eq!(result.exclusion_probability, Some(0.88));
        assert_eq!(result.input_tokens, 120);
        let request = server.received.lock().unwrap();
        assert!(request[0].starts_with("POST /v1/decisions "));
        assert!(request[0].contains("Exclude product launches"));
        let body = request[0].split_once("\r\n\r\n").unwrap().1;
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        assert!(body["questions"].as_array().unwrap().iter().all(|question| question["instructions"].is_string() && question.get("question").is_none()));
        assert!(body["questions"].as_array().unwrap().iter().any(|question| question["name"] == "exclude" && question["instructions"].as_str().unwrap().contains("If uncertain, do not exclude")));
    }

    #[tokio::test]
    async fn decisions_rejects_missing_or_invalid_answers() {
        let server = mock_server(vec![(200, r#"{"model":"gpt-6-luna","answers":[{"type":"predicate","name":"ai","probability":1.5}],"usage":{"input_tokens":10}}"#.into())]).await;
        let provider = DecisionsProvider::new(config(server.url.clone())).unwrap();
        assert!(matches!(provider.classify("A story", None).await, Err(ModelError::InvalidOutput(_))));
    }

    #[tokio::test]
    async fn decisions_reports_refusals() {
        let server = mock_server(vec![(200, r#"{"model":"fixture-model","answers":[{"type":"refusal","name":"ai"}],"usage":{"input_tokens":10}}"#.into())]).await;
        let provider = DecisionsProvider::new(config(server.url.clone())).unwrap();
        let error = provider.classify("A story", None).await.unwrap_err();
        assert!(matches!(error, ModelError::Unavailable(message) if message == "decision refused"));
    }

    #[tokio::test]
    async fn decisions_accepts_gateway_prompt_token_usage() {
        let answers = ["technology", "ai", "world", "science", "business", "culture", "health", "environment"].iter().map(|name| json!({"type":"predicate","name":name,"probability":0.5})).collect::<Vec<_>>();
        let server = mock_server(vec![(200, json!({"model":"fixture-model","answers":answers,"usage":{"prompt_tokens":154}}).to_string())]).await;
        let provider = DecisionsProvider::new(config(server.url.clone())).unwrap();
        assert_eq!(provider.classify("A story", None).await.unwrap().input_tokens, 154);
    }

    #[tokio::test]
    async fn embedding_retries_transient_failure_and_sends_bearer_auth() {
        let server = mock_server(vec![
            (500, "{}".into()),
            (200, r#"{"data":[{"index":0,"embedding":[0.25,0.75]}]}"#.into()),
        ])
        .await;
        let provider = OpenAiCompatibleProvider::new(config(server.url.clone())).unwrap();
        let output = provider
            .embed(&[EmbeddingInput {
                id: "one".into(),
                text: "bounded fixture".into(),
            }])
            .await
            .unwrap();
        assert_eq!(output[0].vector, vec![0.25, 0.75]);
        assert_eq!(server.requests.load(Ordering::SeqCst), 2);
        assert!(server.received.lock().unwrap().iter().all(|request| {
            request
                .to_ascii_lowercase()
                .contains("authorization: bearer fixture-key")
        }));
    }

    #[tokio::test]
    async fn rejected_request_is_not_retried() {
        let server = mock_server(vec![(400, "{}".into())]).await;
        let mut settings = config(server.url.clone());
        settings.retries = 3;
        let provider = OpenAiCompatibleProvider::new(settings).unwrap();
        let error = provider
            .embed(&[EmbeddingInput {
                id: "one".into(),
                text: "fixture".into(),
            }])
            .await
            .unwrap_err();
        assert!(matches!(error, ModelError::Request(_)));
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn oversized_response_is_rejected_without_retry() {
        let server = mock_server(vec![(200, format!(r#"{{"padding":"{}"}}"#, "x".repeat(2048)))]).await;
        let mut settings = config(server.url.clone());
        settings.maximum_response_bytes = 1024;
        settings.retries = 3;
        let provider = OpenAiCompatibleProvider::new(settings).unwrap();
        let error = provider
            .embed(&[EmbeddingInput {
                id: "one".into(),
                text: "fixture".into(),
            }])
            .await
            .unwrap_err();
        assert!(matches!(error, ModelError::InvalidOutput(_)));
        assert_eq!(server.requests.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn summary_accepts_gemma_json_prefix_and_returns_topics() {
        let malformed = "json\n{```json\n{\"summary\":\"A concrete result.\",\"presentation\":{\"version\":1,\"card\":{\"kind\":\"text\",\"text\":\"Result\"}},\"tags\":[{\"label\":\"Rust\",\"confidence\":0.93}]}";
        let body = json!({"choices":[{"message":{"content":malformed}}]}).to_string();
        let raw = json!({"choices":[{"message":{"content":"plain text"}}]}).to_string();
        let server = mock_server(vec![(200, body.clone()), (200, body), (200, raw)]).await;
        let provider = OpenAiCompatibleProvider::new(config(server.url.clone())).unwrap();
        let mut request = SummaryRequest {
                title: "Rust result".into(),
                source: None,
                author: None,
                canonical_url: None,
                language: Some("en".into()),
                text: "Rust improved this benchmark with a concrete implementation.".into(),
                card_input: Some(crate::CardInput { has_image: false, kinds: vec!["text".into()] }),
                custom_instruction: None,
        };
        let output = provider.summarize(request.clone()).await.unwrap();
        assert_eq!(output.text, "A concrete result.");
        let card = output.presentation.unwrap();
        assert!(crate::valid_card(&card));
        let input = crate::CardInput { has_image: true, kinds: vec!["markdown".into()] };
        assert!(!input.allows(&card));
        request.card_input = Some(input.clone());
        let rejected = provider.summarize(request.clone()).await.unwrap();
        assert!(rejected.presentation.is_none());
        assert_eq!(rejected.text, "A concrete result.");
        assert!(matches!(provider.summarize(request).await, Err(ModelError::InvalidOutput(_))));
        let prompt = crate::cards::prompt(&input);
        assert!(prompt.contains("#/$defs/markdown"));
        assert!(!prompt.contains("#/$defs/text"));
        assert!(!crate::valid_card_kinds(&["text".into(), "text".into()]));
        assert!(!crate::valid_card(&json!({"version":1,"card":{"kind":"image","assetId":"lead","alt":"Test","text":"Caption","url":"https://example.com"}})));
        assert!(!crate::valid_card(&json!({"version":2,"card":{"kind":"text","text":"Result"}})));
        assert_eq!(output.tags, vec![TopicTag { label: "rust".into(), confidence: 0.93 }]);
        assert!(output.include);
    }

    #[test]
    fn shared_summary_prompt_preserves_readable_source_content() {
        assert!(SUMMARY_SYSTEM_PROMPT.contains("User-wide or source-specific instructions"));
        assert!(SUMMARY_SYSTEM_PROMPT.contains("user-wide instructions win"));
        assert!(SUMMARY_SYSTEM_PROMPT.contains("already short"));
        assert!(SUMMARY_SYSTEM_PROMPT.contains("raw JSON, HTML, XML"));
    }

    #[tokio::test]
    async fn summary_replaces_machine_payload_with_youtube_placeholder() {
        let content = json!({
            "include": true,
            "summary": r#"{"playerResponse":{"streamingData":{"signatureCipher":"opaque-key"}}}"#,
            "tags": ["technology"]
        })
        .to_string();
        let body = json!({"choices":[{"message":{"content":content}}]}).to_string();
        let server = mock_server(vec![(200, body)]).await;
        let provider = OpenAiCompatibleProvider::new(config(server.url.clone())).unwrap();
        let output = provider
            .summarize(SummaryRequest {
                title: "Интервью о SQLite".into(),
                source: Some("YouTube".into()),
                author: None,
                canonical_url: Some("https://www.youtube.com/watch?v=fixture".into()),
                language: Some("ru".into()),
                text: "machine payload".into(),
                card_input: None,
                custom_instruction: None,
            })
            .await
            .unwrap();

        assert_eq!(output.text, "Watch “Интервью о SQLite” on YouTube.");
    }

    #[tokio::test]
    async fn summary_returns_source_filter_decision() {
        let content = r#"{"include":false,"summary":"Not relevant.","tags":["technology"]}"#;
        let body = json!({"choices":[{"message":{"content":content}}]}).to_string();
        let server = mock_server(vec![(200, body)]).await;
        let provider = OpenAiCompatibleProvider::new(config(server.url.clone())).unwrap();
        let output = provider
            .summarize(SummaryRequest {
                title: "Product launch".into(),
                source: None,
                author: None,
                canonical_url: None,
                language: Some("en".into()),
                text: "A product launched today.".into(),
                card_input: None,
                custom_instruction: Some("Remove product launches from the feed".into()),
            })
            .await
            .unwrap();
        assert!(!output.include);
    }

    #[tokio::test]
    async fn chat_ranker_keeps_only_supplied_story_ids() {
        let content = r#"{"requestId":"fixture","ranked":[{"storyId":"unknown","score":1.0},{"storyId":"known","score":0.8}]}"#;
        let body = json!({"choices":[{"message":{"content":content}}]}).to_string();
        let server = mock_server(vec![(200, body)]).await;
        let provider = OpenAiCompatibleRecommendationProvider::new(config(server.url.clone())).unwrap();
        let output = provider
            .rank(RankRequest {
                user_key: "opaque".into(),
                stream_slug: "all".into(),
                ranking_instruction: Some("Prefer implementation details".into()),
                candidates: vec![RankCandidate {
                    story_id: "known".into(),
                    title: "Known".into(),
                    summary: "Useful summary".into(),
                    topics: vec!["rust".into()],
                    publisher: None,
                    freshness: 1.0,
                    coverage: 1,
                    local_score: 0.5,
                }],
                result_count: 10,
                ui_mode: "modern".into(),
            })
            .await
            .unwrap();
        assert_eq!(output.ranked.len(), 1);
        assert_eq!(output.ranked[0].story_id, "known");
    }
    fn oversized_rank_request() -> RankRequest {
        let candidate = |id: &str| RankCandidate {
            story_id: id.into(), title: id.into(), summary: "Summary".into(), topics: vec![],
            publisher: None, freshness: 1.0, coverage: 1, local_score: 0.5,
        };
        RankRequest { user_key: String::new(), stream_slug: "topic".into(), ranking_instruction: None,
            candidates: vec![candidate("preferred"), candidate("omitted")], result_count: 2, ui_mode: "digest".into() }
    }

    #[tokio::test]
    async fn http_ranker_respects_configured_candidate_limit() {
        let server = mock_server(vec![(200, r#"{"requestId":"fixture","ranked":[{"storyId":"preferred","score":0.9}]}"#.into())]).await;
        let mut settings = config(server.url.clone());
        settings.maximum_batch_items = 1;
        let provider = HttpRecommendationProvider::new(settings).unwrap();
        let result = provider.rank(oversized_rank_request()).await.unwrap();
        assert_eq!(result.ranked[0].story_id, "preferred");
        let requests = server.received.lock().unwrap();
        let body: serde_json::Value = serde_json::from_str(requests[0].split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body["candidates"].as_array().unwrap().len(), 1);
        assert_eq!(body["candidates"][0]["storyId"], "preferred");
        assert_eq!(body["resultCount"], 1);
    }

    #[tokio::test]
    async fn chat_ranker_respects_configured_candidate_limit() {
        let content = r#"{"requestId":"fixture","ranked":[{"storyId":"preferred","score":0.9}]}"#;
        let server = mock_server(vec![(200, json!({"choices":[{"message":{"content":content}}]}).to_string())]).await;
        let mut settings = config(server.url.clone());
        settings.maximum_batch_items = 1;
        let provider = OpenAiCompatibleRecommendationProvider::new(settings).unwrap();
        let result = provider.rank(oversized_rank_request()).await.unwrap();
        assert_eq!(result.ranked[0].story_id, "preferred");
        let requests = server.received.lock().unwrap();
        let body: serde_json::Value = serde_json::from_str(requests[0].split_once("\r\n\r\n").unwrap().1).unwrap();
        let prompt = body["messages"][1]["content"].as_str().unwrap();
        assert!(prompt.contains("preferred"));
        assert!(!prompt.contains("omitted"));
        assert!(prompt.contains("Result count: 1"));
    }

}
