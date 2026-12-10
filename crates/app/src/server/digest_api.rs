#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveDigestScheduleRequest {
    stream_slug: String,
    cron: String,
    timezone: String,
    top_n: u32,
}

#[derive(Deserialize)]
struct SuggestDigestScheduleRequest { description: String, timezone: String }

async fn api_suggest_digest_schedule(State(state): State<AppState>, headers: HeaderMap, Json(request): Json<SuggestDigestScheduleRequest>) -> Response {
    let principal = match api_setup_principal(&state, &headers).await { Ok(principal) => principal, Err(response) => return response };
    match state.intelligence.suggest_digest_cron(&principal.user.id, &request.description, &request.timezone).await {
        Ok((cron, next_run_at)) => no_store(Json(serde_json::json!({"cron": cron, "nextRunAt": next_run_at})).into_response()),
        Err(_) => api_error(StatusCode::UNPROCESSABLE_ENTITY, "Could not interpret the schedule. Enter it manually."),
    }
}

async fn api_mark_digest_read(
    State(state): State<AppState>,
    Path((kind, digest_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let principal = match write_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(response) => return response,
    };
    let service = state.intelligence.clone();
    match tokio::task::spawn_blocking(move || service.mark_digest_read(&principal.user.id, &kind, &digest_id)).await {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(error)) => intelligence_error(error),
        Err(_) => api_error(StatusCode::INTERNAL_SERVER_ERROR, "digest could not be marked read"),
    }
}

async fn api_digest_schedules(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let principal = match api_read_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(error) => return auth_error(error),
    };
    let service = state.intelligence.clone();
    match tokio::task::spawn_blocking(move || service.list_digest_schedules(&principal.user.id))
        .await
    {
        Ok(Ok(schedules)) => no_store(Json(schedules).into_response()),
        Ok(Err(error)) => intelligence_error(error),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "digest schedules unavailable",
        ),
    }
}

async fn api_save_digest_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<SaveDigestScheduleRequest>,
) -> Response {
    let principal = match api_setup_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(response) => return response,
    };
    let service = state.intelligence.clone();
    match tokio::task::spawn_blocking(move || {
        service.save_digest_schedule(
            &principal.user.id,
            &request.stream_slug,
            &request.cron,
            &request.timezone,
            request.top_n,
        )
    })
    .await
    {
        Ok(Ok(schedule)) => no_store(Json(schedule).into_response()),
        Ok(Err(error)) => intelligence_error(error),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "digest schedule unavailable",
        ),
    }
}

async fn api_digest_editions(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let principal = match api_read_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(error) => return auth_error(error),
    };
    let service = state.intelligence.clone();
    match tokio::task::spawn_blocking(move || service.list_digest_editions(&principal.user.id))
        .await
    {
        Ok(Ok(editions)) => no_store(Json(editions).into_response()),
        Ok(Err(error)) => intelligence_error(error),
        Err(_) => api_error(StatusCode::INTERNAL_SERVER_ERROR, "digests unavailable"),
    }
}

async fn api_imported_digests(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let principal = match api_read_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(error) => return auth_error(error),
    };
    let ingestion = state.ingestion.clone();
    match tokio::task::spawn_blocking(move || ingestion.list_imported_digests(&principal.user.id))
        .await
    {
        Ok(Ok(digests)) => no_store(Json(digests).into_response()),
        Ok(Err(error)) => ingestion_error(error),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "imported digests unavailable",
        ),
    }
}

async fn api_pause_digest_schedule(
    State(state): State<AppState>,
    Path(schedule_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let principal = match api_setup_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(response) => return response,
    };
    let service = state.intelligence.clone();
    match tokio::task::spawn_blocking(move || {
        service.pause_digest_schedule(&principal.user.id, &schedule_id)
    })
    .await
    {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(error)) => intelligence_error(error),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "digest schedule unavailable",
        ),
    }
}
