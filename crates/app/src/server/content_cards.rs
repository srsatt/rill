use super::{DbPool, RankedStory, StoryCardModel, story_card};
use serde_json::Value;
use std::collections::HashMap;

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn load(
    pool: &DbPool,
    user: &str,
    ids: &[(&str, Option<&str>)],
    full: bool,
) -> HashMap<String, String> {
    if ids.is_empty() {
        return HashMap::new();
    }
    // A personal result takes precedence even if its card was rejected. Never mix
    // another version of the document into a ranked or explicitly selected story.
    let result = pool.with_connection(|db| {
        let mut query = db.prepare(
            "WITH requested AS (
                SELECT value ->> 0 AS story, value ->> 1 AS doc FROM json_each(?1)
             ), visible AS (
                SELECT r.story, d.id, d.exact_content_hash,
                    row_number() OVER (PARTITION BY r.story ORDER BY coalesce(d.published_at,d.created_at),d.id) pos
                FROM requested r
                JOIN story_memberships sm ON sm.story_id=r.story
                JOIN documents d ON d.id=sm.document_id
                LEFT JOIN user_story_state us ON us.user_id=?2 AND us.story_id=r.story
                WHERE d.id=coalesce(r.doc,us.selected_document_id,d.id)
                  AND EXISTS (SELECT 1 FROM document_access da WHERE da.document_id=d.id
                    AND (da.user_id IS NULL OR da.user_id=?2))
                  AND NOT EXISTS (SELECT 1 FROM user_product_state WHERE user_id=?2 AND ai_free_mode=1)
             )
             SELECT v.story, CASE WHEN p.user_id IS NULL THEN s.card_json ELSE p.card_json END,
                (SELECT m.url FROM media m WHERE m.document_id=v.id AND m.media_kind='image'
                  AND m.url LIKE 'https://%' AND coalesce(m.width,320)>=120 AND coalesce(m.height,180)>=80
                  AND EXISTS (SELECT 1 FROM source_image_permissions ip
                    JOIN document_curators dc ON dc.source_instance_id=ip.source_id AND dc.document_id=v.id
                    JOIN source_access sa ON sa.source_instance_id=ip.source_id
                    WHERE ip.user_id=?2 AND dc.included=1 AND (sa.user_id IS NULL OR sa.user_id=?2))
                  ORDER BY m.ordinal LIMIT 1)
             FROM visible v
             LEFT JOIN user_document_presentations p ON p.user_id=?2 AND p.document_id=v.id
                AND p.input_checksum=v.exact_content_hash
             LEFT JOIN summaries s ON p.user_id IS NULL AND s.id=(
                SELECT id FROM summaries WHERE entity_type='document' AND entity_id=v.id
                  AND input_checksum=v.exact_content_hash ORDER BY created_at DESC LIMIT 1)
             WHERE v.pos=1 AND coalesce(p.included,1)=1
               AND (s.card_json IS NOT NULL OR p.card_json IS NOT NULL)
               AND NOT EXISTS (SELECT 1 FROM document_curators dc JOIN source_instances si ON si.id=dc.source_instance_id
                 WHERE dc.document_id=v.id AND dc.included=1 AND si.summary_enabled=1
                   AND coalesce(p.card_json,s.card_json)->>'$.card.kind' NOT IN (SELECT value FROM json_each(si.card_types)))
               AND EXISTS (SELECT 1 FROM document_curators dc LEFT JOIN source_instances si ON si.id=dc.source_instance_id
                 WHERE dc.document_id=v.id AND dc.included=1 AND coalesce(si.summary_enabled,1)=1
                   AND (s.card_source_id IS NULL OR dc.source_instance_id=s.card_source_id)
                   AND (dc.source_instance_id IS NULL OR EXISTS (SELECT 1 FROM source_access sa
                     WHERE sa.source_instance_id=dc.source_instance_id AND (sa.user_id IS NULL OR sa.user_id=?2))))"
        )?;
        let rows = query.query_map(rusqlite::params![serde_json::json!(ids).to_string(),user], |row| {
            Ok((row.get::<_,String>(0)?, row.get::<_,String>(1)?, row.get::<_,Option<String>>(2)?))
        })?;
        let mut cards = HashMap::new();
        for row in rows {
            let (story, json, image) = row?;
            if let Ok(value) = serde_json::from_str::<Value>(&json)
                && rill_model_api::valid_card(&value)
                && let Some(html) = render(&value["card"], image.as_deref(), full)
            {
                cards.insert(story,html);
            }
        }
        Ok(cards)
    });
    result.unwrap_or_else(|error| {
        tracing::warn!(%error, "content cards unavailable");
        HashMap::new()
    })
}

pub(super) fn feed(pool: &DbPool, user: &str, stories: Vec<RankedStory>) -> Vec<StoryCardModel> {
    let ids = stories
        .iter()
        .map(|s| (s.story_id.as_str(), Some(s.document_id.as_str())))
        .collect::<Vec<_>>();
    let mut cards = load(pool, user, &ids, false);
    stories
        .into_iter()
        .map(|hit| {
            let mut row = story_card(hit);
            if let Some(html) = cards.remove(&row.id) {
                row.summary_html = html;
            }
            row
        })
        .collect()
}

pub(super) fn digests(pool: &DbPool, user: &str, editions: &mut [Value], field: &str) {
    let ids = editions
        .iter()
        .filter_map(|e| e[field].as_array())
        .flatten()
        .filter_map(|item| Some((item["storyId"].as_str()?, None)))
        .collect::<Vec<_>>();
    let cards = load(pool, user, &ids, false);
    for item in editions
        .iter_mut()
        .filter_map(|e| e[field].as_array_mut())
        .flatten()
    {
        let commentary = item["commentary"].as_str().filter(|s| !s.is_empty());
        if let Some(html) = item["storyId"].as_str().and_then(|id| cards.get(id)) {
            let intro = commentary
                .map(|text| rill_extraction::render_markdown(text, item["url"].as_str()))
                .unwrap_or_default();
            item["summaryHtml"] = format!("{intro}{html}").into();
        } else if let Some(text) = commentary.or_else(|| item["summary"].as_str()) {
            item["summaryHtml"] =
                rill_extraction::render_markdown(text, item["url"].as_str()).into();
        }
    }
}

pub(super) fn story(pool: &DbPool, user: &str, page: &mut rill_contracts::StoryPageModel) {
    let id = page.story_id.as_str();
    if let Some(card) = load(
        pool,
        user,
        &[(id, Some(&page.representative.document_id))],
        true,
    )
    .remove(id)
    {
        page.representative.summary.clear();
        page.body_html = format!(
            r#"{card}<details class="card-original"><summary>AI formatted · View original article</summary>{}</details>"#,
            page.body_html
        );
    }
}

fn render(card: &Value, image: Option<&str>, full: bool) -> Option<String> {
    let field = |key: &str| escape(card[key].as_str().unwrap_or_default());
    let kind = card["kind"].as_str()?;
    let mut body = match kind {
        "entity" => {
            let mut html = format!(
                "<strong>{}</strong> · {}<p>{}</p>",
                field("name"),
                field("category"),
                field("description")
            );
            if let Some(facts) = card["facts"].as_array() {
                html.push_str("<dl>");
                for fact in facts {
                    html.push_str(&format!(
                        "<div><dt>{}</dt><dd>{}</dd></div>",
                        escape(fact["label"].as_str()?),
                        escape(fact["value"].as_str()?)
                    ));
                }
                html.push_str("</dl>");
            }
            html
        }
        "markdown" => match card["summary"].as_str() {
            Some(summary) => format!("<p>{}</p>", escape(summary)),
            None if full => String::new(),
            None => rill_extraction::render_card_markdown(&super::bounded_card_text(
                card["markdown"].as_str()?,
                240,
            )),
        },
        "text" | "image" => {
            let mut html = String::new();
            if kind == "image" {
                let url = url::Url::parse(image?).ok()?;
                if url.scheme() != "https" || url.host_str().is_none() {
                    return None;
                }
                html = format!(
                    r#"<img loading="lazy" referrerpolicy="no-referrer" src="{}" alt="{}">"#,
                    escape(url.as_str()),
                    field("alt")
                );
            }
            let text = card["text"].as_str()?;
            let body = if full {
                escape(text)
            } else {
                escape(&super::bounded_card_text(text.split("\n\n").next()?, 200))
            };
            format!(r#"{html}<p class="card-plain">{body}</p>"#)
        }
        "bilingual" => {
            let mut passage = card.clone();
            if !full {
                passage["sentences"].as_array_mut()?.truncate(2);
                // Leave very long translations for the full article so a page of
                // previews stays within the Reader response limit.
                if passage.to_string().len() > 8192 {
                    return None;
                }
            }
            let mut html = format!(
                r#"<rill-passage lang="{}" data-passage="{}">"#,
                field("sourceLanguage"),
                escape(&passage.to_string())
            );
            for sentence in passage["sentences"].as_array()? {
                html.push_str(&format!(
                    r#"<details><summary>{}</summary><p lang="{}">{}</p></details>"#,
                    escape(sentence["original"].as_str()?),
                    field("targetLanguage"),
                    escape(sentence["translation"].as_str()?)
                ));
            }
            html.push_str("</rill-passage>");
            html
        }
        _ => return None,
    };
    if full && let Some(markdown) = card["markdown"].as_str() {
        body.push_str(&rill_extraction::render_card_markdown(markdown));
    }
    Some(format!(
        r#"<div class="content-card" data-kind="{kind}">{body}</div>"#
    ))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_follow_current_reader_and_source_access() {
        let pool = DbPool::open_in_memory().unwrap();
        let sql = |sql: &str| pool.with_connection(|db| db.execute_batch(sql)).unwrap();
        sql(r#"
            INSERT INTO users(id,username,role) VALUES ('a','alice','user'), ('b','bob','user');
            INSERT INTO source_instances(id,definition_id,name,visibility,visibility_scope,audience)
                VALUES ('feed','builtin:telegram','Channel','public','public','global');
            INSERT INTO documents(id,visibility_scope,exact_content_hash,title,body_text)
                VALUES ('doc','public',x'01','Title','Original text');
            INSERT INTO document_curators(document_id,curator_kind,curator_id,source_instance_id)
                VALUES ('doc','telegram','feed','feed');
            INSERT INTO stories(id,visibility_scope,cluster_version) VALUES ('story','public','1');
            INSERT INTO story_memberships(story_id,document_id) VALUES ('story','doc');
            INSERT INTO summaries(id,entity_type,entity_id,provider,model,model_version,input_checksum,summary_text,card_json)
                VALUES ('s','document','doc','test','model','1',x'01','Summary',
                        '{"version":1,"card":{"kind":"text","text":"shared"}}');
            INSERT INTO user_document_presentations(user_id,document_id,input_checksum,included,summary_text,provider,model,model_version,card_json)
                VALUES ('a','doc',x'01',1,'Summary','test','model','1',
                        '{"version":1,"card":{"kind":"markdown","title":"Article","markdown":"private <script>alert()</script> [link](https://example.com)"}}');
        "#);
        let get = |user| {
            load(&pool, user, &[("story", None)], true)
                .remove("story")
                .unwrap_or_default()
        };
        let personal = get("a");
        assert!(
            personal.contains("private")
                && !personal.contains("<script")
                && !personal.contains("href=")
        );
        assert!(get("b").contains("shared"));
        sql(r#"UPDATE source_instances SET card_types='["markdown"]'"#);
        assert!(get("b").is_empty());
        assert_eq!(get("a"), personal);
        sql(r#"UPDATE source_instances SET card_types='["text","image"]'"#);
        assert!(get("a").is_empty());
        sql("UPDATE user_document_presentations SET card_json=NULL");
        assert!(get("a").is_empty());
        sql("INSERT INTO user_product_state(user_id,ai_free_mode) VALUES ('b',1)");
        assert!(get("b").is_empty());
        sql(r#"
            UPDATE user_product_state SET ai_free_mode=0;
            INSERT INTO media(id,document_id,media_kind,url) VALUES ('img','doc','image','https://example.org/picture');
            UPDATE summaries SET card_json='{"version":1,"card":{"kind":"image","assetId":"lead","text":"Caption","alt":"Test"}}';
        "#);
        assert!(get("b").is_empty());
        sql("INSERT INTO source_image_permissions(user_id,source_id) VALUES ('b','feed')");
        assert!(get("b").contains("https://example.org/picture"));
        sql("UPDATE source_instances SET summary_enabled=0");
        assert!(get("b").is_empty());
        sql(
            "UPDATE source_instances SET summary_enabled=1; UPDATE documents SET exact_content_hash=x'02'",
        );
        assert!(get("b").is_empty());
    }
}
