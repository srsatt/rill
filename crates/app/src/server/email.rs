#[derive(Deserialize)]
#[serde(untagged)]
enum EmailConnectionInput {
    Saved {
        #[serde(rename = "connectionId")]
        id: String,
    },
    New(EmailCredentials),
}

#[derive(Deserialize)]
struct EmailCredentials {
    host: String,
    #[serde(default = "default_imap_port")]
    port: u16,
    username: String,
    password: String,
}

fn save_email_connection(
    state: &AppState,
    user: &str,
    input: EmailCredentials,
) -> Result<String, Response> {
    let password = Zeroizing::new(input.password);
    let host = input.host.trim();
    let username = input.username.trim();
    if input.port == 0
        || host.is_empty()
        || host.len() > 253
        || host.chars().any(char::is_whitespace)
        || username.is_empty()
        || username.len() > 512
        || username.chars().any(char::is_control)
        || password.is_empty()
    {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "Invalid IMAP credentials",
        ));
    }
    let secrets = state.secrets.as_ref().ok_or_else(|| {
        api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Encrypted storage unavailable",
        )
    })?;
    let secret = secrets
        .put(Some(user), "email-password", password.as_bytes())
        .map_err(|_| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not encrypt credentials",
            )
        })?;
    let id = Uuid::new_v4().to_string();
    if state.pool.with_connection(|db| db.execute(
        "INSERT INTO email_connections(id,owner_user_id,host,port,username,password_secret_id) VALUES (?1,?2,?3,?4,?5,?6)",
        rusqlite::params![id,user,host,input.port,username,secret])).is_err() {
        let _ = secrets.delete(&secret);
        return Err(api_error(StatusCode::INTERNAL_SERVER_ERROR,"Could not save connection"));
    }
    Ok(id)
}

async fn api_create_email_connection(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<EmailCredentials>,
) -> Response {
    let principal = match api_setup_principal(&state, &headers).await {
        Ok(p) => p,
        Err(error) => return error,
    };
    match tokio::task::spawn_blocking(move || {
        save_email_connection(&state, &principal.user.id, input)
    })
    .await
    {
        Ok(Ok(id)) => {
            no_store((StatusCode::CREATED, Json(serde_json::json!({"id":id}))).into_response())
        }
        Ok(Err(response)) => response,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn api_email_connections(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let result = if headers.contains_key(header::AUTHORIZATION) {
        api_token_from_header(&state, &headers, ApiTokenScope::Setup).await
    } else {
        browser_principal(&state, &headers).await
    };
    let principal = match result {
        Ok(p) => p,
        Err(error) => return auth_error(error),
    };
    match state.pool.with_connection(|db| {
        let mut query = db.prepare("SELECT ec.id,username,host,port,
            (SELECT count(*) FROM source_instances si WHERE si.owner_user_id=ec.owner_user_id AND json_extract(si.config_json,'$.connectionId')=ec.id)
            FROM email_connections ec WHERE owner_user_id=?1 ORDER BY username,host,id")?;
        query.query_map([principal.user.id], |row| Ok(serde_json::json!({
            "id":row.get::<_,String>(0)?, "username":row.get::<_,String>(1)?,
            "host":row.get::<_,String>(2)?, "port":row.get::<_,u16>(3)?, "sources":row.get::<_,i64>(4)?
        })))?.collect::<rusqlite::Result<Vec<_>>>()
    }) {
        Ok(rows)=>no_store(Json(rows).into_response()),
        Err(_)=>StatusCode::INTERNAL_SERVER_ERROR.into_response()
    }
}

async fn api_remove_email_connection(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let principal = match api_setup_principal(&state, &headers).await {
        Ok(p) => p,
        Err(response) => return response,
    };
    match remove_unused_connection(&state, &principal.user.id, &id) {
        Ok(1) => StatusCode::NO_CONTENT.into_response(),
        Ok(_) => api_error(
            StatusCode::CONFLICT,
            "Connection unavailable or still in use",
        ),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

fn remove_unused_connection(
    state: &AppState,
    user: &str,
    id: &str,
) -> Result<usize, rill_db::DbError> {
    state.pool.with_connection(|db| db.execute(
        "DELETE FROM encrypted_secrets WHERE owner_user_id=?1 AND purpose='email-password'
         AND id=(SELECT password_secret_id FROM email_connections WHERE id=?2 AND owner_user_id=?1)
         AND NOT EXISTS (SELECT 1 FROM source_instances WHERE owner_user_id=?1 AND json_extract(config_json,'$.connectionId')=?2)
         AND NOT EXISTS (SELECT 1 FROM email_connections ec WHERE ec.password_secret_id=encrypted_secrets.id AND ec.id<>?2)",
        rusqlite::params![user,id]))
}

async fn api_create_email_source(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<CreateEmailSourceRequest>,
) -> Response {
    let principal = match api_setup_principal(&state, &headers).await {
        Ok(p) => p,
        Err(response) => return response,
    };
    if state.secrets.is_none() {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Encrypted storage unavailable",
        );
    }
    if request.poll_interval_seconds < 60 || request.name.trim().is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "Invalid email source");
    }
    let mut folders = request.folders;
    if folders.is_empty() {
        folders.push(request.mailbox);
    }
    let sender = request.sender.trim();
    let tag = request.tag.trim();
    if rill_source_email::validate_filters(&folders, sender, tag).is_err() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Check folders, sender address and IMAP keyword",
        );
    }
    let user = principal.user.id;
    let mut config = serde_json::json!({"folders":folders,"sender":sender,"tag":tag,
        "markAsRead":request.mark_as_read,"pollIntervalSeconds":request.poll_interval_seconds,"enabled":true});
    tokio::task::spawn_blocking(move || {
        let new_connection = matches!(request.connection, EmailConnectionInput::New(_));
        let id = match request.connection {
            EmailConnectionInput::Saved { id } => id,
            EmailConnectionInput::New(input) => match save_email_connection(&state, &user, input) {
                Ok(id) => id,
                Err(response) => return response,
            },
        };
        config["connectionId"] = serde_json::json!(id);
        match state.ingestion.register_email_source(
            &request.name,
            &user,
            &config,
            request.delivery_mode,
        ) {
            Ok(source) => no_store(
                (
                    StatusCode::CREATED,
                    Json(SourceRegistrationResponse {
                        id: source.id,
                        visibility_scope: source.visibility_scope,
                    }),
                )
                    .into_response(),
            ),
            Err(error) => {
                if new_connection {
                    let _ = remove_unused_connection(&state, &user, &id);
                }
                ingestion_error(error)
            }
        }
    })
    .await
    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
