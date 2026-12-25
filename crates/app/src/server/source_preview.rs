#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewInstructions {
    item_id: Option<String>,
    card_types: Option<Vec<String>>,
    #[serde(default)]
    prompt: String,
}

async fn api_source_images(
    State(state): State<AppState>,
    Path(source): Path<String>,
    headers: HeaderMap,
    Json(request): Json<SourceEnabledRequest>,
) -> Response {
    let principal = match api_setup_principal(&state, &headers).await {
        Ok(p) => p,
        Err(response) => return response,
    };
    let user = principal.user.id;
    let result = tokio::task::spawn_blocking(move || state.pool.with_connection(|db| {
        if request.enabled {
            db.execute("INSERT INTO source_image_permissions(user_id,source_id)
                SELECT ?1,?2 WHERE EXISTS(SELECT 1 FROM source_access WHERE source_instance_id=?2 AND (user_id=?1 OR user_id IS NULL))
                ON CONFLICT DO NOTHING", rusqlite::params![user,source])?;
            db.query_row("SELECT EXISTS(SELECT 1 FROM source_image_permissions WHERE user_id=?1 AND source_id=?2)", rusqlite::params![user,source], |row| row.get::<_, bool>(0))
        } else {
            db.execute("DELETE FROM source_image_permissions WHERE user_id=?1 AND source_id=?2", rusqlite::params![user,source])?;
            Ok(true)
        }
    })).await;
    match result {
        Ok(Ok(true)) => StatusCode::NO_CONTENT.into_response(),
        Ok(Ok(false)) => StatusCode::NOT_FOUND.into_response(),
        _ => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "image preference unavailable",
        ),
    }
}

async fn api_source_preview(
    State(state): State<AppState>,
    Path(source): Path<String>,
    headers: HeaderMap,
    Json(request): Json<PreviewInstructions>,
) -> Response {
    let principal = match api_setup_principal(&state, &headers).await {
        Ok(p) => p,
        Err(response) => return response,
    };
    if request.card_types.as_ref().is_some_and(|kinds| !rill_model_api::valid_card_kinds(kinds)) {
        return api_error(StatusCode::BAD_REQUEST, "Select at least one valid card type without duplicates.");
    }
    if request.prompt.chars().count() > 4000 {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Instructions exceed 4,000 characters.",
        );
    }
    let user = principal.user.id;
    let admin = principal.user.role == Role::Admin;
    let run = request.item_id.is_some();
    let pool = state.pool.clone();
    let owner = user.clone();
    let result = tokio::task::spawn_blocking(move || pool.with_connection(|db| {
        let mut query = db.prepare("SELECT ri.id,coalesce(nullif(ri.title,''),substr(ri.body_text,1,80),'Untitled'),
            substr(coalesce(nullif(ri.body_text,''),ri.body_html,''),1,32000),ri.author,ri.source_url,si.name,
            si.card_types,EXISTS(SELECT 1 FROM json_each(ri.media_json) WHERE value->>'$.kind'='image')
            FROM raw_items ri JOIN source_instances si ON si.id=ri.source_instance_id
            WHERE si.id=?1 AND (si.owner_user_id=?2 OR ?3) AND ri.deleted_at IS NULL
              AND (?4 IS NULL OR ri.id=?4)
            ORDER BY ri.fetched_at DESC,ri.id LIMIT 20")?;
        query.query_map(rusqlite::params![source,owner,admin,request.item_id], |row| {
            let text: String = row.get(2)?;
            let types: String = row.get(6)?;
            Ok((row.get::<_,String>(0)?, rill_model_api::SummaryRequest {
                title:row.get(1)?,text,author:row.get(3)?,canonical_url:row.get(4)?,source:row.get(5)?,
                language:None,card_input:Some(rill_model_api::CardInput {
                    kinds:request.card_types.clone().unwrap_or_else(|| serde_json::from_str(&types).unwrap_or_default()),
                    has_image:row.get(7)?,
                }),custom_instruction:Some(request.prompt.trim().to_owned())
            }))
        })?.collect::<rusqlite::Result<Vec<_>>>()
    })).await;
    let Ok(Ok(items)) = result else {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Samples unavailable.");
    };
    if !run {
        return no_store(
            Json(
                items
                    .into_iter()
                    .map(|(id, item)| {
                        serde_json::json!({
                            "id":id,"title":item.title,"text":item.text,"url":item.canonical_url
                        })
                    })
                    .collect::<Vec<_>>(),
            )
            .into_response(),
        );
    }
    let Some((_, item)) = items.into_iter().next() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match state.intelligence.preview_summary(&user, item).await {
        Ok(value) => no_store(Json(value).into_response()),
        Err(IntelligenceError::Invalid(message)) => no_store(
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error":message})),
            )
                .into_response(),
        ),
        Err(_) => api_error(
            StatusCode::BAD_GATEWAY,
            "The summary model could not run. Try again.",
        ),
    }
}
