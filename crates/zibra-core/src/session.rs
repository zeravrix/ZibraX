use crate::settings::DEFAULT_USER_AGENT;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::OnceLock;
use url::Url;

static DOMAIN_COOKIES: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();
static DOMAIN_USER_AGENTS: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();
static DEFAULT_SESSION_UA: OnceLock<RwLock<String>> = OnceLock::new();

fn domain_cookies() -> &'static RwLock<HashMap<String, String>> {
    DOMAIN_COOKIES.get_or_init(|| RwLock::new(HashMap::new()))
}

fn domain_user_agents() -> &'static RwLock<HashMap<String, String>> {
    DOMAIN_USER_AGENTS.get_or_init(|| RwLock::new(HashMap::new()))
}

fn default_session_ua() -> &'static RwLock<String> {
    DEFAULT_SESSION_UA.get_or_init(|| RwLock::new(DEFAULT_USER_AGENT.to_string()))
}

pub fn set_default_user_agent(ua: &str) {
    let trimmed = ua.trim();
    *default_session_ua().write() = if trimmed.is_empty() {
        DEFAULT_USER_AGENT.to_string()
    } else {
        trimmed.to_string()
    };
}

pub fn current_default_user_agent() -> String {
    default_session_ua().read().clone()
}

pub fn extract_cookie_host(input: &str) -> String {
    let raw = if let Ok(u) = Url::parse(input.trim()) {
        u.host_str().unwrap_or(input).to_lowercase()
    } else {
        input
            .trim()
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap_or("")
            .split(':')
            .next()
            .unwrap_or("")
            .to_lowercase()
    };
    raw.trim_start_matches("www.")
        .trim_start_matches('.')
        .to_string()
}

pub fn set_domain_cookie(domain_or_url: &str, cookie: &str) {
    let host = extract_cookie_host(domain_or_url);
    if !host.is_empty() && !cookie.trim().is_empty() {
        domain_cookies()
            .write()
            .insert(host, cookie.trim().to_string());
    }
}

pub fn clear_domain_cookie(domain_or_url: &str) {
    let host = extract_cookie_host(domain_or_url);
    if !host.is_empty() {
        domain_cookies().write().remove(&host);
        domain_user_agents().write().remove(&host);
    }
}

pub fn set_domain_user_agent(domain_or_url: &str, user_agent: &str) {
    let host = extract_cookie_host(domain_or_url);
    if !host.is_empty() && !user_agent.trim().is_empty() {
        domain_user_agents()
            .write()
            .insert(host, user_agent.trim().to_string());
    }
}

fn lookup_domain_map(store: &RwLock<HashMap<String, String>>, url: &str) -> Option<String> {
    let host = extract_cookie_host(url);
    if host.is_empty() {
        return None;
    }
    let map = store.read();
    if let Some(val) = map.get(&host) {
        return Some(val.clone());
    }
    for (k, v) in map.iter() {
        if host == *k
            || host.ends_with(&format!(".{}", k))
            || k.ends_with(&format!(".{}", host))
        {
            return Some(v.clone());
        }
    }
    None
}

pub fn lookup_domain_cookie(url: &str) -> Option<String> {
    lookup_domain_map(domain_cookies(), url)
}

pub fn lookup_domain_user_agent(url: &str) -> Option<String> {
    lookup_domain_map(domain_user_agents(), url)
}

pub fn effective_user_agent(url: &str) -> String {
    lookup_domain_user_agent(url).unwrap_or_else(current_default_user_agent)
}

#[cfg(target_os = "linux")]
const PLATFORM_HINT: &str = "\"Linux\"";
#[cfg(not(target_os = "linux"))]
const PLATFORM_HINT: &str = "\"Windows\"";

/// Applies the matching per-host User-Agent (omitting Chrome client hints for WebKit UAs) and cookies.
pub fn apply_host_session_headers(
    mut req: reqwest::RequestBuilder,
    url: &str,
    is_document: bool,
    apply_ua: bool,
    apply_cookie: bool,
) -> reqwest::RequestBuilder {
    let ua = effective_user_agent(url);
    if apply_ua {
        req = req.header("User-Agent", &ua);
        if ua.contains("Chrome/") || ua.contains("Chromium/") || ua.contains("Edg/") {
            req = req
                .header(
                    "Sec-Ch-Ua",
                    "\"Google Chrome\";v=\"131\", \"Chromium\";v=\"131\", \"Not_A Brand\";v=\"24\"",
                )
                .header("Sec-Ch-Ua-Mobile", "?0")
                .header("Sec-Ch-Ua-Platform", PLATFORM_HINT);
        }
    }
    if is_document {
        req = req
            .header(
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
            )
            .header("Accept-Language", "en-US,en;q=0.9,ar;q=0.8")
            .header("Sec-Fetch-Dest", "document")
            .header("Sec-Fetch-Mode", "navigate")
            .header("Sec-Fetch-Site", "none")
            .header("Sec-Fetch-User", "?1")
            .header("Upgrade-Insecure-Requests", "1");
    }
    if apply_cookie {
        if let Some(cookie) = lookup_domain_cookie(url) {
            req = req.header("Cookie", cookie);
        }
    }
    req
}
