#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateApiTokenRequest {
    name: String,
    scope: ApiTokenScope,
    expires_in_days: u16,
}

async fn api_tokens(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let principal = match browser_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(error) => return auth_error(error),
    };
    let auth = state.auth.clone();
    match tokio::task::spawn_blocking(move || auth.list_api_tokens(&principal)).await {
        Ok(Ok(tokens)) => no_store(Json(tokens).into_response()),
        Ok(Err(error)) => auth_error(error),
        Err(_) => api_error(StatusCode::INTERNAL_SERVER_ERROR, "API tokens unavailable"),
    }
}

async fn api_create_token(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<CreateApiTokenRequest>,
) -> Response {
    let principal = match write_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(response) => return response,
    };
    let auth = state.auth.clone();
    match tokio::task::spawn_blocking(move || {
        auth.create_api_token(
            &principal,
            &request.name,
            request.scope,
            request.expires_in_days,
        )
    })
    .await
    {
        Ok(Ok((details, secret))) => no_store(
            (
                StatusCode::CREATED,
                Json(serde_json::json!({
                    "details": details,
                    "token": secret.expose(),
                })),
            )
                .into_response(),
        ),
        Ok(Err(error)) => auth_error(error),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "API token could not be created",
        ),
    }
}

async fn api_revoke_token(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let principal = match write_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(response) => return response,
    };
    let auth = state.auth.clone();
    match tokio::task::spawn_blocking(move || auth.revoke_api_token(&principal, &id)).await {
        Ok(Ok(true)) => StatusCode::NO_CONTENT.into_response(),
        Ok(Ok(false)) => api_error(StatusCode::NOT_FOUND, "API token not found"),
        Ok(Err(error)) => auth_error(error),
        Err(_) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "API token could not be revoked",
        ),
    }
}

async fn api_token_from_header(
    state: &AppState,
    headers: &HeaderMap,
    scope: ApiTokenScope,
) -> Result<Principal, AuthError> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let value = values.next().ok_or(AuthError::InvalidSession)?;
    if values.next().is_some() {
        return Err(AuthError::InvalidSession);
    }
    let (scheme, secret) = value
        .to_str()
        .ok()
        .and_then(|value| value.split_once(' '))
        .ok_or(AuthError::InvalidSession)?;
    if !scheme.eq_ignore_ascii_case("bearer") || secret.len() > 128 {
        return Err(AuthError::InvalidSession);
    }
    let auth = state.auth.clone();
    let secret = Zeroizing::new(secret.to_owned());
    tokio::task::spawn_blocking(move || auth.api_token_principal(&secret, scope))
        .await
        .map_err(|_| AuthError::InvalidSession)?
}

async fn api_read_principal(state: &AppState, headers: &HeaderMap) -> Result<Principal, AuthError> {
    if headers.contains_key(header::AUTHORIZATION) {
        api_token_from_header(state, headers, ApiTokenScope::Read).await
    } else {
        browser_principal(state, headers).await
    }
}

async fn api_setup_principal(state: &AppState, headers: &HeaderMap) -> Result<Principal, Response> {
    if headers.contains_key(header::AUTHORIZATION) {
        api_token_from_header(state, headers, ApiTokenScope::Setup)
            .await
            .map_err(auth_error)
    } else {
        write_principal(state, headers).await
    }
}
