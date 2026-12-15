use once_cell::sync::Lazy;
use regex::Regex;
use scraper::{ElementRef, Html, Selector};
use std::collections::{HashMap, HashSet};
use url::Url;
use zibra_core::{Chapter, MangaPage, DEFAULT_PLATFORM, DEFAULT_USER_AGENT};

pub use zibra_core::{
    clear_domain_cookie, lookup_domain_cookie, lookup_domain_user_agent, set_domain_cookie,
    set_domain_user_agent,
};

/// Applies captured Z Browser User-Agent (omitting conflicting Chrome client hints for WebKit UAs) and cookies.
pub fn apply_session_headers(req: reqwest::RequestBuilder, url: &str, is_document: bool) -> reqwest::RequestBuilder {
    zibra_core::apply_host_session_headers(req, url, is_document, true, true)
}

pub fn is_cloudflare_challenge(status: u16, body: &str) -> bool {
    let lower = body.get(..body.len().min(6000)).unwrap_or(body).to_ascii_lowercase();
    let has_marker = lower.contains("just a moment...")
        || lower.contains("cf-mitigated")
        || lower.contains("challenge-platform")
        || lower.contains("cf-browser-verification")
        || lower.contains("_cf_chl_opt")
        || lower.contains("__cf$cv$params")
        || lower.contains("enable javascript and cookies to continue")
        || lower.contains("attention required! | cloudflare")
        || lower.contains("checking your browser before accessing");
    if has_marker {
        return true;
    }
    matches!(status, 403 | 503) && (lower.contains("cloudflare") || lower.contains("ddos-guard"))
}

static TS_READER_REGEX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?s)ts_reader\.run\s*\(\s*(\{.*?\})\s*\)"#).unwrap()
});
static CHAPTER_PRELOADED_REGEX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?s)(?:chapter_preloaded_images|chapter_images|image_list|pages_list|reader_images|chapImages)\s*=\s*(\[.*?\])"#).unwrap()
});
static EMBEDDED_IMG_URL_REGEX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"https?://[^"'\s<>\\]+\.(?:webp|jpg|jpeg|png|avif)(?:\?[^"'\s<>\\]*)?"#).unwrap()
});
static EXPLICIT_CHAPTER_NUMBER_REGEX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)(?:^|[^\p{L}])(?:chapter|ch|episode|ep|chapitre|capítulo|capitulo|الفصل|فصل)[\s.:#-]*([0-9]+(?:\.[0-9]+)?)").unwrap()
});
static FALLBACK_NUMBER_REGEX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"([0-9]+(?:\.[0-9]+)?)").unwrap()
});
static THUMB_SIZE_REGEX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"[-_]\d{2,5}x\d{2,5}(\.[a-zA-Z0-9]{2,5})").unwrap()
});

/// The whole host is unusable (down, or behind a Cloudflare challenge); trying other paths on it only burns time.
#[derive(Debug)]
pub struct HostUnavailable(pub String);

impl std::fmt::Display for HostUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for HostUnavailable {}

pub fn is_host_unavailable(e: &anyhow::Error) -> bool {
    e.downcast_ref::<HostUnavailable>().is_some()
}

#[derive(Debug, Clone)]
pub struct ChapterPageOutput {
    pub chapters: Vec<Chapter>,
    pub next_target: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PaginatedChapters {
    pub chapters: Vec<Chapter>,
    pub incomplete: bool,
}

/// Shared chapter-list pagination helper: emits page 1 immediately, paces/retries subsequent
/// pages once on failure, and marks `incomplete` instead of silently truncating.
pub async fn paginate_chapters<F, Fut, P>(
    initial_target: String,
    max_pages: usize,
    inter_page_delay: std::time::Duration,
    mut fetch_page: F,
    mut parse_page: P,
    on_chunk: &(dyn Fn(Vec<Chapter>) + Send + Sync),
) -> anyhow::Result<PaginatedChapters>
where
    F: FnMut(usize, String) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<String>>,
    P: FnMut(usize, &str, &str) -> ChapterPageOutput,
{
    let mut seen_ids = HashSet::new();
    let mut visited_targets = HashSet::new();
    let mut collected = Vec::new();
    let mut incomplete = false;
    let mut next_target = Some(initial_target);

    for page_idx in 0..max_pages {
        let Some(target) = next_target.take() else {
            break;
        };
        if !visited_targets.insert(target.clone()) {
            break;
        }
        if page_idx > 0 && !inter_page_delay.is_zero() {
            tokio::time::sleep(inter_page_delay).await;
        }

        let html = if page_idx == 0 {
            fetch_page(0, target.clone()).await?
        } else {
            match fetch_page(page_idx, target.clone()).await {
                Ok(h) => h,
                Err(first_err) => {
                    let msg = first_err.to_string();
                    let skip_retry = msg.contains("Cloudflare verification required")
                        || msg.contains("Connection refused")
                        || msg.contains("tcp connect error");
                    if skip_retry {
                        incomplete = true;
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                    match fetch_page(page_idx, target.clone()).await {
                        Ok(h) => h,
                        Err(_) => {
                            incomplete = true;
                            break;
                        }
                    }
                }
            }
        };

        let parsed = parse_page(page_idx, &target, &html);
        let mut new_chapters = Vec::new();
        for ch in parsed.chapters {
            if seen_ids.insert(ch.id.clone()) {
                new_chapters.push(ch);
            }
        }
        if new_chapters.is_empty() {
            break;
        }
        on_chunk(new_chapters.clone());
        collected.extend(new_chapters);
        next_target = parsed
            .next_target
            .filter(|t| !t.is_empty() && !visited_targets.contains(t));
    }

    Ok(PaginatedChapters {
        chapters: collected,
        incomplete,
    })
}

pub fn parse_chapter_number(text: &str) -> Option<f32> {
    EXPLICIT_CHAPTER_NUMBER_REGEX
        .captures(text)
        .or_else(|| FALLBACK_NUMBER_REGEX.captures(text))
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<f32>().ok())
}

pub fn normalize_cover_url(raw: &str) -> String {
    let cleaned_ws: String = raw.trim().chars().filter(|c| !c.is_control()).collect();
    let cleaned = THUMB_SIZE_REGEX.replace_all(&cleaned_ws, "$1");
    let mut s = cleaned
        .replace("/thumb/", "/")
        .replace("/thumbs/", "/")
        .replace("/thumbnail/", "/")
        .replace("/thumbnails/", "/")
        .replace("/thumbnail_", "/")
        .replace("/thumb_", "/")
        .replace("thumbnail_", "")
        .replace("-thumbnail", "")
        .replace("_thumbnail", "")
        .replace(" ", "%20");
    // Strip thumbnail resizing queries that downgrade covers to blurry 150px thumbnails
    if let Some(pos) = s.find("?resize=") {
        s.truncate(pos);
    } else if let Some(pos) = s.find("?w=") {
        s.truncate(pos);
    } else if let Some(pos) = s.find("?fit=") {
        s.truncate(pos);
    } else if let Some(pos) = s.find("?zoom=") {
        s.truncate(pos);
    }
    s
}

pub fn extract_best_image_url(el: ElementRef<'_>, base_url: &str) -> Option<String> {
    // Check srcset first for maximum resolution cover
    if let Some(srcset) = el.value().attr("srcset").or_else(|| el.value().attr("data-srcset")) {
        let best = srcset
            .split(',')
            .filter_map(|token| {
                let mut parts = token.trim().split_whitespace();
                let raw_url = parts.next()?;
                let score = parts
                    .next()
                    .and_then(|s| s.trim_end_matches('w').trim_end_matches('x').parse::<f32>().ok())
                    .unwrap_or(1.0);
                let resolved = resolve_url(base_url, raw_url)?;
                if is_junk_asset(&resolved) {
                    return None;
                }
                Some((resolved, score))
            })
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(u, _)| normalize_cover_url(&u));
        if best.is_some() {
            return best;
        }
    }

    let attrs = [
        "data-original",
        "data-full",
        "data-orig",
        "data-cfsrc",
        "data-src",
        "data-lazy-src",
        "bv-data-src",
        "data-url",
        "data-image",
        "data-echo",
        "src",
    ];

    for attr in attrs {
        if let Some(val) = el.value().attr(attr) {
            let trimmed: String = val.trim().chars().filter(|c| !c.is_control()).collect();
            let trimmed = trimmed.trim();
            if trimmed.is_empty()
                || trimmed.starts_with("data:")
                || trimmed.starts_with("javascript:")
                || trimmed.starts_with("about:")
            {
                continue;
            }
            if let Some(resolved) = resolve_url(base_url, trimmed) {
                if !is_junk_asset(&resolved) {
                    return Some(normalize_cover_url(&resolved));
                }
            }
        }
    }

    None
}

pub fn extract_chapter_pages(
    html: &str,
    chapter_url: &str,
    css_selectors: &str,
    extra_headers: &HashMap<String, String>,
) -> Vec<MangaPage> {
    let mut urls = Vec::new();

    // 1. Check MangaThemesia / MangaReader ts_reader.run({...}) payload
    if let Some(caps) = TS_READER_REGEX.captures(html) {
        if let Some(json_str) = caps.get(1) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str.as_str()) {
                if let Some(sources) = val.get("sources").and_then(|s| s.as_array()) {
                    if let Some(first_src) = sources.first() {
                        if let Some(imgs) = first_src.get("images").and_then(|i| i.as_array()) {
                            for img in imgs {
                                if let Some(u) = img.as_str() {
                                    if let Some(res) = resolve_url(chapter_url, u) {
                                        if !is_junk_asset(&res) {
                                            urls.push(res);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Check Madara / WP-Manga / custom JS preloaded arrays
    if urls.is_empty() {
        if let Some(caps) = CHAPTER_PRELOADED_REGEX.captures(html) {
            if let Some(json_str) = caps.get(1) {
                let cleaned = json_str.as_str().replace("\\/", "/");
                if let Ok(arr) = serde_json::from_str::<Vec<String>>(&cleaned) {
                    for u in arr {
                        if let Some(res) = resolve_url(chapter_url, &u) {
                            if !is_junk_asset(&res) {
                                urls.push(res);
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. Parse DOM elements using source-specific CSS selectors
    if urls.is_empty() {
        let doc = Html::parse_document(html);
        if let Ok(sel) = Selector::parse(css_selectors) {
            for el in doc.select(&sel) {
                if let Some(u) = extract_best_image_url(el, chapter_url) {
                    urls.push(u);
                }
            }
        }
        // Fallback broad reader selectors if specific selector matched nothing
        if urls.is_empty() {
            let fallback_css = ".reading-content img, #readerarea img, .page-break img, .chapter-content img, .chapter-images img, .container-chapter-reader img, .vung-doc img, #arraydata img, div.image_list img, div.image_list canvas[data-src]";
            if let Ok(sel) = Selector::parse(fallback_css) {
                for el in doc.select(&sel) {
                    if let Some(u) = extract_best_image_url(el, chapter_url) {
                        urls.push(u);
                    }
                }
            }
        }
    }

    // 4. Last-resort script/HTML image URL scan for chapter CDN images
    if urls.is_empty() {
        let unescaped = html.replace("\\/", "/");
        for m in EMBEDDED_IMG_URL_REGEX.find_iter(&unescaped) {
            let candidate = m.as_str();
            if !is_junk_asset(candidate)
                && (candidate.contains("chapter")
                    || candidate.contains("uploads")
                    || candidate.contains("manga")
                    || candidate.contains("cdn")
                    || candidate.contains("data")
                    || candidate.contains("page"))
            {
                urls.push(candidate.to_string());
            }
        }
    }

    let mut seen = HashSet::new();
    urls.into_iter()
        .map(|u| u.trim().replace(' ', "%20"))
        .filter(|u| !u.is_empty() && seen.insert(u.clone()))
        .enumerate()
        .map(|(idx, url)| {
            MangaPage::new(idx, url, Some(chapter_url.to_string()))
                .with_headers(extra_headers.clone())
        })
        .collect()
}

pub fn resolve_url(base: &str, href: &str) -> Option<String> {
    let trimmed: String = href.trim().chars().filter(|c| !c.is_control()).collect();
    let trimmed = trimmed.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Some(trimmed.to_string());
    }
    if trimmed.starts_with("//") {
        return Some(format!("https:{}", trimmed));
    }
    Url::parse(base)
        .ok()
        .and_then(|b| b.join(trimmed).ok())
        .map(|u| u.to_string())
}

pub fn is_junk_asset(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("logo")
        || lower.contains("avatar")
        || lower.contains("favicon")
        || lower.contains("banner-ad")
        || lower.contains("discord")
        || lower.contains("gravatar")
        || lower.ends_with(".svg")
        || lower.ends_with(".ico")
        || lower.contains("loading.gif")
        || lower.contains("lazy_loading")
        || lower.contains("placeholder")
        || lower.contains("1x1")
}

pub async fn fetch_html_resilient(
    client: &reqwest::Client,
    url: &str,
    referer: Option<&str>,
) -> anyhow::Result<String> {
    let mut req = apply_session_headers(client.get(url), url, true);
    if let Some(r) = referer {
        req = req.header("Referer", r);
    }
    match req.send().await {
        Ok(resp) => {
            let status = resp.status();
            let code = status.as_u16();
            let text = resp.text().await.unwrap_or_default();
            if status.is_success() && text.len() > 100 && !is_cloudflare_challenge(code, &text) {
                return Ok(text);
            }
            // Retry via curl (forwards saved Z Browser cookies and uses system TLS/HTTP2) on WAF/TLS challenge responses.
            if matches!(code, 403 | 429 | 503) || is_cloudflare_challenge(code, &text) {
                if let Ok(body) = fetch_via_curl(url, referer).await {
                    return Ok(body);
                }
                return Err(HostUnavailable(format!(
                    "Cloudflare verification required (HTTP {}). Use Z Browser to verify.",
                    code
                ))
                .into());
            }
            if code == 404 {
                anyhow::bail!("HTTP 404 Not Found (Endpoint does not exist on this source)");
            }
            if code >= 500 {
                return Err(HostUnavailable(format!(
                    "HTTP {} Server Error (Source temporarily down)",
                    status
                ))
                .into());
            }
            anyhow::bail!("HTTP {}", status);
        }
        Err(e) if e.is_connect() || e.is_timeout() => {
            if let Ok(body) = fetch_via_curl(url, referer).await {
                return Ok(body);
            }
            Err(HostUnavailable(format!("{url}: {e}")).into())
        }
        Err(e) => Err(e.into()),
    }
}

async fn fetch_via_curl(url: &str, referer: Option<&str>) -> anyhow::Result<String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        anyhow::bail!("curl fallback only supports http/https URLs");
    }
    let effective_ua = lookup_domain_user_agent(trimmed).unwrap_or_else(|| DEFAULT_USER_AGENT.to_string());
    let mut cmd = tokio::process::Command::new("curl");
    cmd.arg("-sS")
        .arg("-L")
        .arg("--compressed")
        .arg("--max-time")
        .arg("15")
        .arg("-w")
        .arg("\n__ZCODE:%{http_code}")
        .arg("-A")
        .arg(&effective_ua)
        .arg("-H")
        .arg("Accept: text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8")
        .arg("-H")
        .arg("Accept-Language: en-US,en;q=0.9,ar;q=0.8")
        .arg("-H")
        .arg("Sec-Fetch-Dest: document")
        .arg("-H")
        .arg("Sec-Fetch-Mode: navigate")
        .arg("-H")
        .arg("Sec-Fetch-Site: none")
        .arg("-H")
        .arg("Sec-Fetch-User: ?1");
    if effective_ua.contains("Chrome/") || effective_ua.contains("Chromium/") || effective_ua.contains("Edg/") {
        cmd.arg("-H")
            .arg("Sec-Ch-Ua: \"Google Chrome\";v=\"131\", \"Chromium\";v=\"131\", \"Not_A Brand\";v=\"24\"")
            .arg("-H")
            .arg("Sec-Ch-Ua-Mobile: ?0")
            .arg("-H")
            .arg(format!("Sec-Ch-Ua-Platform: {}", DEFAULT_PLATFORM));
    }
    if let Some(cookie) = lookup_domain_cookie(trimmed) {
        let clean_cookie = cookie.replace(['\r', '\n'], "");
        if !clean_cookie.is_empty() {
            cmd.arg("-H").arg(format!("Cookie: {}", clean_cookie));
        }
    }
    if let Some(r) = referer {
        let clean_ref = r.replace(['\r', '\n'], "");
        cmd.arg("-H").arg(format!("Referer: {}", clean_ref));
    }
    cmd.arg("--").arg(trimmed);
    let output = cmd.output().await?;
    if output.status.success() {
        let raw = String::from_utf8_lossy(&output.stdout);
        let (body, code) = if let Some((b, c)) = raw.rsplit_once("\n__ZCODE:") {
            (b, c.trim().parse::<u16>().unwrap_or(200))
        } else {
            (raw.as_ref(), 200)
        };
        if (200..300).contains(&code) && body.len() > 100 && !is_cloudflare_challenge(code, body) {
            return Ok(body.to_string());
        }
        if is_cloudflare_challenge(code, body) || matches!(code, 403 | 429 | 503) {
            return Err(HostUnavailable(format!(
                "Cloudflare verification required (HTTP {}). Use Z Browser to verify.",
                code
            ))
            .into());
        }
    }
    anyhow::bail!("curl fallback failed or returned non-success status");
}

fn parse_absolute_upload_date(raw: &str) -> Option<i64> {
    if let Ok(ts) = raw.parse::<i64>() {
        if ts > 0 {
            return Some(if ts < 10_000_000_000 { ts * 1000 } else { ts });
        }
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw) {
        return Some(dt.timestamp_millis());
    }
    for fmt in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M", "%Y/%m/%d %H:%M:%S"] {
        if let Ok(ndt) = chrono::NaiveDateTime::parse_from_str(raw, fmt) {
            return Some(ndt.and_utc().timestamp_millis());
        }
    }
    let clean = raw.replace("st,", ",").replace("nd,", ",").replace("rd,", ",").replace("th,", ",");
    for fmt in [
        "%Y-%m-%d",
        "%Y/%m/%d",
        "%d/%m/%Y",
        "%d.%m.%Y",
        "%d-%m-%Y",
        "%B %d, %Y",
        "%b %d, %Y",
        "%B %d %Y",
        "%b %d %Y",
        "%d %B %Y",
        "%d %b %Y",
        "%d %B, %Y",
        "%d %b, %Y",
    ] {
        if let Ok(nd) = chrono::NaiveDate::parse_from_str(clean.trim(), fmt) {
            if let Some(ndt) = nd.and_hms_opt(12, 0, 0) {
                return Some(ndt.and_utc().timestamp_millis());
            }
        }
    }
    None
}

fn extract_first_positive_int(text: &str) -> Option<i64> {
    let digits: String = text.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<i64>().ok().filter(|&n| n > 0)
}

fn parse_relative_upload_date(lower: &str, now_ms: i64) -> Option<i64> {
    if lower == "new"
        || lower.contains("just now")
        || lower.contains("moments ago")
        || lower.contains("today")
        || lower.contains("اليوم")
        || lower.contains("الآن")
        || lower.contains("منذ قليل")
    {
        return Some(now_ms);
    }
    if lower.contains("yesterday") || lower.contains("أمس") || lower.contains("البارحة") {
        return Some(now_ms - 86_400_000);
    }

    let n = extract_first_positive_int(lower).unwrap_or_else(|| {
        if lower.contains("ساعتين") || lower.contains("يومين") || lower.contains("أسبوعين") || lower.contains("اسبوعين") || lower.contains("شهرين") {
            2
        } else if lower.starts_with("a ") || lower.starts_with("an ") || lower.contains("منذ ") {
            1
        } else {
            0
        }
    });
    if n <= 0 {
        return None;
    }

    let unit_ms = if lower.contains("sec") || lower.contains("ثاني") || lower.contains("ثوان") {
        1_000
    } else if lower.contains("min") || lower.contains("دقيق") || lower.contains("دقائق") {
        60_000
    } else if lower.contains("hour") || lower.contains("hr") || lower.contains("ساع") {
        3_600_000
    } else if lower.contains("day") || lower.contains("يوم") || lower.contains("أيام") || lower.contains("ايام") {
        86_400_000
    } else if lower.contains("week") || lower.contains("wk") || lower.contains("أسبوع") || lower.contains("اسبوع") || lower.contains("أسابيع") {
        7 * 86_400_000
    } else if lower.contains("month") || lower.contains("mo") || lower.contains("شهر") || lower.contains("أشهر") || lower.contains("اشهر") {
        30 * 86_400_000
    } else if lower.contains("year") || lower.contains("yr") || lower.contains("سنة") || lower.contains("سنوات") {
        365 * 86_400_000
    } else if lower.contains("ago") {
        if lower.split_whitespace().any(|t| t == "s" || (t.ends_with('s') && t.trim_end_matches('s').chars().all(|c| c.is_ascii_digit()))) {
            1_000
        } else if lower.split_whitespace().any(|t| t == "m" || (t.ends_with('m') && t.trim_end_matches('m').chars().all(|c| c.is_ascii_digit()))) {
            60_000
        } else if lower.split_whitespace().any(|t| t == "h" || (t.ends_with('h') && t.trim_end_matches('h').chars().all(|c| c.is_ascii_digit()))) {
            3_600_000
        } else if lower.split_whitespace().any(|t| t == "d" || (t.ends_with('d') && t.trim_end_matches('d').chars().all(|c| c.is_ascii_digit()))) {
            86_400_000
        } else if lower.split_whitespace().any(|t| t == "w" || (t.ends_with('w') && t.trim_end_matches('w').chars().all(|c| c.is_ascii_digit()))) {
            7 * 86_400_000
        } else {
            return None;
        }
    } else {
        return None;
    };
    Some(now_ms - n * unit_ms)
}

/// Parses absolute or relative chapter release timestamps into Unix epoch milliseconds.
pub fn parse_upload_date(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    parse_absolute_upload_date(trimmed).or_else(|| {
        let lower = trimmed.to_ascii_lowercase();
        parse_relative_upload_date(&lower, chrono::Utc::now().timestamp_millis())
    })
}

/// Extracts a chapter upload timestamp from an anchor element or its parent row.
pub fn extract_element_upload_date(anchor: ElementRef<'_>, date_sel: &Selector) -> Option<i64> {
    let date_el = anchor.select(date_sel).next().or_else(|| {
        anchor
            .parent()
            .and_then(ElementRef::wrap)
            .and_then(|p| p.select(date_sel).next())
    })?;
    if let Some(dt) = date_el.value().attr("datetime") {
        if let Some(ts) = parse_upload_date(dt) {
            return Some(ts);
        }
    }
    let text: String = date_el.text().collect();
    parse_upload_date(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_cover_url_teamx_olympus() {
        let thumb = "https://cdn.olympustaff.com/images/manga/thumbnail_0a01b5ad6506dc25d228cafdd1c98d18.png";
        let crisp = normalize_cover_url(thumb);
        assert_eq!(crisp, "https://cdn.olympustaff.com/images/manga/0a01b5ad6506dc25d228cafdd1c98d18.png");
    }

    #[test]
    fn test_normalize_cover_url_dimensions_and_resizing() {
        let resized = "https://example.com/wp-content/uploads/cover-150x225.jpg?resize=150,225";
        let norm = normalize_cover_url(resized);
        assert_eq!(norm, "https://example.com/wp-content/uploads/cover.jpg");
    }

    #[test]
    fn test_parse_upload_date_formats() {
        assert_eq!(
            parse_upload_date("2026-12-06T10:00:00Z"),
            Some(chrono::DateTime::parse_from_rfc3339("2026-12-06T10:00:00Z").unwrap().timestamp_millis())
        );
        assert!(parse_upload_date("December 6, 2026").is_some());
        assert!(parse_upload_date("06.12.2026").is_some());
        assert!(parse_upload_date("3 hours ago").is_some());
        assert!(parse_upload_date("منذ يومين").is_some());
        let fixed_now = 1_700_000_000_000i64;
        assert_eq!(parse_relative_upload_date("yesterday", fixed_now), Some(fixed_now - 86_400_000));
        assert_eq!(parse_relative_upload_date("2 days ago", fixed_now), Some(fixed_now - 2 * 86_400_000));
    }

    #[test]
    fn test_parse_chapter_number_prefers_chapter_token() {
        assert_eq!(parse_chapter_number("Season 2 Chapter 15"), Some(15.0));
        assert_eq!(parse_chapter_number("Vol.3 Chapter 40"), Some(40.0));
        assert_eq!(parse_chapter_number("Vol. 2 Ch.12.5"), Some(12.5));
        assert_eq!(parse_chapter_number("فصل 12"), Some(12.0));
        assert_eq!(parse_chapter_number("Episode 7"), Some(7.0));
        assert_eq!(parse_chapter_number("42"), Some(42.0));
    }
}
