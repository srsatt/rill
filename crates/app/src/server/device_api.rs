#[derive(Deserialize)]
struct DevicePairRequest {
    code: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DevicePairResponse {
    device_id: String,
    token: String,
    expires_at: i64,
}

async fn api_device_pair(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<DevicePairRequest>,
) -> Response {
    if headers.contains_key(header::ORIGIN) && !valid_origin(&headers, &state.trusted_origins) {
        return api_error(StatusCode::FORBIDDEN, "origin rejected");
    }
    let auth = state.auth.clone();
    let agent = user_agent(&headers);
    let ip = ip_summary(peer.ip());
    let attempt_key = peer.ip().to_string();
    match tokio::task::spawn_blocking(move || {
        auth.consume_pairing_code(&request.code, &attempt_key, agent.as_deref(), Some(&ip))
    })
    .await
    {
        Ok(Ok(session)) => no_store(
            Json(DevicePairResponse {
                device_id: session.id,
                token: session.token.expose().to_owned(),
                expires_at: session.expires_at,
            })
            .into_response(),
        ),
        Ok(Err(error)) => auth_error(error),
        Err(failure) => {
            error!(error = %failure, "device pairing task failed");
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "device pairing unavailable",
            )
        }
    }
}

async fn device_principal(state: &AppState, headers: &HeaderMap) -> Result<Principal, AuthError> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| !value.is_empty())
        .ok_or(AuthError::InvalidSession)?
        .to_owned();
    let auth = state.auth.clone();
    tokio::task::spawn_blocking(move || auth.reader_principal(&token))
        .await
        .map_err(|_| AuthError::InvalidSession)?
}

async fn api_device_feed(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let principal = match device_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(error) => return auth_error(error),
    };
    match state
        .intelligence
        .rank_stream_background(&principal.user.id, "all", 30, "reader")
        .await
    {
        Ok((stories, ranking_pending)) => {
            let stories: Vec<_> = stories.into_iter().map(|story| serde_json::json!({
                "storyId": story.story_id,
                "title": story.title.chars().take(180).collect::<String>(),
                "publisher": story.publisher.map(|value| value.chars().take(80).collect::<String>()),
            })).collect();
            no_store(
                Json(serde_json::json!({"stories": stories, "rankingPending": ranking_pending}))
                    .into_response(),
            )
        }
        Err(error) => intelligence_error(error),
    }
}

#[derive(Deserialize, Default)]
struct DeviceStoryQuery {
    #[serde(default)]
    offset: usize,
}

async fn api_device_story(
    State(state): State<AppState>,
    Path(story_id): Path<String>,
    Query(query): Query<DeviceStoryQuery>,
    headers: HeaderMap,
) -> Response {
    let principal = match device_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(error) => return auth_error(error),
    };
    let intelligence = state.intelligence.clone();
    match tokio::task::spawn_blocking(move || {
        intelligence.story_detail(&principal.user.id, &story_id)
    })
    .await
    {
        Ok(Ok(story)) => {
            let mut chars = story.representative.body_text.chars().skip(query.offset);
            let body: String = chars.by_ref().take(2048).collect();
            let next = chars
                .next()
                .map(|_| query.offset.saturating_add(body.chars().count()));
            no_store(
                Json(serde_json::json!({
                    "storyId": story.story_id,
                    "title": story.representative.title.chars().take(300).collect::<String>(),
                    "summary": story.representative.summary.chars().take(1500).collect::<String>(),
                    "bodyText": body,
                    "nextOffset": next,
                }))
                .into_response(),
            )
        }
        Ok(Err(error)) => intelligence_error(error),
        Err(failure) => {
            error!(error = %failure, "device story task failed");
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "device story unavailable",
            )
        }
    }
}
