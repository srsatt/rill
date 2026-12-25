use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{
    Router,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect},
    routing::get,
};
use rill_db::DbPool;
use rill_ingestion::IngestionService;
use rill_source_api::{BoundedHttpClient, ConnectorContext, FetchPolicy};
use rill_source_rss::RssConnector;
use serde_json::json;

#[tokio::test]
async fn conditional_rss_preserves_etag_across_empty_304() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let requests = Arc::new(AtomicUsize::new(0));
    let feed = move |headers: HeaderMap| {
        let index = requests.fetch_add(1, Ordering::Relaxed);
        async move {
            let expected = if index == 0 { None } else { Some("\"v1\"") };
            assert_eq!(
                headers
                    .get(header::IF_NONE_MATCH)
                    .map(|v| v.to_str().unwrap()),
                expected
            );
            let (etag, title) = match index {
                0 => ("\"v1\"", "First"),
                1 => return StatusCode::NOT_MODIFIED.into_response(),
                2 => ("\"v2\"", "Second"),
                _ => panic!("unexpected feed request"),
            };
            let xml = format!(
                r#"<rss version="2.0"><channel>
                <title>News</title><link>https://example.org/</link><description>News</description>
                <item><title>{title}</title><link>https://example.org/{title}</link>
                <description>{title} report</description></item></channel></rss>"#
            );
            ([(header::ETAG, etag)], xml).into_response()
        }
    };
    let app = Router::new()
        .route("/rss", get(|| async { Redirect::temporary("/feed") }))
        .route("/feed", get(feed));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let context = ConnectorContext {
        http: Arc::new(
            BoundedHttpClient::new(FetchPolicy {
                allow_private_networks: true,
                ..Default::default()
            })
            .unwrap(),
        ),
    };
    let pool = DbPool::open_in_memory().unwrap();
    let ingestion = IngestionService::new(pool.clone(), 10);
    let source = ingestion
        .register_source(
            "rss",
            "News",
            None,
            true,
            &json!({"url": format!("http://{address}/rss")}),
        )
        .unwrap();

    for (created, total, etag) in [(1, 1, "\"v1\""), (0, 1, "\"v1\""), (1, 2, "\"v2\"")] {
        let report = ingestion
            .poll_source(&RssConnector, &context, &source.id, 10)
            .await
            .unwrap();
        assert_eq!(
            (report.raw_items, report.documents_created),
            (created, created)
        );
        let (_, cursor) = ingestion.source_poll_state(&source.id).unwrap();
        assert_eq!(cursor.unwrap()["etag"], etag);
        let count: i64 = pool
            .with_connection(|db| {
                db.query_row("SELECT count(*) FROM documents", [], |row| row.get(0))
            })
            .unwrap();
        assert_eq!(count, total);
    }
    server.abort();
}
