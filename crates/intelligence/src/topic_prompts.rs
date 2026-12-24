fn validate_topic_prompt(prompt: Option<&str>) -> Result<(), IntelligenceError> {
    if prompt.is_some_and(|text| text.chars().count() > 4000) {
        return Err(IntelligenceError::Invalid(
            "topic instructions are too long".into(),
        ));
    }
    Ok(())
}

fn assigned_topic<'a>(candidate: &Candidate, streams: &'a [StreamView]) -> Option<&'a StreamView> {
    streams
        .iter()
        .find(|stream| stream.slug != "all" && matches_filter(candidate, &stream.filter))
}

impl IntelligenceService {
    pub(crate) fn topic_prompt(
        &self,
        user: &str,
        document: &str,
    ) -> Result<String, IntelligenceError> {
        let streams = self.list_streams(user)?;
        if !streams.iter().any(|stream| stream.summary_prompt.is_some()) {
            return Ok(String::new());
        }
        let stories = self.load_candidates(
            user,
            &self.embedding.identity(),
            &AffinityScores::new(),
            None,
            false,
            Some(document),
        )?;
        Ok(stories
            .first()
            .and_then(|story| assigned_topic(story, &streams))
            .and_then(|stream| stream.summary_prompt.clone())
            .unwrap_or_default())
    }

    fn refresh_topic_prompts(&self, user: &str) -> Result<(), IntelligenceError> {
        let mut previous = {
            let conn = self.pool.connection()?;
            let mut query = conn.prepare("SELECT document_id,topic_prompt FROM user_document_presentations WHERE user_id=?1 AND topic_prompt<>''")?;
            query
                .query_map([user], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<HashMap<_, _>>>()?
        };
        let streams = self.list_streams(user)?;
        if streams.iter().any(|s| s.summary_prompt.is_some())
            && !self.user_preferences(user)?.ai_free_mode
        {
            let stories = self.load_candidates(
                user,
                &self.embedding.identity(),
                &AffinityScores::new(),
                Some((0, i64::MAX)),
                false,
                None,
            )?;
            for story in stories {
                if let Some(prompt) =
                    assigned_topic(&story, &streams).and_then(|s| s.summary_prompt.as_ref())
                {
                    if previous.get(&story.document_id) == Some(prompt) {
                        previous.remove(&story.document_id);
                    } else {
                        previous.insert(story.document_id, prompt.clone());
                    }
                }
            }
        }
        for document in previous.into_keys() {
            self.jobs.enqueue(
                JobKind::GenerateSummary,
                &json!({"documentId":document,"presentationUser":user}),
                EnqueueOptions {
                    priority: -10,
                    ..Default::default()
                },
            )?;
        }
        Ok(())
    }
}
