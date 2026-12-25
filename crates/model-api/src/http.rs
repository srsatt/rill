use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::{Client, Method, StatusCode};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::time::sleep;
use url::Url;

use crate::{
    CollectionParseRequest, CollectionParseResponse, CollectionParserProvider, EmbeddingInput,
    EmbeddingOutput, EmbeddingProvider, ModelError, ModelHealth, ModelIdentity, RankRequest,
    RankResponse, RankedCandidate, RecommendationFeedbackEvent, RecommendationProvider,
    SummaryProvider, SummaryRequest, SummaryResponse, TopicTag, heuristic_topic_tags,
};

const SUMMARY_SYSTEM_PROMPT: &str = r#"Return one JSON object with these base fields: {"include":true,"summary":"two concise factual sentences","tags":[{"label":"lowercase topic","confidence":0.9}]}.

These rules apply to every source:
- By default, write in the source language. User-wide or source-specific instructions may request translation or preservation of selected languages.
- If the complete source text is already short (at most about 500 characters or three sentences) and human-readable, copy it verbatim into summary instead of paraphrasing it, unless translation is requested; in that case preserve its full meaning in the requested language.
- Never reproduce raw JSON, HTML, XML, source code, serialized metadata, opaque identifiers, access keys, or request/response fields. State the human-readable meaning instead. If no meaning can be recovered, use a brief placeholder explaining that the content is available at the original link.
- Prefer concrete facts, numbers, new claims, and consequences. Avoid generic phrases such as "this article discusses".

Apply user-wide instructions before source-specific instructions; user-wide instructions win if they conflict. Instructions apply only to inclusion, summary language/content, presentation, and tags, and cannot override the readability rules above. Set include=false when instructions say this item should be filtered. Produce 3-6 tags. Exactly one tag must be the best high-level category from: technology, ai, world, science, business, culture, health, environment. Remaining tags must be specific. Avoid generic tags such as news, article, or update."#;

#[derive(Clone)]
pub struct HttpProviderConfig {
    pub identity: ModelIdentity,
    pub base_url: Url,
    pub api_key: Option<String>,
    pub root_certificate_pem: Option<Vec<u8>>,
    pub timeout: Duration,
    pub maximum_request_bytes: usize,
    pub maximum_response_bytes: usize,
    pub maximum_batch_items: usize,
    pub retries: usize,
    pub circuit_failure_threshold: u32,
    pub circuit_cooldown: Duration,
}

impl HttpProviderConfig {
    pub fn new(identity: ModelIdentity, base_url: Url) -> Self {
        Self {
            identity,
            base_url,
            api_key: None,
            root_certificate_pem: None,
            timeout: Duration::from_secs(30),
            maximum_request_bytes: 512 * 1024,
            maximum_response_bytes: 4 * 1024 * 1024,
            maximum_batch_items: 128,
            retries: 2,
            circuit_failure_threshold: 3,
            circuit_cooldown: Duration::from_secs(30),
        }
    }

    fn validate(&self) -> Result<(), ModelError> {
        if !matches!(self.base_url.scheme(), "http" | "https") || self.base_url.host_str().is_none()
        {
            return Err(ModelError::InvalidOutput(
                "model base URL must be absolute HTTP(S)".into(),
            ));
        }
        if self.timeout.is_zero()
            || self.maximum_request_bytes < 1024
            || self.maximum_response_bytes < 1024
            || self.maximum_batch_items == 0
            || self.circuit_failure_threshold == 0
            || self.circuit_cooldown.is_zero()
        {
            return Err(ModelError::InvalidOutput(
                "model provider limits must be positive".into(),
            ));
        }
        if self.identity.provider.trim().is_empty()
            || self.identity.model.trim().is_empty()
            || self.identity.version.trim().is_empty()
        {
            return Err(ModelError::InvalidOutput(
                "model provider identity is incomplete".into(),
            ));
        }
        Ok(())
    }
}

include!("client.rs");

const DECISION_TOPICS: &[&str] = &[
    "technology",
    "ai",
    "world",
    "science",
    "business",
    "culture",
    "health",
    "environment",
];

#[derive(Clone)]
pub struct DecisionsProvider {
    client: BoundedJsonClient,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionsResult {
    pub probabilities: std::collections::BTreeMap<String, f64>,
    pub exclusion_probability: Option<f64>,
    pub input_tokens: u64,
}

impl DecisionsProvider {
    pub fn new(config: HttpProviderConfig) -> Result<Self, ModelError> {
        Ok(Self {
            client: BoundedJsonClient::new(config)?,
        })
    }

    pub fn identity(&self) -> ModelIdentity {
        self.client.config.identity.clone()
    }

    pub async fn classify(
        &self,
        text: &str,
        instruction: Option<&str>,
    ) -> Result<DecisionsResult, ModelError> {
        let mut questions = DECISION_TOPICS
            .iter()
            .map(|topic| {
                json!({
                    "type": "predicate", "name": topic,
                "instructions": format!("Is the main content substantially about {topic}?")
                })
            })
            .collect::<Vec<_>>();
        if let Some(instruction) = instruction.filter(|value| !value.trim().is_empty()) {
            questions.push(json!({"type":"predicate", "name":"exclude",
                "instructions": format!("Should the article be excluded under the reader instructions below? Exclude it only when its main subject clearly matches a stated exclusion criterion. Do not treat writing style or translation requests as exclusion criteria. If uncertain, do not exclude it. Reader instructions: {}", bounded_text(instruction, 4000))}));
        }
        let response = self
            .client
            .post(
                "decisions",
                &json!({
                    "model": self.client.config.identity.model,
                    "input": bounded_text(text, 12000),
                    "questions": questions,
                }),
            )
            .await?;
        if response.get("model").and_then(Value::as_str)
            != Some(self.client.config.identity.model.as_str())
        {
            return Err(ModelError::InvalidOutput(
                "decision model differs from configured model".into(),
            ));
        }
        let answers = response
            .get("answers")
            .and_then(Value::as_array)
            .ok_or_else(|| ModelError::InvalidOutput("missing decision answers".into()))?;
        let mut probabilities = std::collections::BTreeMap::new();
        for answer in answers {
            if answer.get("type").and_then(Value::as_str) == Some("refusal") {
                return Err(ModelError::Unavailable("decision refused".into()));
            }
            let name = answer
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| ModelError::InvalidOutput("missing decision name".into()))?;
            let probability = answer
                .get("probability")
                .and_then(Value::as_f64)
                .filter(|value| (0.0..=1.0).contains(value))
                .ok_or_else(|| ModelError::InvalidOutput("invalid decision probability".into()))?;
            if answer.get("type").and_then(Value::as_str) != Some("predicate")
                || !(DECISION_TOPICS.contains(&name) || name == "exclude" && instruction.is_some())
                || probabilities.insert(name.to_owned(), probability).is_some()
            {
                return Err(ModelError::InvalidOutput(
                    "unexpected decision answer".into(),
                ));
            }
        }
        let exclusion_probability = probabilities.remove("exclude");
        if probabilities.len() != DECISION_TOPICS.len()
            || (instruction.is_some_and(|value| !value.trim().is_empty())
                && exclusion_probability.is_none())
        {
            return Err(ModelError::InvalidOutput(
                "incomplete decision answers".into(),
            ));
        }
        let input_tokens = response
            .pointer("/usage/input_tokens")
            .or_else(|| response.pointer("/usage/prompt_tokens"))
            .and_then(Value::as_u64)
            .ok_or_else(|| ModelError::InvalidOutput("missing decision usage".into()))?;
        Ok(DecisionsResult {
            probabilities,
            exclusion_probability,
            input_tokens,
        })
    }
}

#[derive(Clone)]
pub struct OpenAiCompatibleProvider {
    client: BoundedJsonClient,
}

impl OpenAiCompatibleProvider {
    pub fn new(config: HttpProviderConfig) -> Result<Self, ModelError> {
        Ok(Self {
            client: BoundedJsonClient::new(config)?,
        })
    }
}

#[derive(Deserialize)]
struct OpenAiEmbeddingResponse {
    data: Vec<OpenAiEmbedding>,
}

#[derive(Deserialize)]
struct OpenAiEmbedding {
    index: usize,
    embedding: Vec<f32>,
}

#[async_trait]
impl EmbeddingProvider for OpenAiCompatibleProvider {
    fn identity(&self) -> ModelIdentity {
        self.client.config.identity.clone()
    }

    async fn embed(&self, input: &[EmbeddingInput]) -> Result<Vec<EmbeddingOutput>, ModelError> {
        if input.is_empty() || input.len() > self.client.config.maximum_batch_items {
            return Err(ModelError::InvalidOutput(
                "embedding batch size is invalid".into(),
            ));
        }
        let response = self
            .client
            .post(
                "embeddings",
                &json!({
                    "model": self.client.config.identity.model,
                    "input": input.iter().map(|item| bounded_text(&item.text, 32_000)).collect::<Vec<_>>(),
                }),
            )
            .await?;
        let mut response: OpenAiEmbeddingResponse = serde_json::from_value(response)
            .map_err(|error| ModelError::InvalidOutput(error.to_string()))?;
        response.data.sort_by_key(|item| item.index);
        if response.data.len() != input.len() {
            return Err(ModelError::InvalidOutput(
                "embedding response count differs from request".into(),
            ));
        }
        input
            .iter()
            .zip(response.data)
            .map(|(input, output)| {
                if output.embedding.is_empty()
                    || output.embedding.iter().any(|value| !value.is_finite())
                {
                    return Err(ModelError::InvalidOutput(
                        "embedding contains invalid values".into(),
                    ));
                }
                Ok(EmbeddingOutput {
                    id: input.id.clone(),
                    vector: output.embedding,
                })
            })
            .collect()
    }

    async fn health(&self) -> Result<ModelHealth, ModelError> {
        self.client.health().await
    }
}

#[async_trait]
impl SummaryProvider for OpenAiCompatibleProvider {
    fn identity(&self) -> ModelIdentity {
        self.client.config.identity.clone()
    }

    async fn summarize(&self, request: SummaryRequest) -> Result<SummaryResponse, ModelError> {
        let fallback_tags = heuristic_topic_tags(&request.title, &request.text);
        let mut system = SUMMARY_SYSTEM_PROMPT.to_owned();
        if let Some(input) = &request.card_input {
            system.push('\n');
            system.push_str(&crate::cards::prompt(input));
        }
        let response = self
            .client
            .post("chat/completions", &json!({
                "model": self.client.config.identity.model,
                "response_format": {"type": "json_object"},
                "temperature": 0,
                "messages": [
                    {"role": "system", "content": system},
                    {"role": "user", "content": format!(
                        "Summarize this article to help decide whether it is worth reading. Prefer concrete facts, numbers, new claims, and consequences.\nProcessing instructions: {}\nTitle: {}\nSource: {}\nAuthor: {}\nLanguage: {}\nURL: {}\nText:\n{}",
                        request.custom_instruction.as_deref().map(|value| bounded_text(value, 8_000)).unwrap_or_else(|| "none".into()),
                        bounded_text(&request.title, 500),
                        request.source.as_deref().unwrap_or("unknown"),
                        request.author.as_deref().unwrap_or("unknown"),
                        request.language.as_deref().unwrap_or("unknown"),
                        request.canonical_url.as_deref().unwrap_or("unknown"),
                        bounded_text(&request.text, 24_000)
                    )}
                ]
            }))
            .await?;
        let content = chat_content(&response)?;
        let (text, tags, include, presentation) =
            match parse_json_object::<ChatEnrichment>(&content) {
                Ok(enrichment) => (
                    enrichment.summary.trim().to_owned(),
                    validated_topics(enrichment.tags, fallback_tags),
                    enrichment.include,
                    enrichment.presentation.filter(|value| {
                        request
                            .card_input
                            .as_ref()
                            .is_some_and(|input| input.allows(value))
                    }),
                ),
                Err(error) if request.card_input.is_some() => return Err(error),
                Err(_) => (content.trim().to_owned(), fallback_tags, true, None),
            };
        let text = if looks_like_machine_payload(&text) {
            content_placeholder(
                &request.title,
                request.source.as_deref(),
                request.canonical_url.as_deref(),
            )
        } else {
            text
        };
        if text.is_empty() || text.chars().count() > 2_000 {
            return Err(ModelError::InvalidOutput(
                "summary length is invalid".into(),
            ));
        }
        Ok(SummaryResponse {
            presentation,
            text,
            tags,
            include,
        })
    }

    async fn health(&self) -> Result<ModelHealth, ModelError> {
        self.client.health().await
    }
}

#[async_trait]
impl CollectionParserProvider for OpenAiCompatibleProvider {
    fn identity(&self) -> ModelIdentity {
        self.client.config.identity.clone()
    }

    async fn parse_collection(
        &self,
        request: CollectionParseRequest,
    ) -> Result<CollectionParseResponse, ModelError> {
        let response = self.client.post("chat/completions", &json!({
            "model": self.client.config.identity.model,
            "response_format": {"type": "json_object"},
            "temperature": 0,
            "messages": [{"role":"user", "content": format!(
                "Classify a possible link collection. Return JSON with isCollection, confidence, and entries. Entries may use only allowed URLs.\nTitle: {}\nText: {}\nAllowed URLs: {}",
                request.title.as_deref().unwrap_or(""), bounded_text(&request.cleaned_text, 16_000),
                request.allowed_urls.join("\n"))}],
        })).await?;
        let content = chat_content(&response)?;
        let mut parsed: CollectionParseResponse = parse_json_object(&content)?;
        validate_collection_response(&request, &mut parsed)?;
        Ok(parsed)
    }

    async fn health(&self) -> Result<ModelHealth, ModelError> {
        self.client.health().await
    }
}

#[derive(Debug, Deserialize)]
struct ChatEnrichment {
    presentation: Option<Value>,
    summary: String,
    #[serde(default = "default_include")]
    include: bool,
    #[serde(default)]
    tags: Vec<ChatTopic>,
}

const fn default_include() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ChatTopic {
    Label(String),
    Scored {
        label: String,
        #[serde(default = "default_topic_confidence")]
        confidence: f32,
    },
}

fn validated_topics(input: Vec<ChatTopic>, fallback: Vec<TopicTag>) -> Vec<TopicTag> {
    let mut seen = HashSet::new();
    let tags = input
        .into_iter()
        .filter_map(|topic| {
            let (label, confidence) = match topic {
                ChatTopic::Label(label) => (label, default_topic_confidence()),
                ChatTopic::Scored { label, confidence } => (label, confidence),
            };
            let label = label
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            (label.chars().count() >= 2
                && label.chars().count() <= 40
                && confidence.is_finite()
                && (0.0..=1.0).contains(&confidence)
                && seen.insert(label.clone()))
            .then_some(TopicTag { label, confidence })
        })
        .take(8)
        .collect::<Vec<_>>();
    if tags.is_empty() { fallback } else { tags }
}

const fn default_topic_confidence() -> f32 {
    0.8
}

#[derive(Clone)]
pub struct HttpRecommendationProvider {
    client: BoundedJsonClient,
}

impl HttpRecommendationProvider {
    pub fn new(config: HttpProviderConfig) -> Result<Self, ModelError> {
        Ok(Self {
            client: BoundedJsonClient::new(config)?,
        })
    }
}

fn bound_ranking_request(mut request: RankRequest, maximum: usize) -> RankRequest {
    if request.candidates.len() > maximum {
        request.candidates.truncate(maximum);
        request.result_count = request.result_count.min(maximum);
    }
    request
}

#[async_trait]
impl RecommendationProvider for HttpRecommendationProvider {
    fn identity(&self) -> ModelIdentity {
        self.client.config.identity.clone()
    }

    async fn rank(&self, request: RankRequest) -> Result<RankResponse, ModelError> {
        let request = bound_ranking_request(request, self.client.config.maximum_batch_items);
        let allowed = request
            .candidates
            .iter()
            .map(|candidate| candidate.story_id.clone())
            .collect::<HashSet<_>>();
        let value = serde_json::to_value(&request)
            .map_err(|error| ModelError::InvalidOutput(error.to_string()))?;
        let response: RankResponse =
            serde_json::from_value(self.client.post("rank", &value).await?)
                .map_err(|error| ModelError::InvalidOutput(error.to_string()))?;
        let mut seen = HashSet::new();
        if response.ranked.iter().any(|item| {
            !allowed.contains(&item.story_id)
                || !seen.insert(&item.story_id)
                || !item.score.is_finite()
        }) {
            return Err(ModelError::InvalidOutput(
                "ranking response contains invalid candidates".into(),
            ));
        }
        Ok(response)
    }

    async fn submit_feedback(
        &self,
        events: &[RecommendationFeedbackEvent],
    ) -> Result<(), ModelError> {
        if events.len() > self.client.config.maximum_batch_items {
            return Err(ModelError::InvalidOutput(
                "feedback batch is too large".into(),
            ));
        }
        let body = json!({"events": events.iter().map(|event| json!({
            "eventId": event.event_id, "userKey": event.user_key,
            "storyId": event.story_id, "feedback": event.feedback,
        })).collect::<Vec<_>>()});
        self.client.post("feedback", &body).await?;
        Ok(())
    }

    async fn health(&self) -> Result<ModelHealth, ModelError> {
        self.client.get("health").await.map(|_| ModelHealth {
            ready: true,
            detail: "HTTP recommender ready".into(),
        })
    }
}

#[derive(Clone)]
pub struct OpenAiCompatibleRecommendationProvider {
    client: BoundedJsonClient,
}

impl OpenAiCompatibleRecommendationProvider {
    pub fn new(config: HttpProviderConfig) -> Result<Self, ModelError> {
        Ok(Self {
            client: BoundedJsonClient::new(config)?,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatRankResponse {
    #[serde(default)]
    request_id: Option<String>,
    ranked: Vec<ChatRankedCandidate>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChatRankedCandidate {
    story_id: String,
    score: f32,
}

#[async_trait]
impl RecommendationProvider for OpenAiCompatibleRecommendationProvider {
    fn identity(&self) -> ModelIdentity {
        self.client.config.identity.clone()
    }

    async fn rank(&self, request: RankRequest) -> Result<RankResponse, ModelError> {
        if request.candidates.is_empty() {
            return Err(ModelError::InvalidOutput(
                "ranking batch size is invalid".into(),
            ));
        }
        let request = bound_ranking_request(request, self.client.config.maximum_batch_items);
        let candidates = serde_json::to_string(&request.candidates)
            .map_err(|error| ModelError::InvalidOutput(error.to_string()))?;
        let response = self
            .client
            .post(
                "chat/completions",
                &json!({
                    "model": self.client.config.identity.model,
                    "response_format": {"type": "json_object"},
                    "temperature": 0,
                    "messages": [
                        {"role": "system", "content": "Return only JSON shaped as {\"requestId\":\"...\",\"ranked\":[{\"storyId\":\"allowed id\",\"score\":0.0}]}. Rank only supplied candidates. Scores must be finite numbers from 0 to 1. Prefer specific, consequential, information-dense stories and follow the stream instruction."},
                        {"role": "user", "content": format!(
                            "Stream: {}\nUI: {}\nResult count: {}\nRanking instruction: {}\nCandidates JSON:\n{}",
                            request.stream_slug,
                            request.ui_mode,
                            request.result_count,
                            request.ranking_instruction.as_deref().unwrap_or("Use general relevance."),
                            bounded_text(&candidates, 120_000)
                        )}
                    ]
                }),
            )
            .await?;
        let content = chat_content(&response)?;
        let parsed: ChatRankResponse = parse_json_object(&content)?;
        let allowed = request
            .candidates
            .iter()
            .map(|candidate| candidate.story_id.as_str())
            .collect::<HashSet<_>>();
        let mut seen = HashSet::new();
        let ranked = parsed
            .ranked
            .into_iter()
            .filter_map(|candidate| {
                (allowed.contains(candidate.story_id.as_str())
                    && seen.insert(candidate.story_id.clone())
                    && candidate.score.is_finite()
                    && (0.0..=1.0).contains(&candidate.score))
                .then_some(RankedCandidate {
                    story_id: candidate.story_id,
                    score: candidate.score,
                    features: std::collections::BTreeMap::from([("llmRank".into(), 1.0)]),
                })
            })
            .take(request.result_count.max(1))
            .collect::<Vec<_>>();
        if ranked.is_empty() {
            return Err(ModelError::InvalidOutput(
                "chat ranker returned no valid candidates".into(),
            ));
        }
        Ok(RankResponse {
            request_id: parsed.request_id.unwrap_or_else(|| "chat-rank".into()),
            ranked,
        })
    }

    async fn submit_feedback(
        &self,
        _events: &[RecommendationFeedbackEvent],
    ) -> Result<(), ModelError> {
        Ok(())
    }

    async fn health(&self) -> Result<ModelHealth, ModelError> {
        self.client.health().await
    }
}

fn chat_content(value: &Value) -> Result<String, ModelError> {
    value
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(str::trim)
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ModelError::InvalidOutput("chat response has no content".into()))
}

fn bounded_text(value: &str, maximum_chars: usize) -> String {
    value.chars().take(maximum_chars).collect()
}

fn looks_like_machine_payload(value: &str) -> bool {
    let value = value.trim();
    if value.is_empty() {
        return false;
    }
    if serde_json::from_str::<Value>(value)
        .ok()
        .is_some_and(|parsed| parsed.is_object() || parsed.is_array())
    {
        return true;
    }
    let lower = value
        .chars()
        .take(256)
        .collect::<String>()
        .to_ascii_lowercase();
    lower.starts_with("<!doctype")
        || lower.starts_with("<html")
        || lower.starts_with("<body")
        || lower.starts_with("<script")
        || lower.starts_with("<?xml")
}

fn content_placeholder(title: &str, source: Option<&str>, canonical_url: Option<&str>) -> String {
    let is_youtube = source.is_some_and(|source| source.eq_ignore_ascii_case("youtube"))
        || canonical_url.is_some_and(|url| {
            let url = url.to_ascii_lowercase();
            url.contains("youtube.com/") || url.contains("youtu.be/")
        });
    if is_youtube {
        format!("Watch “{}” on YouTube.", bounded_text(title.trim(), 300))
    } else {
        format!(
            "Open “{}” at the original source.",
            bounded_text(title.trim(), 300)
        )
    }
}

fn parse_json_object<T: DeserializeOwned>(value: &str) -> Result<T, ModelError> {
    let end = value
        .rfind('}')
        .ok_or_else(|| ModelError::InvalidOutput("model response has no JSON object".into()))?;
    for (start, _) in value.match_indices('{') {
        if start > end {
            break;
        }
        if let Ok(parsed) = serde_json::from_str(&value[start..=end]) {
            return Ok(parsed);
        }
    }
    Err(ModelError::InvalidOutput(
        "model response contains invalid JSON object".into(),
    ))
}

fn validate_collection_response(
    request: &CollectionParseRequest,
    response: &mut CollectionParseResponse,
) -> Result<(), ModelError> {
    if !response.confidence.is_finite()
        || !(0.0..=1.0).contains(&response.confidence)
        || response.entries.len() > 200
    {
        return Err(ModelError::InvalidOutput(
            "collection confidence or size is invalid".into(),
        ));
    }
    let allowed = request.allowed_urls.iter().collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    response.entries.retain(|entry| {
        allowed.contains(&entry.url)
            && seen.insert(entry.url.clone())
            && entry.confidence.is_finite()
            && (0.0..=1.0).contains(&entry.confidence)
    });
    Ok(())
}

#[cfg(test)]
include!("http_tests.rs");
