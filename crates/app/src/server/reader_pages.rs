const READER_STORY_LIMIT: usize = 20;

async fn reader_digests(State(state): State<AppState>, Query(query): Query<ReaderDigestsQuery>, headers: HeaderMap) -> Response {
    let principal = match reader_or_browser_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(_) => return Redirect::to("/reader/pair").into_response(),
    };
    let csrf = cookie(&headers, principal_csrf_cookie(&principal)).unwrap_or_default();
    let intelligence = state.intelligence.clone();
    let ingestion = state.ingestion.clone();
    let pool = state.pool.clone();
    let user_id = principal.user.id;
    let unread = query.unread.unwrap_or(false);
    let active_stream = query.stream.unwrap_or_else(|| "all".into());
    let data = tokio::task::spawn_blocking(move || {
        let mut editions = intelligence.list_digest_editions(&user_id).map_err(|e| e.to_string())?;
        let mut imported = ingestion.list_imported_digests(&user_id).map_err(|e| e.to_string())?;
        let streams = intelligence.list_streams(&user_id).map_err(|e| e.to_string())?;
        if active_stream != "all" {
            editions.retain(|edition| edition.stream_slug == active_stream);
            let ids: std::collections::HashSet<_> = intelligence.stream_story_ids(&user_id, &active_stream).map_err(|e| e.to_string())?.into_iter().collect();
            for digest in &mut imported { digest.entries.retain(|entry| entry.story_id.as_ref().is_some_and(|id| ids.contains(id))); }
            imported.retain(|digest| !digest.entries.is_empty());
        }
        if unread { editions.retain(|edition| !edition.read); imported.retain(|digest| !digest.read); }
        let preferences = intelligence.user_preferences(&user_id).map_err(|e| e.to_string())?;
        let stream_colors = intelligence.stream_colors(&user_id).map_err(|error| error.to_string())?;
        let date = |timestamp| DateTime::<Utc>::from_timestamp(timestamp, 0)
            .map(|date| date.format("%a, %-d %b %Y · %H:%M UTC").to_string());
        let mut entries = Vec::new();
        for edition in editions {
            entries.push((edition.window_end, edition.stream_name, Some(edition.stream_slug),
                edition.id, edition.read, edition.items.into_iter().map(serde_json::to_value).collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?));
        }
        for digest in imported {
            entries.push((digest.published_at.unwrap_or_default(), digest.title.unwrap_or(digest.source_name), None,
                digest.id, digest.read, digest.entries.into_iter().map(serde_json::to_value).collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?));
        }
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.0));
        // Bound rendered forms even when a single edition has hundreds of articles.
        let total: usize = entries.iter().map(|entry| entry.5.len()).sum();
        let pages = total.div_ceil(READER_STORY_LIMIT).max(1);
        let page = (query.page.unwrap_or(1) as usize).clamp(1, pages);
        let mut skip = (page - 1) * READER_STORY_LIMIT;
        let mut remaining = READER_STORY_LIMIT;
        let mut visible = Vec::new();
        for (timestamp, title, stream, id, finished, items) in entries {
            if remaining == 0 { break; }
            if skip >= items.len() { skip -= items.len(); continue; }
            let end = (skip + remaining).min(items.len());
            visible.push(serde_json::json!({
                "id": id, "finished": finished, "lastPart": end == items.len(),
                "title": title, "stream": stream, "dateLabel": date(timestamp),
                "items": &items[skip..end], "total": items.len(), "continued": skip > 0
            }));
            remaining -= end - skip;
            skip = 0;
        }
        content_cards::digests(&pool, &user_id, &mut visible, "items");
        Ok::<_, String>(serde_json::json!({"title": "Digests", "fontFamily": preferences.font_family,
            "entries": visible, "page": page, "pages": pages, "unread": unread, "streams": streams,
            "streamColors": stream_colors, "activeStream": active_stream}))
    }).await;
    match data {
        Ok(Ok(page)) => no_store(render_page_with_theme(state, "reader-digests", RenderMode::Reader, page, &csrf, false, reader_dark(&headers)).await),
        Ok(Err(failure)) => { error!(error = %failure, "reader digests loading failed"); api_error(StatusCode::INTERNAL_SERVER_ERROR, "digests unavailable") }
        Err(failure) => { error!(error = %failure, "reader digests task failed"); api_error(StatusCode::INTERNAL_SERVER_ERROR, "digests unavailable") }
    }
}

async fn reader_finish_digest(
    State(state): State<AppState>, Path((kind, id)): Path<(String, String)>,
    headers: HeaderMap, Form(form): Form<ReaderReadForm>,
) -> Response {
    let principal = match reader_or_browser_write_principal(&state, &headers, &form.csrf_token).await {
        Ok(principal) => principal,
        Err(response) => return response,
    };
    let service = state.intelligence.clone();
    match tokio::task::spawn_blocking(move || service.set_digest_finished(&principal.user.id, &kind, &id, form.read)).await {
        Ok(Ok(())) => Redirect::to(reader_return_path(form.return_to.as_deref()).unwrap_or("/reader/digests")).into_response(),
        Ok(Err(error)) => intelligence_error(error),
        Err(_) => api_error(StatusCode::INTERNAL_SERVER_ERROR, "digest progress unavailable"),
    }
}

async fn reader_digest_read(State(state): State<AppState>, Path((kind, digest_id)): Path<(String, String)>, headers: HeaderMap, Form(form): Form<CsrfForm>) -> Response {
    let principal = match reader_or_browser_write_principal(&state, &headers, &form.csrf_token).await {
        Ok(principal) => principal,
        Err(response) => return response,
    };
    let service = state.intelligence.clone();
    match tokio::task::spawn_blocking(move || service.mark_digest_read(&principal.user.id, &kind, &digest_id)).await {
        Ok(Ok(())) => Redirect::to("/reader/digests").into_response(),
        Ok(Err(error)) => intelligence_error(error),
        Err(_) => api_error(StatusCode::INTERNAL_SERVER_ERROR, "digest could not be marked read"),
    }
}

async fn reader_feed(
    State(state): State<AppState>,
    Query(query): Query<ReaderPageQuery>,
    headers: HeaderMap,
) -> Response {
    let principal = match reader_or_browser_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(_) => return Redirect::to("/reader/pair").into_response(),
    };
    let csrf = cookie(&headers, principal_csrf_cookie(&principal)).unwrap_or_default();
    let slug = if principal.kind == SessionKind::Reader {
        let auth = state.auth.clone();
        let user_id = principal.user.id.clone();
        let session_id = principal.session_id.clone();
        tokio::task::spawn_blocking(move || auth.reader_selected_stream(&user_id, &session_id))
            .await
            .ok()
            .and_then(Result::ok)
            .flatten()
            .unwrap_or_else(|| "all".to_owned())
    } else {
        "all".to_owned()
    };
    let page_number = query.page.unwrap_or(1);
    if !(1..=5).contains(&page_number) {
        return api_error(StatusCode::NOT_FOUND, "reader page not found");
    }
    let page = match load_stream_feed(
        &state,
        &principal.user.id,
        &principal.user.username,
        &slug,
        if query.unread.unwrap_or(false) { "reader-unread" } else { "reader" },
        page_number,
        READER_STORY_LIMIT,
    )
    .await
    {
        Ok(page) => page,
        Err(response) => return response,
    };
    render_page_with_theme(state, "reader-feed", RenderMode::Reader, page, &csrf, false, reader_dark(&headers)).await
}

async fn login_page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if browser_principal(&state, &headers).await.is_ok() {
        return Redirect::to("/digests").into_response();
    }
    no_store(render_login(state, None).await)
}

async fn login_form(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<LoginForm>,
) -> Response {
    if !valid_origin(&headers, &state.trusted_origins) {
        return api_error(StatusCode::FORBIDDEN, "origin rejected");
    }
    let rate_key = peer.ip().to_string();
    if !state
        .login_limiter
        .attempt(&rate_key, 5, Duration::from_secs(600))
    {
        state
            .metrics
            .observe("authentication", Duration::ZERO, false, 0);
        return with_status(
            no_store(render_login(state, Some("Too many attempts. Try later.")).await),
            StatusCode::TOO_MANY_REQUESTS,
        );
    }
    let user_agent = user_agent(&headers);
    let ip_summary = ip_summary(peer.ip());
    let auth = state.auth.clone();
    let login = form.login;
    let password = Zeroizing::new(form.password);
    let result = tokio::task::spawn_blocking(move || {
        auth.authenticate(&login, &password, user_agent.as_deref(), Some(&ip_summary))
    })
    .await;
    match result {
        Ok(Ok(session)) => {
            state.login_limiter.clear(&rate_key);
            session_redirect(&state, session)
        }
        Ok(Err(_)) => {
            state
                .metrics
                .observe("authentication", Duration::ZERO, false, 0);
            no_store(render_login(state, Some("Invalid username or password.")).await)
        }
        Err(failure) => {
            error!(error = %failure, "authentication task failed");
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "authentication unavailable",
            )
        }
    }
}

async fn render_login(state: AppState, error: Option<&str>) -> Response {
    render_page(
        state,
        "modern-login",
        RenderMode::Modern,
        LoginPageModel {
            title: "Sign in to Rill".to_owned(),
            error: error.map(str::to_owned),
        },
        "",
        false,
    )
    .await
}

async fn reader_stream(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(query): Query<ReaderPageQuery>,
    headers: HeaderMap,
) -> Response {
    let principal = match reader_or_browser_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(_) => return Redirect::to("/reader/pair").into_response(),
    };
    let csrf = cookie(&headers, principal_csrf_cookie(&principal)).unwrap_or_default();
    let page_number = query.page.unwrap_or(1);
    if !(1..=5).contains(&page_number) {
        return api_error(StatusCode::NOT_FOUND, "reader page not found");
    }
    let page = match load_stream_feed(
        &state,
        &principal.user.id,
        &principal.user.username,
        &slug,
        if query.unread.unwrap_or(false) { "reader-unread" } else { "reader" },
        page_number,
        READER_STORY_LIMIT,
    )
    .await
    {
        Ok(page) => page,
        Err(response) => return response,
    };
    if principal.kind == SessionKind::Reader {
        let auth = state.auth.clone();
        let user_id = principal.user.id;
        let session_id = principal.session_id;
        let selected_slug = slug.clone();
        if let Ok(Err(error)) = tokio::task::spawn_blocking(move || {
            auth.set_reader_selected_stream(&user_id, &session_id, &selected_slug)
        })
        .await
        {
            return auth_error(error);
        }
    }
    render_page_with_theme(state, "reader-feed", RenderMode::Reader, page, &csrf, false, reader_dark(&headers)).await
}

async fn reader_story(
    State(state): State<AppState>,
    Path(story_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let principal = match reader_or_browser_principal(&state, &headers).await {
        Ok(principal) => principal,
        Err(_) => return Redirect::to("/reader/pair").into_response(),
    };
    let csrf = cookie(&headers, principal_csrf_cookie(&principal)).unwrap_or_default();
    render_story_page(state, principal, story_id, true, &csrf, reader_dark(&headers)).await
}

async fn render_story_page(
    state: AppState,
    principal: Principal,
    story_id: String,
    reader: bool,
    csrf: &str,
    dark: bool,
) -> Response {
    let intelligence = state.intelligence.clone();
    let user_id = principal.user.id.clone();
    let username = principal.user.username;
    let detail = tokio::task::spawn_blocking(move || {
        let detail = intelligence.story_detail(&user_id, &story_id)?;
        let preferences = intelligence.user_preferences(&user_id)?;
        Ok::<_, IntelligenceError>((detail, preferences))
    })
    .await;
    let (detail, preferences) = match detail {
        Ok(Ok(detail)) => detail,
        Ok(Err(error)) => return intelligence_error(error),
        Err(failure) => {
            error!(error = %failure, "story loading task failed");
            return api_error(StatusCode::INTERNAL_SERVER_ERROR, "story unavailable");
        }
    };
    let streams = if reader { Vec::new() } else { shell_streams(&state, &principal.user.id) };
    let template = if reader {
        "reader-story"
    } else {
        "modern-story"
    };
    let mode = if reader {
        RenderMode::Reader
    } else {
        RenderMode::Modern
    };
    let mut page = story_page_model(detail, username, preferences.font_family, streams, reader);
    content_cards::story(&state.pool, &principal.user.id, &mut page);
    render_page_with_theme(
        state,
        template,
        mode,
        page,
        csrf,
        !reader,
        dark,
    )
    .await
}

async fn reader_story_read(
    State(state): State<AppState>,
    Path(story_id): Path<String>,
    headers: HeaderMap,
    Form(form): Form<ReaderReadForm>,
) -> Response {
    let principal = match reader_or_browser_write_principal(&state, &headers, &form.csrf_token).await {
        Ok(principal) => principal,
        Err(response) => return response,
    };
    let intelligence = state.intelligence.clone();
    let user_id = principal.user.id;
    let task_story_id = story_id.clone();
    let result = tokio::task::spawn_blocking(move || {
        intelligence.set_story_read(&user_id, &task_story_id, form.read)
    })
    .await;
    match result {
        Ok(Ok(())) => {
            let target = reader_return_path(form.return_to.as_deref());
            Redirect::to(target.unwrap_or(&format!("/reader/story/{story_id}"))).into_response()
        },
        Ok(Err(error)) => intelligence_error(error),
        Err(failure) => {
            error!(error = %failure, "reader read-state task failed");
            api_error(StatusCode::INTERNAL_SERVER_ERROR, "read state unavailable")
        }
    }
}

async fn reader_story_variant(
    State(state): State<AppState>,
    Path(story_id): Path<String>,
    headers: HeaderMap,
    Form(form): Form<ReaderVariantForm>,
) -> Response {
    let principal = match reader_or_browser_write_principal(&state, &headers, &form.csrf_token).await {
        Ok(principal) => principal,
        Err(response) => return response,
    };
    let intelligence = state.intelligence.clone();
    let user_id = principal.user.id;
    let document_id = form.document_id;
    let task_story_id = story_id.clone();
    let result = tokio::task::spawn_blocking(move || {
        intelligence.select_story_variant(&user_id, &task_story_id, &document_id)
    })
    .await;
    match result {
        Ok(Ok(())) => Redirect::to(&format!("/reader/story/{story_id}")).into_response(),
        Ok(Err(error)) => intelligence_error(error),
        Err(failure) => {
            error!(error = %failure, "reader variant task failed");
            api_error(StatusCode::INTERNAL_SERVER_ERROR, "variant unavailable")
        }
    }
}


fn reader_return_path(value: Option<&str>) -> Option<&str> {
    let value = value?;
    let (path, query) = value.split_once('?').unwrap_or((value, ""));
    let is_slug = |slug: &str| !slug.is_empty() && slug.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_');
    match path {
        "/reader" => query.is_empty().then_some(value),
        "/reader/digests" => (query.is_empty() || query.split('&').all(|field| {
            field == "unread=true" || field.strip_prefix("stream=").is_some_and(is_slug)
                || field.strip_prefix("page=").and_then(|page| page.parse::<u32>().ok()).is_some_and(|page| page > 0)
        })).then_some(value),
        _ => (path.strip_prefix("/reader/stream/").is_some_and(is_slug)
            && (query.is_empty() || query.split('&').all(|field| {
                field == "unread=true" || field.strip_prefix("page=").and_then(|page| page.parse::<u32>().ok()).is_some_and(|page| (1..=5).contains(&page))
            })))
            .then_some(value),
    }
}


fn reader_dark(headers: &HeaderMap) -> bool {
    cookie(headers, "rill_theme").as_deref() == Some("dark")
}
