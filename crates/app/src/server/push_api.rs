#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreatePushSourceRequest {
    #[serde(default)]
    delivery_mode: rill_ingestion::DeliveryMode,
    name: String,
    #[serde(default)]
    processing_prompt: String,
}

async fn api_create_push_source(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<CreatePushSourceRequest>,
) -> Response {
    let principal = match api_setup_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(response) => return response,
    };
    let token = match new_secret() {
        Ok(token) => token,
        Err(_) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "source creation unavailable",
            );
        }
    };
    let hash = Sha256::digest(token.expose().as_bytes()).to_vec();
    let ingestion = state.ingestion.clone();
    let user_id = principal.user.id;
    match tokio::task::spawn_blocking(move || ingestion.create_push_source_with_delivery(&user_id, &request.name, &request.processing_prompt, &hash, request.delivery_mode)).await {
        Ok(Ok(id)) => no_store((StatusCode::CREATED, Json(serde_json::json!({"id": id, "url": format!("/api/v1/sources/push/{id}"), "token": token.expose()}))).into_response()),
        Ok(Err(error)) => ingestion_error(error),
        Err(_) => api_error(StatusCode::INTERNAL_SERVER_ERROR, "source creation unavailable"),
    }
}

async fn api_submit_push_digest(
    State(state): State<AppState>,
    Path(source_id): Path<String>,
    headers: HeaderMap,
    Json(digest): Json<rill_ingestion::PushDigest>,
) -> Response {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| !v.is_empty());
    let Some(token) = token else {
        return api_error(StatusCode::UNAUTHORIZED, "invalid push token");
    };
    let hash = Sha256::digest(token.as_bytes());
    let ingestion = state.ingestion.clone();
    match tokio::task::spawn_blocking(move || {
        let expected = ingestion.push_token_hash(&source_id)?;
        if !expected
            .as_deref()
            .is_some_and(|expected| bool::from(expected.ct_eq(hash.as_slice())))
        {
            return Ok(None);
        }
        ingestion.ingest_push_digest(&source_id, &digest).map(Some)
    })
    .await
    {
        Ok(Ok(Some(count))) => no_store(
            (
                StatusCode::ACCEPTED,
                Json(serde_json::json!({"accepted": count})),
            )
                .into_response(),
        ),
        Ok(Ok(None)) => api_error(StatusCode::UNAUTHORIZED, "invalid push token"),
        Ok(Err(error)) => ingestion_error(error),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "push ingestion unavailable",
        ),
    }
}

async fn api_submit_push_item(
    state: State<AppState>,
    source_id: Path<String>,
    headers: HeaderMap,
    Json(item): Json<rill_ingestion::PushItem>,
) -> Response {
    api_submit_push_digest(
        state,
        source_id,
        headers,
        Json(rill_ingestion::PushDigest {
            id: None,
            title: None,
            published_at: None,
            metadata: serde_json::json!({"singlePush": true}),
            items: vec![item],
        }),
    )
    .await
}
