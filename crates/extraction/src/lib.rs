use ammonia::Builder as Sanitizer;
use chrono::DateTime;
use rill_dedup::{canonicalize_url, content_checksum};
use rill_domain::{ExternalLink, LinkRelation, NormalizedDocument};
use rill_source_api::{BoundedHttpClient, ConditionalHeaders, FetchError};
use scraper::{ElementRef, Html, Selector};
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub enum ExtractionError {
    #[error("article fetch failed: {0}")]
    Fetch(#[from] FetchError),
    #[error("page is unsupported: {0}")]
    Unsupported(&'static str),
    #[error("article has no meaningful body")]
    Empty,
    #[error("canonical URL is invalid: {0}")]
    Canonical(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedImage {
    pub url: String,
    pub alt: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct ExtractedArticle {
    pub document: NormalizedDocument,
    pub images: Vec<ExtractedImage>,
    pub content_checksum: [u8; 32],
}

#[derive(Clone)]
pub struct ArticleExtractor {
    http: BoundedHttpClient,
}

impl ArticleExtractor {
    pub fn new(http: BoundedHttpClient) -> Self {
        Self { http }
    }

    pub async fn extract_url(
        &self,
        url: &Url,
        visibility_scope: &str,
    ) -> Result<ExtractedArticle, ExtractionError> {
        if let Some((channel, message_id)) = telegram_post_identity(url) {
            let mut preview = Url::parse(&format!("https://t.me/s/{channel}"))
                .map_err(|error| ExtractionError::Canonical(error.to_string()))?;
            preview
                .query_pairs_mut()
                .append_pair("before", &message_id.saturating_add(1).to_string());
            let response = self
                .http
                .get(&preview, &ConditionalHeaders::default())
                .await?;
            return extract_telegram_post(
                url,
                &String::from_utf8_lossy(&response.body),
                visibility_scope,
                &channel,
                message_id,
            );
        }
        let response = self.http.get(url, &ConditionalHeaders::default()).await?;
        if response.not_modified {
            return Err(ExtractionError::Empty);
        }
        if response.content_type.as_deref().is_some_and(|value| {
            !value.starts_with("text/html") && !value.starts_with("application/xhtml+xml")
        }) {
            return Err(ExtractionError::Unsupported("response is not HTML"));
        }
        let html = String::from_utf8_lossy(&response.body);
        extract_html(&response.final_url, &html, visibility_scope)
    }
}

fn telegram_post_identity(url: &Url) -> Option<(String, u64)> {
    if !matches!(url.host_str(), Some("t.me" | "telegram.me")) {
        return None;
    }
    let segments = url
        .path_segments()?
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>();
    if segments.len() != 2 || matches!(segments[0], "s" | "joinchat" | "share") {
        return None;
    }
    let message_id = segments[1].parse().ok()?;
    Some((segments[0].to_owned(), message_id))
}

fn extract_telegram_post(
    canonical_url: &Url,
    html: &str,
    visibility_scope: &str,
    channel: &str,
    message_id: u64,
) -> Result<ExtractedArticle, ExtractionError> {
    let document = Html::parse_document(html);
    let expected = format!("{channel}/{message_id}");
    let post_selector = Selector::parse("[data-post]").expect("static selector");
    let post = document
        .select(&post_selector)
        .find(|post| post.value().attr("data-post") == Some(expected.as_str()))
        .ok_or(ExtractionError::Empty)?;
    let text_selector = Selector::parse(".tgme_widget_message_text").expect("static selector");
    let text = post
        .select(&text_selector)
        .next()
        .ok_or(ExtractionError::Empty)?;
    let body_text = normalize(&text.text().collect::<Vec<_>>().join(" "));
    if body_text.chars().count() < 40 {
        return Err(ExtractionError::Empty);
    }
    let title = telegram_title(&body_text);
    let sanitized_html = Sanitizer::default().clean(&text.inner_html()).to_string();
    let published_at = post
        .select(&Selector::parse("time[datetime]").expect("static selector"))
        .find_map(|time| time.value().attr("datetime"))
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .map(|date| date.timestamp());
    let images = extract_images(&post, canonical_url);
    let checksum = content_checksum(&title, &body_text);
    Ok(ExtractedArticle {
        document: NormalizedDocument {
            visibility_scope: visibility_scope.to_owned(),
            title,
            body_text,
            sanitized_html: Some(sanitized_html),
            author: Some(format!("@{channel}")),
            publisher: Some(format!("t.me/{channel}")),
            canonical_url: Some(canonical_url.to_string()),
            links: vec![ExternalLink {
                url: canonical_url.to_string(),
                relation: LinkRelation::alternate(),
                title: None,
                ordinal: 0,
            }],
            language: None,
            published_at,
        },
        images,
        content_checksum: checksum,
    })
}

fn telegram_title(body_text: &str) -> String {
    let sentence = body_text
        .split(['.', '!', '?', '\n'])
        .map(str::trim)
        .find(|value| value.chars().count() >= 12)
        .unwrap_or(body_text);
    let mut characters = sentence.chars();
    let mut title = characters.by_ref().take(160).collect::<String>();
    if characters.next().is_some() {
        title.push('…');
    }
    title
}

pub fn extract_html(
    fetched_url: &Url,
    html: &str,
    visibility_scope: &str,
) -> Result<ExtractedArticle, ExtractionError> {
    let mut document = Html::parse_document(html);
    reject_obvious_gate(&document)?;
    let title = metadata_content(&document, "meta[property='og:title']")
        .or_else(|| metadata_content(&document, "meta[name='twitter:title']"))
        .or_else(|| first_text(&document, &["article h1", "main h1", "h1", "title"]))
        .filter(|title| !title.is_empty())
        .ok_or(ExtractionError::Empty)?;
    let author = metadata_content(&document, "meta[name='author']")
        .or_else(|| metadata_content(&document, "meta[property='article:author']"))
        .or_else(|| first_text(&document, &["[rel=author]", ".byline", ".author"]));
    let published_at = metadata_content(&document, "meta[property='article:published_time']")
        .or_else(|| attribute(&document, "time[datetime]", "datetime"))
        .and_then(|value| DateTime::parse_from_rfc3339(&value).ok())
        .map(|date| date.timestamp());
    let canonical = attribute(&document, "link[rel=canonical]", "href")
        .and_then(|value| fetched_url.join(&value).ok())
        .unwrap_or_else(|| fetched_url.clone());
    let canonical_url = canonicalize_url(canonical.as_str())
        .map_err(|error| ExtractionError::Canonical(error.to_string()))?;
    let publisher = Url::parse(&canonical_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned));
    let language = attribute(&document, "html[lang]", "lang").map(|value| {
        value
            .split(['-', '_'])
            .next()
            .unwrap_or(&value)
            .to_ascii_lowercase()
    });
    let noise = Selector::parse(
        "script, style, noscript, nav, footer, form, button, [hidden], [role=navigation], \
         .breadcrumb, .breadcrumbs, .toc, .table-of-contents, .footnote-backref, \
         a[aria-label=Anchor], .anchor, .header-anchor, .share-links, .social-share, .cookie-banner, \
         .related-posts, .advertisement, .newsletter-signup, .subscribe, #comments, \
         div.rounded-md:has(> span > p > a[href^='https://apps.apple.com/']), \
         article > header, article > h1",
    )
    .expect("static selector");
    let remove = document
        .select(&noise)
        .map(|node| node.id())
        .collect::<Vec<_>>();
    for id in remove {
        if let Some(mut node) = document.tree.get_mut(id) {
            node.detach();
        }
    }
    let root = first(
        &document,
        &[
            "article.markdown-body",
            "#readme .markdown-body",
            "article .entry-content",
            "article .article-content",
            "article .post-content",
            "[itemprop=articleBody]",
            "article",
            "main",
            "[role=main]",
            "body",
        ],
    )
    .ok_or(ExtractionError::Empty)?;
    let main = root.html();
    let main = &main[..content_cutoff(&main)];
    let base = Some(fetched_url.as_str());
    let mut sanitized_html = sanitize_article(main, base);
    let mut body_text = clean_content_text(&sanitized_html);
    if body_text.chars().count() < 80 {
        let options = html_extractor::ExtractOptions {
            url: Some(fetched_url.to_string()),
            ..Default::default()
        };
        let result = html_extractor::extract(&document.html(), &options)
            .map_err(|_| ExtractionError::Empty)?;
        sanitized_html = render_markdown(&result.markdown, base);
        body_text = clean_content_text(&sanitized_html);
        if body_text.chars().count() < 80 {
            return Err(ExtractionError::Empty);
        }
    }
    let images = extract_images(&root, fetched_url);
    let checksum = content_checksum(&title, &body_text);
    Ok(ExtractedArticle {
        document: NormalizedDocument {
            visibility_scope: visibility_scope.to_owned(),
            title,
            body_text,
            sanitized_html: Some(sanitized_html),
            author,
            publisher,
            canonical_url: Some(canonical_url.clone()),
            links: vec![ExternalLink {
                url: canonical_url.clone(),
                relation: LinkRelation::alternate(),
                title: None,
                ordinal: 0,
            }],
            language,
            published_at,
        },
        images,
        content_checksum: checksum,
    })
}

fn reject_obvious_gate(document: &Html) -> Result<(), ExtractionError> {
    let title = first_text(document, &["title", "h1"])
        .unwrap_or_default()
        .to_ascii_lowercase();
    let text = normalize(
        &document
            .root_element()
            .text()
            .take(200)
            .collect::<Vec<_>>()
            .join(" "),
    )
    .to_ascii_lowercase();
    let combined = format!("{title} {text}");
    if [
        "verify you are human",
        "checking your browser",
        "enable javascript to continue",
        "access denied",
    ]
    .iter()
    .any(|marker| combined.contains(marker))
    {
        return Err(ExtractionError::Unsupported("challenge page"));
    }
    if [
        "sign in to continue",
        "log in to continue",
        "subscribe to continue",
    ]
    .iter()
    .any(|marker| combined.contains(marker))
    {
        return Err(ExtractionError::Unsupported("login or paywall page"));
    }
    Ok(())
}

pub fn article_html(text: &str, stored: Option<&str>, base_url: Option<&str>) -> String {
    article_with_images(text, stored, base_url, false, None)
}

pub fn article_with_images(
    text: &str,
    stored: Option<&str>,
    base_url: Option<&str>,
    images: bool,
    lead: Option<&(String, String)>,
) -> String {
    let mut rendered = article_content(text, stored, base_url, images);
    if images
        && !rendered.contains("<img ")
        && let Some((url, alt)) = lead
    {
        let escape = |s: &str| {
            s.replace('&', "&amp;")
                .replace('"', "&quot;")
                .replace('<', "&lt;")
        };
        let image = format!(r#"<img src="{}" alt="{}">"#, escape(url), escape(alt));
        rendered.insert_str(0, &sanitize_with_images(&image, base_url, true));
    }
    rendered
}

fn article_content(
    text: &str,
    stored: Option<&str>,
    base_url: Option<&str>,
    images: bool,
) -> String {
    // Older feed rows can pair a short comments link with the full article text.
    if let Some(html) = stored.filter(|html| clean_content_text(html) == text) {
        let rich = [
            "<a ",
            "<img ",
            "<strong",
            "<em>",
            "<pre",
            "<code",
            "<h",
            "<ul",
            "<ol",
            "<table",
            "<blockquote",
        ];
        if rich.iter().any(|tag| html.contains(tag)) || html.matches("<p>").count() > 1 {
            return sanitize_with_images(html, base_url, images);
        }
    }
    markdown_with_images(text, base_url, images)
}

pub fn render_markdown(text: &str, base_url: Option<&str>) -> String {
    markdown_with_images(text, base_url, false)
}

pub fn render_card_markdown(text: &str) -> String {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html};
    let events = Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH)
        .filter_map(|event| match event {
            Event::Html(raw) | Event::InlineHtml(raw) => Some(Event::Text(raw)),
            Event::Start(Tag::Link { .. } | Tag::Image { .. })
            | Event::End(TagEnd::Link | TagEnd::Image) => None,
            event => Some(event),
        });
    let mut html = String::new();
    html::push_html(&mut html, events);
    Sanitizer::default()
        .add_tag_attributes("code", ["class"])
        .clean(&html)
        .to_string()
}

fn markdown_with_images(text: &str, base_url: Option<&str>, images: bool) -> String {
    use pulldown_cmark::{Event, Options, Parser, html};
    let events = Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH).map(
        |event| match event {
            Event::Html(raw) | Event::InlineHtml(raw) => Event::Text(raw),
            event => event,
        },
    );
    let mut output = String::new();
    html::push_html(&mut output, events);
    sanitize_with_images(&output, base_url, images)
}

fn sanitize_article(output: &str, base_url: Option<&str>) -> String {
    sanitize_with_images(output, base_url, false)
}

fn sanitize_with_images(output: &str, base_url: Option<&str>, images: bool) -> String {
    let base = base_url
        .and_then(|url| Url::parse(url).ok())
        .filter(|url| matches!(url.scheme(), "http" | "https"));
    let mut sanitizer = Sanitizer::default();
    sanitizer.tags(
        [
            "a",
            "p",
            "br",
            "hr",
            "strong",
            "em",
            "b",
            "i",
            "s",
            "del",
            "sub",
            "sup",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "pre",
            "code",
            "blockquote",
            "ul",
            "ol",
            "li",
            "table",
            "thead",
            "tbody",
            "tr",
            "th",
            "td",
        ]
        .into_iter()
        .collect(),
    );
    if images {
        sanitizer
            .add_tags(["img"])
            .set_tag_attribute_value("img", "referrerpolicy", "no-referrer")
            .set_tag_attribute_value("img", "loading", "lazy")
            .attribute_filter(|tag, attr, value| {
                if tag == "img" && attr == "src" && !value.starts_with("https://") {
                    return None;
                }
                Some(std::borrow::Cow::Borrowed(value))
            });
    }
    sanitizer
        .url_schemes(["http", "https", "mailto"].into_iter().collect())
        .url_relative(base.map_or(
            ammonia::UrlRelative::Deny,
            ammonia::UrlRelative::RewriteWithBase,
        ))
        .clean(output)
        .to_string()
}

fn extract_images(root: &ElementRef<'_>, base: &Url) -> Vec<ExtractedImage> {
    let selector = Selector::parse("img[src]").expect("static selector");
    root.select(&selector)
        .filter_map(|image| {
            let url = base.join(image.value().attr("src")?).ok()?;
            if !matches!(url.scheme(), "http" | "https") {
                return None;
            }
            Some(ExtractedImage {
                url: url.to_string(),
                alt: image
                    .value()
                    .attr("alt")
                    .map(normalize)
                    .filter(|value| !value.is_empty()),
                width: image
                    .value()
                    .attr("width")
                    .and_then(|value| value.parse().ok()),
                height: image
                    .value()
                    .attr("height")
                    .and_then(|value| value.parse().ok()),
            })
        })
        .take(20)
        .collect()
}

fn first<'a>(document: &'a Html, selectors: &[&str]) -> Option<ElementRef<'a>> {
    selectors.iter().find_map(|selector| {
        Selector::parse(selector)
            .ok()
            .and_then(|selector| document.select(&selector).next())
    })
}

fn first_text(document: &Html, selectors: &[&str]) -> Option<String> {
    first(document, selectors)
        .map(|element| normalize(&element.text().collect::<Vec<_>>().join(" ")))
}

fn metadata_content(document: &Html, selector: &str) -> Option<String> {
    attribute(document, selector, "content").map(|value| normalize(&value))
}

fn attribute(document: &Html, selector: &str, attribute: &str) -> Option<String> {
    let selector = Selector::parse(selector).ok()?;
    document
        .select(&selector)
        .next()?
        .value()
        .attr(attribute)
        .map(str::to_owned)
}

fn normalize(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

const MASTODON_FALLBACK: &str = "To use the Mastodon web application, please enable JavaScript.";

pub fn clean_plain_text(value: &str) -> &str {
    value[..content_cutoff(value)].trim_end()
}

pub fn clean_content_text(value: &str) -> String {
    let cutoff = content_cutoff(value);
    let fragment = Html::parse_fragment(&value[..cutoff]);
    normalize(&fragment.root_element().text().collect::<Vec<_>>().join(" "))
}

pub fn clean_content_html(value: &str) -> String {
    ammonia::clean(&value[..content_cutoff(value)])
}

fn content_cutoff(value: &str) -> usize {
    let cutoff = value.find(MASTODON_FALLBACK).unwrap_or(value.len());
    let mut cutoff = cutoff;
    if let Some(image) = value[..cutoff].rfind("<img")
        && value[image..cutoff]
            .to_ascii_lowercase()
            .contains("mastodon")
    {
        cutoff = image;
    }
    cutoff
}

#[cfg(test)]
mod tests {
    use super::*;

    const ARTICLE: &str = r#"<!doctype html><html lang="en-US"><head>
      <title>Fallback title</title><meta property="og:title" content="SQLite gets faster">
      <meta name="author" content="Ada Reader"><meta property="article:published_time" content="2026-08-17T10:00:00Z">
      <link rel="canonical" href="/article/?utm_source=newsletter#part"></head><body>
      <nav><p>Home Products Pricing and many unrelated navigation words that should disappear.</p></nav>
      <article><h1>SQLite gets faster</h1><p>SQLite has a new query planner that reduces work for several common joins.</p>
      <p>This second paragraph contains enough useful article content to pass the bounded extractor threshold.</p>
      <img src="/image.jpg" alt="Query plan" width="640" height="480"><script>alert(1)</script></article>
      <div class="cookie-banner"><p>Accept all cookies and read our privacy policy.</p></div></body></html>"#;

    #[test]
    fn body_fallback_excludes_script_content() {
        let html = format!(
            "<html><head><title>Article</title></head><body><div>{}</div><script>window.privateScriptMarker = '{}';</script></body></html>",
            "Useful article text about databases and the details readers need. ".repeat(3),
            "x".repeat(200)
        );
        let article = extract_html(
            &Url::parse("https://example.com/").unwrap(),
            &html,
            "public",
        )
        .unwrap();
        assert!(article.document.body_text.contains("Useful article text"));
        assert!(!article.document.body_text.contains("privateScriptMarker"));
    }

    #[test]
    fn article_blocks_exclude_nested_script_content() {
        let html = format!(
            "<html><head><title>Article</title></head><body><article><p>{}<script>window.nestedScriptMarker = 'bad';</script></p></article></body></html>",
            "Useful article text about databases and the details readers need. ".repeat(3)
        );
        let article = extract_html(
            &Url::parse("https://example.com/").unwrap(),
            &html,
            "public",
        )
        .unwrap();
        assert!(article.document.body_text.contains("Useful article text"));
        assert!(!article.document.body_text.contains("nestedScriptMarker"));
    }

    #[test]
    fn markdown_and_images_follow_reader_consent() {
        let body = "**Simple** ![Map](https://img.example/map) ![bad](http://bad.example/x)";
        let safe = article_html(body, Some(&format!("<p>{body}</p>")), None);
        assert!(safe.contains("<strong>Simple</strong>") && !safe.contains("<img"));
        let enabled = article_with_images(body, None, None, true, None);
        assert!(enabled.contains("https://img.example/map") && enabled.contains("no-referrer"));
        assert!(!enabled.contains("bad.example"));
    }

    #[test]
    fn extracts_article_and_sanitizes_main_html() {
        let article = extract_html(
            &Url::parse("https://example.com/original").unwrap(),
            ARTICLE,
            "public",
        )
        .unwrap();
        assert_eq!(article.document.title, "SQLite gets faster");
        assert_eq!(article.document.author.as_deref(), Some("Ada Reader"));
        assert_eq!(
            article.document.canonical_url.as_deref(),
            Some("https://example.com/article")
        );
        assert!(!article.document.body_text.contains("Products Pricing"));
        assert!(
            !article
                .document
                .sanitized_html
                .as_deref()
                .unwrap()
                .contains("script")
        );
        assert_eq!(article.images[0].url, "https://example.com/image.jpg");
    }

    #[test]
    fn extracts_article_when_content_is_inside_a_preformatted_block() {
        let body = "A real article can be published in a preformatted block. It still contains useful prose that should be available to the reader. ".repeat(4);
        let html = format!(
            "<html><head><title>Preformatted article</title></head><body><article><h2>Title</h2></article><section><pre>{body}</pre></section></body></html>"
        );
        let article = extract_html(
            &Url::parse("https://example.com/article").unwrap(),
            &html,
            "public",
        )
        .unwrap();
        assert!(article.document.body_text.contains("useful prose"));
    }

    #[test]
    fn keeps_article_formatting_without_navigation_or_inline_data() {
        let html = r#"<title>Dashboard</title><article>
          <header><ol><li>All posts</li></ol><h1>Dashboard</h1></header>
          <nav id="TableOfContents"><ol><li>Setup</li></ol></nav>
          <div class="entry-content"><h2>Setup</h2>
          <p>Start by opening the <a href="/guide">installation guide</a> on your tablet.
          Follow the instructions carefully to keep the display on throughout the day.</p>
          <ul><li>Keep the screen awake</li></ul><p>Continue here.</p>
          <script type="application/json">{"private":"irrelevant"}</script>
          <footer>Related posts</footer></div></article>"#;
        let article = extract_html(
            &Url::parse("https://example.com/post").unwrap(),
            html,
            "public",
        )
        .unwrap();
        let body = article.document.sanitized_html.unwrap();
        assert_eq!(body.matches("Setup").count(), 1);
        assert!(body.contains("<h2>Setup</h2>"), "{body}");
        assert!(body.contains("https://example.com/guide"));
        assert!(body.contains("</ul><p>Continue here.</p>"));
        assert!(
            body.contains("installation guide</a> on your tablet"),
            "{body}"
        );
        assert!(
            !body.contains("All posts")
                && !body.contains("irrelevant")
                && !body.contains("Related posts")
        );
    }

    #[test]
    fn markdown_disallows_active_content_and_remote_images() {
        let body = render_markdown(
            "**Read** [here](javascript:alert) <script>bad()</script> ![tracking](https://example.com/img)",
            None,
        );
        assert!(body.contains("<strong>Read</strong>"));
        assert!(
            !body.contains("javascript:") && !body.contains("<script") && !body.contains("<img")
        );
    }

    #[test]
    fn rejects_challenge_page() {
        let error = extract_html(
            &Url::parse("https://example.com").unwrap(),
            "<html><title>Just a moment</title><body><h1>Verify you are human</h1><p>Checking your browser before accessing the site.</p></body></html>",
            "public",
        ).unwrap_err();
        assert!(matches!(
            error,
            ExtractionError::Unsupported("challenge page")
        ));
    }

    #[test]
    fn removes_mastodon_javascript_fallback_from_article_text() {
        let html = r#"<html><head><title>GrapheneOS on Motorola</title></head><body><main>
          <p>GrapheneOS is projected to reach high-end Motorola phones in 2027.</p>
          <p>This security-focused operating system currently targets a narrower device range.</p>
          <div><img alt="Mastodon" src="/logo.svg"><p>To use the Mastodon web application, please enable JavaScript. Alternatively, try one of the native apps for Mastodon for your platform.</p></div>
        </main></body></html>"#;
        let article = extract_html(
            &Url::parse("https://social.example/@graphene/1").unwrap(),
            html,
            "public",
        )
        .unwrap();

        assert!(article.document.body_text.contains("Motorola phones"));
        assert!(!article.document.body_text.contains("enable JavaScript"));
        assert!(
            !article
                .document
                .sanitized_html
                .as_deref()
                .unwrap()
                .contains("enable JavaScript")
        );
    }

    #[test]
    fn extracts_telegram_post_content_instead_of_widget_script() {
        let html = r#"<html><body>
          <div class="tgme_widget_message" data-post="channel_name/42">
            <div class="tgme_widget_message_text">Rust gained a new compiler backend with measurable build-time improvements for large workspaces.</div>
            <time datetime="2026-08-17T10:00:00+00:00"></time>
          </div>
          <script>TelegramWebviewProxy.postEvent('widget_ready')</script>
        </body></html>"#;
        let article = extract_telegram_post(
            &Url::parse("https://t.me/channel_name/42").unwrap(),
            html,
            "public",
            "channel_name",
            42,
        )
        .unwrap();
        assert!(article.document.body_text.contains("compiler backend"));
        assert!(!article.document.body_text.contains("TelegramWebviewProxy"));
        assert_eq!(
            article.document.publisher.as_deref(),
            Some("t.me/channel_name")
        );
        assert_eq!(article.document.published_at, Some(1_786_960_800));
    }
}
