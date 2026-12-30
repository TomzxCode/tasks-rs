use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex as StdMutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::http::StatusCode;
use chrono::Local;
use reqwest::{Client, Method, Url};
use roxmltree::Document;
use serde::Serialize;

use crate::db;
use crate::ical::{build_vtodo, parse_vtodo};
use crate::models::{
    CalDavAccount, CalDavAccountInput, CalDavAccountSecret, RemoteTodo, Task, TaskList,
};
use crate::AppState;

#[derive(Debug)]
pub enum CalDavError {
    BadRequest(String),
    Unauthorized(String),
    NotFound(String),
    Upstream(String),
    Internal(String),
}

impl CalDavError {
    pub fn message(&self) -> String {
        match self {
            CalDavError::BadRequest(message)
            | CalDavError::Unauthorized(message)
            | CalDavError::NotFound(message)
            | CalDavError::Upstream(message)
            | CalDavError::Internal(message) => message.clone(),
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            CalDavError::BadRequest(_) => StatusCode::BAD_REQUEST,
            CalDavError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            CalDavError::NotFound(_) => StatusCode::NOT_FOUND,
            CalDavError::Upstream(_) => StatusCode::BAD_GATEWAY,
            CalDavError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

#[derive(Clone, Debug)]
struct Auth {
    server_url: String,
    username: String,
    password: String,
}

impl Auth {
    fn from_secret(secret: &CalDavAccountSecret) -> Self {
        Self {
            server_url: secret.account.server_url.clone(),
            username: secret.account.username.clone(),
            password: secret.password.clone(),
        }
    }
}

#[derive(Clone, Debug)]
struct DigestChallenge {
    realm: String,
    nonce: String,
    opaque: Option<String>,
    qop: Vec<String>,
    algorithm: String,
    nc: u32,
}

struct AuthSession {
    auth: Auth,
    digest: StdMutex<Option<DigestChallenge>>,
}

impl AuthSession {
    fn new(auth: Auth) -> Self {
        Self {
            auth,
            digest: StdMutex::new(None),
        }
    }

    fn update_challenge(&self, challenge: DigestChallenge) {
        if let Ok(mut guard) = self.digest.lock() {
            *guard = Some(challenge);
        }
    }

    fn authorization(&self, method: &str, url: &str, body: Option<&str>) -> Option<String> {
        let mut guard = self.digest.lock().ok()?;
        let challenge = guard.as_mut()?;
        challenge.authorization(method, url, body, &self.auth)
    }
}

static CNONCE_COUNTER: AtomicU64 = AtomicU64::new(0);

fn make_cnonce() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let counter = CNONCE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let seed = format!("{nanos}-{counter}-{}", std::process::id());
    hash_hex("MD5", &seed).unwrap_or_else(|| format!("{nanos:x}{counter:x}"))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn md5_hex(input: &str) -> String {
    use md5::{Digest, Md5};
    let mut hasher = Md5::new();
    hasher.update(input.as_bytes());
    hex_encode(&hasher.finalize())
}

fn sha256_hex(input: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex_encode(&hasher.finalize())
}

fn hash_hex(algorithm: &str, input: &str) -> Option<String> {
    let upper = algorithm.to_ascii_uppercase();
    match upper.as_str() {
        "MD5" => Some(md5_hex(input)),
        "SHA-256" => Some(sha256_hex(input)),
        _ => None,
    }
}

fn quote_digest_value(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn parse_auth_params(input: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = input.chars().collect();
    let mut params = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        while i < chars.len() && (chars[i] == ',' || chars[i].is_whitespace()) {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let mut key = String::new();
        while i < chars.len() && chars[i] != '=' && !chars[i].is_whitespace() && chars[i] != ',' {
            key.push(chars[i]);
            i += 1;
        }
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() || chars[i] != '=' {
            while i < chars.len() && chars[i] != ',' {
                i += 1;
            }
            continue;
        }
        i += 1;
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < chars.len() && chars[i] == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                    value.push(chars[i]);
                    i += 1;
                } else {
                    value.push(chars[i]);
                    i += 1;
                }
            }
            if i < chars.len() && chars[i] == '"' {
                i += 1;
            }
        } else {
            while i < chars.len() && chars[i] != ',' {
                value.push(chars[i]);
                i += 1;
            }
            value = value.trim().to_string();
        }
        if !key.is_empty() {
            params.push((key.to_ascii_lowercase(), value));
        }
    }
    params
}

fn parse_digest_challenge(header: &str) -> Option<DigestChallenge> {
    let trimmed = header.trim();
    let lower = trimmed.to_ascii_lowercase();
    let digest_pos = if lower.starts_with("digest")
        && trimmed
            .as_bytes()
            .get(6)
            .map(|byte| byte.is_ascii_whitespace())
            .unwrap_or(false)
    {
        Some(0)
    } else {
        lower
            .find("digest ")
            .filter(|pos| *pos > 0 && trimmed[..*pos].trim_end().ends_with(','))
    };
    let start = digest_pos? + "digest".len();
    let rest = trimmed[start..].trim_start();
    let params = parse_auth_params(rest);
    let get = |name: &str| {
        params
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    };
    let nonce = get("nonce")?;
    let realm = get("realm").unwrap_or_default();
    let qop = get("qop")
        .map(|value| {
            value
                .split(',')
                .map(|part| part.trim().to_ascii_lowercase())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let algorithm = get("algorithm").unwrap_or_else(|| "MD5".to_string());
    Some(DigestChallenge {
        realm,
        nonce,
        opaque: get("opaque"),
        qop,
        algorithm,
        nc: 0,
    })
}

fn digest_challenge_from_headers(headers: &reqwest::header::HeaderMap) -> Option<DigestChallenge> {
    for value in headers.get_all(reqwest::header::WWW_AUTHENTICATE).iter() {
        if let Ok(text) = value.to_str() {
            if let Some(challenge) = parse_digest_challenge(text) {
                return Some(challenge);
            }
        }
    }
    None
}

impl DigestChallenge {
    fn authorization(
        &mut self,
        method: &str,
        url: &str,
        body: Option<&str>,
        auth: &Auth,
    ) -> Option<String> {
        let parsed = Url::parse(url).ok()?;
        let mut uri = parsed.path().to_string();
        if uri.is_empty() {
            uri.push('/');
        }
        if let Some(query) = parsed.query() {
            uri.push('?');
            uri.push_str(query);
        }
        let cnonce = make_cnonce();
        self.authorization_with_cnonce(method, &uri, body, auth, &cnonce)
    }

    fn authorization_with_cnonce(
        &mut self,
        method: &str,
        uri: &str,
        body: Option<&str>,
        auth: &Auth,
        cnonce: &str,
    ) -> Option<String> {
        let alg_header = if self.algorithm.trim().is_empty() {
            "MD5".to_string()
        } else {
            self.algorithm.trim().to_ascii_uppercase()
        };
        let base_alg = alg_header
            .strip_suffix("-SESS")
            .unwrap_or(alg_header.as_str())
            .to_string();
        let sess = alg_header.ends_with("-SESS");
        let qop = if self.qop.is_empty() {
            None
        } else if self.qop.iter().any(|value| value == "auth") {
            Some("auth")
        } else if self.qop.iter().any(|value| value == "auth-int") {
            Some("auth-int")
        } else {
            return None;
        };
        let mut ha1 = hash_hex(
            &base_alg,
            &format!("{}:{}:{}", auth.username, self.realm, auth.password),
        )?;
        if sess {
            ha1 = hash_hex(&base_alg, &format!("{ha1}:{}:{cnonce}", self.nonce))?;
        }
        let ha2 = match qop {
            Some("auth-int") => {
                let body_hash = hash_hex(&base_alg, body.unwrap_or(""))?;
                hash_hex(&base_alg, &format!("{method}:{uri}:{body_hash}"))?
            }
            _ => hash_hex(&base_alg, &format!("{method}:{uri}"))?,
        };
        let mut nc_value = None;
        let response = match qop {
            Some(qop) => {
                self.nc = self.nc.wrapping_add(1);
                let nc = format!("{:08x}", self.nc);
                nc_value = Some(nc.clone());
                hash_hex(
                    &base_alg,
                    &format!(
                        "{ha1}:{}:{nc}:{cnonce}:{qop}:{ha2}",
                        self.nonce
                    ),
                )?
            }
            None => hash_hex(&base_alg, &format!("{ha1}:{}:{ha2}", self.nonce))?,
        };
        let mut parts: Vec<String> = vec![
            format!("username=\"{}\"", quote_digest_value(&auth.username)),
            format!("realm=\"{}\"", quote_digest_value(&self.realm)),
            format!("nonce=\"{}\"", quote_digest_value(&self.nonce)),
            format!("uri=\"{}\"", quote_digest_value(uri)),
            format!("response=\"{response}\""),
        ];
        if let Some(opaque) = &self.opaque {
            parts.push(format!("opaque=\"{}\"", quote_digest_value(opaque)));
        }
        parts.push(format!("algorithm={alg_header}"));
        if let Some(qop) = qop {
            parts.push(format!("qop={qop}"));
            if let Some(nc) = nc_value {
                parts.push(format!("nc={nc}"));
            }
            parts.push(format!("cnonce=\"{}\"", quote_digest_value(cnonce)));
        }
        Some(format!("Digest {}", parts.join(", ")))
    }
}

async fn send_authed(
    client: &Client,
    session: &AuthSession,
    method_name: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> Result<reqwest::Response, CalDavError> {
    for attempt in 0..3 {
        let mut builder = client.request(method(method_name), url);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        if let Some(body) = body {
            builder = builder.body(body.to_string());
        }
        builder = match session.authorization(method_name, url, body) {
            Some(value) => builder.header("Authorization", value),
            None => builder.basic_auth(&session.auth.username, Some(&session.auth.password)),
        };
        let response = builder
            .send()
            .await
            .map_err(|error| CalDavError::Upstream(format!("CalDAV request failed: {error}")))?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED && attempt < 2 {
            let challenge = digest_challenge_from_headers(response.headers());
            if let Some(challenge) = challenge {
                session.update_challenge(challenge);
                continue;
            }
        }
        return Ok(response);
    }
    Err(CalDavError::Unauthorized(
        "CalDAV authentication failed. Check the username and password.".into(),
    ))
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DiscoveredCalendar {
    pub url: String,
    pub name: String,
    pub color: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SyncStats {
    pub lists: usize,
    pub synced: usize,
    pub failed: usize,
    pub created: usize,
    pub updated: usize,
    pub deleted: usize,
    pub remote_changes: usize,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ListSyncResult {
    pub created: usize,
    pub updated: usize,
    pub deleted: usize,
    pub remote_changes: usize,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ConnectedAccount {
    pub account: CalDavAccount,
    pub lists: Vec<TaskList>,
    pub sync: SyncStats,
}

fn method(name: &str) -> Method {
    Method::from_bytes(name.as_bytes()).expect("valid HTTP method")
}

fn build_client(allow_insecure: bool) -> Result<Client, CalDavError> {
    Client::builder()
        .timeout(Duration::from_secs(45))
        .connect_timeout(Duration::from_secs(15))
        .danger_accept_invalid_certs(allow_insecure)
        .build()
        .map_err(|error| CalDavError::Internal(format!("Failed to build HTTP client: {error}")))
}

fn status_error(status: reqwest::StatusCode, body: &str) -> CalDavError {
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return CalDavError::Unauthorized(
            "CalDAV authentication failed. Check the username and password.".into(),
        );
    }
    if status == reqwest::StatusCode::FORBIDDEN {
        return CalDavError::Unauthorized(
            "CalDAV server denied access. Check that the account has permission to use this URL."
                .into(),
        );
    }
    let detail = body.trim();
    if detail.is_empty() {
        CalDavError::Upstream(format!("CalDAV server returned HTTP {status}"))
    } else {
        CalDavError::Upstream(format!(
            "CalDAV server returned HTTP {status}: {}",
            detail.chars().take(200).collect::<String>()
        ))
    }
}

async fn propfind(
    client: &Client,
    session: &AuthSession,
    url: &str,
    depth: &str,
    body: &str,
) -> Result<(String, Url), CalDavError> {
    let response = send_authed(
        client,
        session,
        "PROPFIND",
        url,
        &[
            ("Depth", depth),
            ("Content-Type", "application/xml; charset=utf-8"),
        ],
        Some(body),
    )
    .await?;
    let status = response.status();
    let final_url = response.url().clone();
    let text = response.text().await.unwrap_or_default();
    if status.is_success() {
        Ok((text, final_url))
    } else {
        Err(status_error(status, &text))
    }
}

fn href_for_property(doc: &Document<'_>, property: &str) -> Option<String> {
    for node in doc
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == property)
    {
        if let Some(href) = node
            .descendants()
            .find(|child| child.is_element() && child.tag_name().name() == "href")
        {
            if let Some(text) = href.text() {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

fn resolve_url(base: &Url, href: &str) -> Result<String, CalDavError> {
    base.join(href.trim())
        .map(|url| url.to_string())
        .map_err(|error| CalDavError::BadRequest(format!("Invalid CalDAV URL: {error}")))
}

fn normalize_color(value: Option<&str>) -> String {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return "#2196F3".into();
    };
    let trimmed = value.split('#').nth(1).unwrap_or(value).trim();
    if trimmed.len() >= 6 && trimmed[..6].chars().all(|c| c.is_ascii_hexdigit()) {
        format!("#{}", &trimmed[..6])
    } else {
        "#2196F3".into()
    }
}

fn response_calendar(response: &roxmltree::Node<'_, '_>, base: &Url) -> Option<DiscoveredCalendar> {
    let href = response
        .children()
        .find(|node| node.is_element() && node.tag_name().name() == "href")?
        .text()?
        .trim()
        .to_string();
    if href.is_empty() {
        return None;
    }
    let mut is_calendar = false;
    let mut supports_todo = true;
    let mut displayname: Option<String> = None;
    let mut color: Option<String> = None;

    for propstat in response
        .children()
        .filter(|node| node.is_element() && node.tag_name().name() == "propstat")
    {
        let ok_status = propstat
            .children()
            .find(|node| node.is_element() && node.tag_name().name() == "status")
            .and_then(|node| node.text())
            .map(|text| text.contains("200"))
            .unwrap_or(true);
        if !ok_status {
            continue;
        }
        let Some(prop) = propstat
            .children()
            .find(|node| node.is_element() && node.tag_name().name() == "prop")
        else {
            continue;
        };
        for node in prop.descendants().filter(|node| node.is_element()) {
            match node.tag_name().name() {
                "calendar" => is_calendar = true,
                "displayname" => {
                    if let Some(text) = node.text() {
                        let trimmed = text.trim();
                        if !trimmed.is_empty() {
                            displayname = Some(trimmed.to_string());
                        }
                    }
                }
                "calendar-color" => {
                    if let Some(text) = node.text() {
                        color = Some(text.trim().to_string());
                    }
                }
                "supported-calendar-component-set" => {
                    let comps: Vec<String> = node
                        .descendants()
                        .filter(|child| child.is_element() && child.tag_name().name() == "comp")
                        .filter_map(|child| child.attribute("name").map(str::to_string))
                        .collect();
                    if !comps.is_empty() {
                        supports_todo = comps.iter().any(|name| name.eq_ignore_ascii_case("VTODO"));
                    }
                }
                _ => {}
            }
        }
    }
    if !is_calendar || !supports_todo {
        return None;
    }
    let mut url = resolve_url(base, &href).ok()?;
    if !url.ends_with('/') {
        url.push('/');
    }
    let name = displayname.unwrap_or_else(|| {
        url.trim_end_matches('/')
            .rsplit('/')
            .next()
            .filter(|segment| !segment.is_empty())
            .unwrap_or("Calendar")
            .to_string()
    });
    Some(DiscoveredCalendar {
        url,
        name,
        color: normalize_color(color.as_deref()),
    })
}

async fn list_calendars(
    client: &Client,
    session: &AuthSession,
    home_url: &Url,
) -> Result<Vec<DiscoveredCalendar>, CalDavError> {
    let body = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:ical="http://apple.com/ns/ical/">
  <d:prop>
    <d:resourcetype/>
    <d:displayname/>
    <ical:calendar-color/>
    <c:supported-calendar-component-set/>
  </d:prop>
</d:propfind>"#;
    let (xml, response_url) = propfind(client, session, home_url.as_str(), "1", body).await?;
    let doc = Document::parse(&xml)
        .map_err(|error| CalDavError::Upstream(format!("Invalid CalDAV response: {error}")))?;
    let mut calendars = Vec::new();
    for response in doc
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "response")
    {
        if let Some(calendar) = response_calendar(&response, &response_url) {
            if !calendars.iter().any(|item: &DiscoveredCalendar| item.url == calendar.url) {
                calendars.push(calendar);
            }
        }
    }
    Ok(calendars)
}

async fn discover_single_calendar(
    client: &Client,
    session: &AuthSession,
    url: &Url,
) -> Result<Option<DiscoveredCalendar>, CalDavError> {
    let body = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:ical="http://apple.com/ns/ical/">
  <d:prop>
    <d:resourcetype/>
    <d:displayname/>
    <ical:calendar-color/>
    <c:supported-calendar-component-set/>
  </d:prop>
</d:propfind>"#;
    let (xml, response_url) = propfind(client, session, url.as_str(), "0", body).await?;
    let doc = Document::parse(&xml)
        .map_err(|error| CalDavError::Upstream(format!("Invalid CalDAV response: {error}")))?;
    for response in doc
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "response")
    {
        if let Some(calendar) = response_calendar(&response, &response_url) {
            return Ok(Some(calendar));
        }
    }
    Ok(None)
}

async fn discover_calendars(
    client: &Client,
    session: &AuthSession,
) -> Result<Vec<DiscoveredCalendar>, CalDavError> {
    let base = Url::parse(&session.auth.server_url)
        .map_err(|error| CalDavError::BadRequest(format!("Invalid server URL: {error}")))?;
    let base_href = base.as_str().to_string();
    let principal_body = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <d:current-user-principal/>
    <c:calendar-home-set/>
  </d:prop>
</d:propfind>"#;
    let (xml, root_url) = match propfind(client, session, &base_href, "0", principal_body).await {
        Ok(result) => result,
        Err(first_error) => {
            let Ok(well_known) = base.join("/.well-known/caldav") else {
                return Err(first_error);
            };
            if well_known.as_str() == base_href {
                return Err(first_error);
            }
            match propfind(client, session, well_known.as_str(), "0", principal_body).await {
                Ok(result) => result,
                Err(_) => return Err(first_error),
            }
        }
    };
    let doc = Document::parse(&xml)
        .map_err(|error| CalDavError::Upstream(format!("Invalid CalDAV response: {error}")))?;
    let principal = href_for_property(&doc, "current-user-principal");
    let mut home: Option<(String, Url)> = href_for_property(&doc, "calendar-home-set")
        .map(|href| (href, root_url.clone()));

    if let Some(principal_href) = principal {
        let principal_url = Url::parse(&resolve_url(&root_url, &principal_href)?)
            .map_err(|error| CalDavError::BadRequest(format!("Invalid principal URL: {error}")))?;
        let home_body = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><c:calendar-home-set/></d:prop>
</d:propfind>"#;
        let (home_xml, principal_final) =
            propfind(client, session, principal_url.as_str(), "0", home_body).await?;
        let home_doc = Document::parse(&home_xml)
            .map_err(|error| CalDavError::Upstream(format!("Invalid CalDAV response: {error}")))?;
        if let Some(href) = href_for_property(&home_doc, "calendar-home-set") {
            home = Some((href, principal_final));
        }
    }

    let mut home_url = match home {
        Some((href, base_for_home)) => Url::parse(&resolve_url(&base_for_home, &href)?)
            .map_err(|error| CalDavError::BadRequest(format!("Invalid calendar home URL: {error}")))?,
        None => root_url.clone(),
    };
    if !home_url.path().ends_with('/') {
        let separator = !home_url.path().is_empty();
        let path = format!("{}{}", home_url.path(), if separator { "/" } else { "" });
        home_url.set_path(&path);
    }
    let mut calendars = list_calendars(client, session, &home_url).await?;
    if calendars.is_empty() {
        if let Some(single) = discover_single_calendar(client, session, &root_url).await? {
            calendars.push(single);
        } else if root_url != base {
            if let Some(single) = discover_single_calendar(client, session, &base).await? {
                calendars.push(single);
            }
        }
    }
    if calendars.is_empty() {
        return Err(CalDavError::Upstream(
            "No CalDAV calendars supporting tasks were found on this server.".into(),
        ));
    }
    Ok(calendars)
}

fn parse_multistatus_items(xml: &str, collection_url: &str) -> Result<Vec<RemoteTodo>, CalDavError> {
    let base = Url::parse(collection_url)
        .map_err(|error| CalDavError::BadRequest(format!("Invalid collection URL: {error}")))?;
    let doc = Document::parse(xml)
        .map_err(|error| CalDavError::Upstream(format!("Invalid CalDAV response: {error}")))?;
    let mut items = Vec::new();
    for response in doc
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "response")
    {
        let Some(href) = response
            .children()
            .find(|node| node.is_element() && node.tag_name().name() == "href")
            .and_then(|node| node.text())
            .map(|text| text.trim().to_string())
            .filter(|href| !href.is_empty())
        else {
            continue;
        };
        let mut etag: Option<String> = None;
        let mut data: Option<String> = None;
        for propstat in response
            .children()
            .filter(|node| node.is_element() && node.tag_name().name() == "propstat")
        {
            let ok_status = propstat
                .children()
                .find(|node| node.is_element() && node.tag_name().name() == "status")
                .and_then(|node| node.text())
                .map(|text| text.contains("200"))
                .unwrap_or(true);
            if !ok_status {
                continue;
            }
            let Some(prop) = propstat
                .children()
                .find(|node| node.is_element() && node.tag_name().name() == "prop")
            else {
                continue;
            };
            for node in prop.descendants().filter(|node| node.is_element()) {
                match node.tag_name().name() {
                    "getetag" => {
                        if let Some(text) = node.text() {
                            let trimmed = text.trim();
                            if !trimmed.is_empty() {
                                etag = Some(trimmed.to_string());
                            }
                        }
                    }
                    "calendar-data" => {
                        let text = node
                            .children()
                            .filter_map(|child| child.text())
                            .collect::<String>();
                        if !text.trim().is_empty() {
                            data = Some(text);
                        }
                    }
                    _ => {}
                }
            }
        }
        let Some(ics) = data else {
            continue;
        };
        let Some(parsed) = parse_vtodo(&ics) else {
            continue;
        };
        let href = resolve_url(&base, &href)?;
        items.push(RemoteTodo {
            href,
            etag,
            uid: parsed.uid,
            title: parsed.title,
            notes: parsed.notes,
            due_date: parsed.due_date,
            due_time: parsed.due_time,
            start_date: parsed.start_date,
            start_time: parsed.start_time,
            start_relative: None,
            priority: parsed.priority,
            completed: parsed.completed,
            recurrence: parsed.recurrence,
            parent_uid: parsed.parent_uid,
            tags: parsed.tags,
            place: parsed.place,
        });
    }
    Ok(items)
}

async fn fetch_remote_todos(
    client: &Client,
    session: &AuthSession,
    collection_url: &str,
) -> Result<Vec<RemoteTodo>, CalDavError> {
    let body = r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <d:getetag/>
    <c:calendar-data/>
  </d:prop>
  <c:filter>
    <c:comp-filter name="VCALENDAR">
      <c:comp-filter name="VTODO"/>
    </c:comp-filter>
  </c:filter>
</c:calendar-query>"#;
    let response = send_authed(
        client,
        session,
        "REPORT",
        collection_url,
        &[
            ("Depth", "1"),
            ("Content-Type", "application/xml; charset=utf-8"),
        ],
        Some(body),
    )
    .await?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(status_error(status, &text));
    }
    parse_multistatus_items(&text, collection_url)
}

enum PutOutcome {
    Ok(Option<String>),
    Conflict,
    NotFound,
    Failed(String),
}

async fn put_todo(
    client: &Client,
    session: &AuthSession,
    url: &str,
    ics: &str,
    if_match: Option<&str>,
    if_none_match: bool,
) -> Result<PutOutcome, CalDavError> {
    let mut headers: Vec<(&str, &str)> = vec![("Content-Type", "text/calendar; charset=utf-8")];
    if let Some(etag) = if_match {
        headers.push(("If-Match", etag));
    }
    if if_none_match {
        headers.push(("If-None-Match", "*"));
    }
    let response = send_authed(client, session, "PUT", url, &headers, Some(ics)).await?;
    let status = response.status();
    if status.is_success() {
        let etag = response
            .headers()
            .get("etag")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        return Ok(PutOutcome::Ok(etag));
    }
    if status == reqwest::StatusCode::PRECONDITION_FAILED {
        return Ok(PutOutcome::Conflict);
    }
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(PutOutcome::NotFound);
    }
    let text = response.text().await.unwrap_or_default();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(status_error(status, &text));
    }
    Ok(PutOutcome::Failed(format!(
        "CalDAV upload returned HTTP {status}"
    )))
}

async fn delete_remote(
    client: &Client,
    session: &AuthSession,
    url: &str,
) -> Result<(), CalDavError> {
    let response = send_authed(client, session, "DELETE", url, &[], None).await?;
    let status = response.status();
    if status.is_success()
        || status == reqwest::StatusCode::NOT_FOUND
        || status == reqwest::StatusCode::GONE
    {
        return Ok(());
    }
    let text = response.text().await.unwrap_or_default();
    Err(status_error(status, &text))
}

fn now_timestamp() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

struct SyncActivityGuard<'a> {
    state: &'a AppState,
}

impl Drop for SyncActivityGuard<'_> {
    fn drop(&mut self) {
        self.state.sync_coord.set_syncing(false);
    }
}

fn etag_conflict(local: Option<&str>, remote: Option<&str>) -> bool {
    matches!((local, remote), (Some(a), Some(b)) if a != b)
}

fn resource_url(collection_url: &str, filename: &str) -> Result<String, CalDavError> {
    let base = Url::parse(collection_url)
        .map_err(|error| CalDavError::BadRequest(format!("Invalid collection URL: {error}")))?;
    base.join(filename)
        .map(|url| url.to_string())
        .map_err(|error| CalDavError::BadRequest(format!("Invalid resource URL: {error}")))
}

fn depth_for_task(task: &Task, map: &HashMap<i64, Task>) -> usize {
    let mut depth = 0;
    let mut cursor = task.parent_id;
    let mut guard = 0;
    while let Some(parent_id) = cursor {
        guard += 1;
        if guard > 64 {
            break;
        }
        let Some(parent) = map.get(&parent_id) else {
            break;
        };
        depth += 1;
        cursor = parent.parent_id;
    }
    depth
}

pub async fn sync_list(state: &AppState, list_id: i64) -> Result<ListSyncResult, CalDavError> {
    let (list, secret, collection) = {
        let conn = state
            .db
            .lock()
            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
        let list = db::get_list(&conn, list_id)
            .map_err(|error| CalDavError::Internal(error.to_string()))?
            .ok_or_else(|| CalDavError::NotFound("List not found".into()))?;
        let account_id = list
            .caldav_account_id
            .ok_or_else(|| CalDavError::BadRequest("List is not a CalDAV list".into()))?;
        let collection = list
            .caldav_url
            .clone()
            .ok_or_else(|| CalDavError::BadRequest("List is not a CalDAV list".into()))?;
        let secret = db::get_account_secret(&conn, account_id)
            .map_err(|error| CalDavError::Internal(error.to_string()))?
            .ok_or_else(|| CalDavError::NotFound("CalDAV account not found".into()))?;
        (list, secret, collection)
    };
    state.sync_coord.set_syncing(true);
    let _syncing_guard = SyncActivityGuard { state };
    let session = AuthSession::new(Auth::from_secret(&secret));
    let client = build_client(secret.account.allow_insecure)?;
    let collection = if collection.ends_with('/') {
        collection
    } else {
        format!("{collection}/")
    };

    let remote_items = match fetch_remote_todos(&client, &session, &collection).await {
        Ok(items) => items,
        Err(error) => {
            set_error(state, list_id, Some(&error.message()));
            return Err(error);
        }
    };
    let remote_by_href: HashMap<String, RemoteTodo> = remote_items
        .iter()
        .map(|item| (item.href.clone(), item.clone()))
        .collect();

    let mut stats = ListSyncResult::default();
    let mut errors: Vec<String> = Vec::new();
    let mut removed_hrefs: HashSet<String> = HashSet::new();

    // Deletions requested locally.
    let (tombstones, local_tasks) = {
        let conn = state
            .db
            .lock()
            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
        let _ = db::purge_remote_deleted_tombstones(&conn, list_id);
        let all = db::tasks_for_list_including_deleted(&conn, list_id)
            .map_err(|error| CalDavError::Internal(error.to_string()))?;
        let tombstones: Vec<Task> = all.iter().filter(|task| task.deleted).cloned().collect();
        let active: Vec<Task> = all.into_iter().filter(|task| !task.deleted).collect();
        (tombstones, active)
    };

    for task in tombstones {
        let Some(href) = task.caldav_href.clone() else {
            continue;
        };
        match delete_remote(&client, &session, &href).await {
            Ok(()) => {
                let conn = state
                    .db
                    .lock()
                    .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
                db::clear_task_remote_link(&conn, task.id)
                    .map_err(|error| CalDavError::Internal(error.to_string()))?;
                db::purge_remote_deleted_tombstones(&conn, list_id)
                    .map_err(|error| CalDavError::Internal(error.to_string()))?;
                removed_hrefs.insert(href);
                stats.deleted += 1;
            }
            Err(error) => {
                if matches!(error, CalDavError::Unauthorized(_)) {
                    set_error(state, list_id, Some(&error.message()));
                    return Err(error);
                }
                errors.push(format!("Could not delete \"{}\" remotely: {}", task.title, error.message()));
            }
        }
    }

    // Push local changes to the server.
    let last_synced = list.last_synced_at.clone();
    let mut local_map: HashMap<i64, Task> = local_tasks
        .iter()
        .map(|task| (task.id, task.clone()))
        .collect();
    let (tag_names, place_names) = {
        let conn = state
            .db
            .lock()
            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
        let tags: HashMap<i64, String> = db::all_tags(&conn)
            .map_err(|error| CalDavError::Internal(error.to_string()))?
            .into_iter()
            .map(|tag| (tag.id, tag.name))
            .collect();
        let places: HashMap<i64, String> = db::all_places(&conn)
            .map_err(|error| CalDavError::Internal(error.to_string()))?
            .into_iter()
            .map(|place| (place.id, place.name))
            .collect();
        (tags, places)
    };

    let mut order: Vec<i64> = local_tasks.iter().map(|task| task.id).collect();
    order.sort_by_key(|id| {
        let task = &local_map[id];
        (depth_for_task(task, &local_map), task.id)
    });

    let mut pushed_hrefs: HashSet<String> = HashSet::new();
    for id in order {
        let task = match local_map.get(&id).cloned() {
            Some(task) => task,
            None => continue,
        };
        let needs_push = task.caldav_href.is_none() || task.sync_dirty || last_synced.is_none();
        if !needs_push {
            continue;
        }
        let parent_uid = task
            .parent_id
            .and_then(|parent_id| local_map.get(&parent_id))
            .and_then(|parent| parent.caldav_uid.clone());
        let names: Vec<String> = task
            .tags
            .iter()
            .filter_map(|tag_id| tag_names.get(tag_id).cloned())
            .collect();
        let place_name = task
            .place_id
            .and_then(|place_id| place_names.get(&place_id).cloned());
        let timestamp = chrono::Utc::now().timestamp_millis();
        let existing_href = task.caldav_href.clone();
        let uid = task
            .caldav_uid
            .clone()
            .unwrap_or_else(|| format!("tasks-rs-{}-{}@tasks-rs.local", task.id, timestamp));
        let ics = build_vtodo(
            &task,
            &uid,
            parent_uid.as_deref(),
            &names,
            place_name.as_deref(),
        );

        if let Some(href) = existing_href {
            let remote = remote_by_href.get(&href);
            if let Some(remote) = remote {
                if etag_conflict(task.caldav_etag.as_deref(), remote.etag.as_deref()) {
                    errors.push(format!(
                        "Conflict on \"{}\": the server has a newer version.",
                        task.title
                    ));
                    continue;
                }
                match put_todo(&client, &session, &href, &ics, remote.etag.as_deref(), false).await {
                    Ok(PutOutcome::Ok(etag)) => {
                        let conn = state
                            .db
                            .lock()
                            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
                        db::update_task_caldav_meta(&conn, id, Some(&uid), None, etag.as_deref())
                            .map_err(|error| CalDavError::Internal(error.to_string()))?;
                        if let Some(entry) = local_map.get_mut(&id) {
                            entry.caldav_uid = Some(uid);
                            entry.caldav_etag = etag;
                        }
                        pushed_hrefs.insert(href);
                        stats.updated += 1;
                    }
                    Ok(PutOutcome::NotFound) | Ok(PutOutcome::Conflict) => {
                        errors.push(format!(
                            "Conflict on \"{}\": the server has a newer version.",
                            task.title
                        ));
                    }
                    Ok(PutOutcome::Failed(message)) => errors.push(format!("\"{}\": {message}", task.title)),
                    Err(error) => {
                        if matches!(error, CalDavError::Unauthorized(_)) {
                            set_error(state, list_id, Some(&error.message()));
                            return Err(error);
                        }
                        errors.push(format!("\"{}\": {}", task.title, error.message()));
                    }
                }
                continue;
            }
            // The resource disappeared remotely; recreate it.
            let filename = format!("tasks-rs-{}-{}.ics", task.id, timestamp);
            let new_href = match resource_url(&collection, &filename) {
                Ok(url) => url,
                Err(error) => {
                    errors.push(error.message());
                    continue;
                }
            };
            match put_todo(&client, &session, &new_href, &ics, None, true).await {
                Ok(PutOutcome::Ok(etag)) => {
                    let conn = state
                        .db
                        .lock()
                        .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
                    db::update_task_caldav_meta(
                        &conn,
                        id,
                        Some(&uid),
                        Some(&new_href),
                        etag.as_deref(),
                    )
                    .map_err(|error| CalDavError::Internal(error.to_string()))?;
                    if let Some(entry) = local_map.get_mut(&id) {
                        entry.caldav_uid = Some(uid);
                        entry.caldav_href = Some(new_href.clone());
                        entry.caldav_etag = etag;
                    }
                    pushed_hrefs.insert(new_href);
                    stats.created += 1;
                }
                Ok(PutOutcome::Conflict) => errors.push(format!(
                    "Conflict on \"{}\": the server has a newer version.",
                    task.title
                )),
                Ok(PutOutcome::NotFound) => errors.push(format!("Could not upload \"{}\"", task.title)),
                Ok(PutOutcome::Failed(message)) => errors.push(format!("\"{}\": {message}", task.title)),
                Err(error) => errors.push(format!("\"{}\": {}", task.title, error.message())),
            }
        } else {
            let filename = format!("tasks-rs-{}-{}.ics", task.id, timestamp);
            let href = match resource_url(&collection, &filename) {
                Ok(url) => url,
                Err(error) => {
                    errors.push(error.message());
                    continue;
                }
            };
            match put_todo(&client, &session, &href, &ics, None, true).await {
                Ok(PutOutcome::Ok(etag)) => {
                    let conn = state
                        .db
                        .lock()
                        .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
                    db::update_task_caldav_meta(&conn, id, Some(&uid), Some(&href), etag.as_deref())
                        .map_err(|error| CalDavError::Internal(error.to_string()))?;
                    if let Some(entry) = local_map.get_mut(&id) {
                        entry.caldav_uid = Some(uid);
                        entry.caldav_href = Some(href.clone());
                        entry.caldav_etag = etag;
                    }
                    pushed_hrefs.insert(href);
                    stats.created += 1;
                }
                Ok(PutOutcome::Conflict) => errors.push(format!(
                    "Conflict on \"{}\": the resource already exists on the server.",
                    task.title
                )),
                Ok(PutOutcome::NotFound) => errors.push(format!("Could not upload \"{}\"", task.title)),
                Ok(PutOutcome::Failed(message)) => errors.push(format!("\"{}\": {message}", task.title)),
                Err(error) => errors.push(format!("\"{}\": {}", task.title, error.message())),
            }
        }
    }

    // Pull remote changes and deletions.
    let pull = {
        let conn = state
            .db
            .lock()
            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
        let current = db::tasks_for_list_including_deleted(&conn, list_id)
            .map_err(|error| CalDavError::Internal(error.to_string()))?;
        let mut pull_created = 0usize;
        let mut pull_updated = 0usize;
        let mut pull_deleted = 0usize;

        for task in current.iter().filter(|task| !task.deleted) {
            if let Some(href) = &task.caldav_href {
                if !pushed_hrefs.contains(href) && !remote_by_href.contains_key(href) {
                    db::hard_delete_task_row(&conn, task.id)
                        .map_err(|error| CalDavError::Internal(error.to_string()))?;
                    pull_deleted += 1;
                }
            }
        }

        let mut uid_to_id: HashMap<String, i64> = HashMap::new();
        let mut parent_updates: Vec<(i64, Option<String>)> = Vec::new();
        for remote in &remote_items {
            if removed_hrefs.contains(&remote.href) {
                continue;
            }
            if pushed_hrefs.contains(&remote.href) {
                if let Ok(Some(id)) = db::find_task_id_by_uid(&conn, list_id, &remote.uid) {
                    uid_to_id.insert(remote.uid.clone(), id);
                }
                continue;
            }
            let existing = db::find_task_by_href(&conn, list_id, &remote.href)
                .map_err(|error| CalDavError::Internal(error.to_string()))?;
            if let Some(task) = existing {
                if task.deleted {
                    continue;
                }
                if task.caldav_etag == remote.etag {
                    uid_to_id.insert(remote.uid.clone(), task.id);
                    continue;
                }
                let id = db::apply_remote_todo(&conn, list_id, remote)
                    .map_err(|error| CalDavError::Internal(error.to_string()))?;
                uid_to_id.insert(remote.uid.clone(), id);
                parent_updates.push((id, remote.parent_uid.clone()));
                pull_updated += 1;
            } else {
                let id = db::apply_remote_todo(&conn, list_id, remote)
                    .map_err(|error| CalDavError::Internal(error.to_string()))?;
                uid_to_id.insert(remote.uid.clone(), id);
                parent_updates.push((id, remote.parent_uid.clone()));
                pull_created += 1;
            }
        }
        for (id, parent_uid) in parent_updates {
            let parent_id = match parent_uid {
                Some(uid) => match uid_to_id.get(&uid).copied() {
                    Some(parent_id) => Some(parent_id),
                    None => db::find_task_id_by_uid(&conn, list_id, &uid)
                        .map_err(|error| CalDavError::Internal(error.to_string()))?,
                },
                None => None,
            };
            let parent_id = parent_id.filter(|parent_id| *parent_id != id);
            db::set_task_parent(&conn, id, parent_id)
                .map_err(|error| CalDavError::Internal(error.to_string()))?;
        }

        let all_errors_empty = errors.is_empty();
        if all_errors_empty {
            db::set_list_synced(&conn, list_id, &now_timestamp())
                .map_err(|error| CalDavError::Internal(error.to_string()))?;
        } else {
            db::set_list_sync_error(&conn, list_id, Some(&errors.join("; ")))
                .map_err(|error| CalDavError::Internal(error.to_string()))?;
        }
        (pull_created, pull_updated, pull_deleted)
    };

    stats.created += pull.0;
    stats.updated += pull.1;
    stats.deleted += pull.2;
    stats.remote_changes = pull.0 + pull.1 + pull.2;
    stats.errors = errors;
    if stats.errors.is_empty() {
        state.sync_coord.set_last_sync(now_timestamp());
    }
    if stats.remote_changes > 0 {
        state.bump_revision();
    }
    Ok(stats)
}

fn set_error(state: &AppState, list_id: i64, message: Option<&str>) {
    if let Ok(conn) = state.db.lock() {
        let _ = db::set_list_sync_error(&conn, list_id, message);
    }
}

async fn sync_lists_unlocked(state: &AppState, list_ids: Vec<i64>) -> SyncStats {
    let mut stats = SyncStats {
        lists: list_ids.len(),
        ..Default::default()
    };
    for list_id in list_ids {
        match sync_list(state, list_id).await {
            Ok(result) => {
                stats.synced += 1;
                stats.created += result.created;
                stats.updated += result.updated;
                stats.deleted += result.deleted;
                stats.remote_changes += result.remote_changes;
                if !result.errors.is_empty() {
                    stats.failed += 1;
                    for error in result.errors {
                        stats.errors.push(format!("List {list_id}: {error}"));
                    }
                }
            }
            Err(error) => {
                stats.failed += 1;
                stats.errors.push(format!("List {list_id}: {}", error.message()));
            }
        }
    }
    stats
}

pub async fn sync_lists(state: &AppState, list_ids: &[i64]) -> SyncStats {
    let _guard = state.sync_coord.lock().await;
    let wanted: HashSet<i64> = list_ids.iter().copied().collect();
    let valid: Vec<i64> = {
        let Ok(conn) = state.db.lock() else {
            return SyncStats {
                errors: vec!["Database lock poisoned".into()],
                ..Default::default()
            };
        };
        db::all_lists(&conn)
            .unwrap_or_default()
            .into_iter()
            .filter(|list| list.caldav_url.is_some() && wanted.contains(&list.id))
            .map(|list| list.id)
            .collect()
    };
    sync_lists_unlocked(state, valid).await
}

pub async fn sync_all_lists(state: &AppState) -> SyncStats {
    let _guard = state.sync_coord.lock().await;
    let list_ids: Vec<i64> = {
        let Ok(conn) = state.db.lock() else {
            return SyncStats {
                errors: vec!["Database lock poisoned".into()],
                ..Default::default()
            };
        };
        db::all_lists(&conn)
            .unwrap_or_default()
            .into_iter()
            .filter(|list| list.caldav_url.is_some())
            .map(|list| list.id)
            .collect()
    };
    sync_lists_unlocked(state, list_ids).await
}

pub async fn connect_account(
    state: &AppState,
    input: CalDavAccountInput,
) -> Result<ConnectedAccount, CalDavError> {
    let server_url = input.server_url.unwrap_or_default().trim().to_string();
    if server_url.is_empty() {
        return Err(CalDavError::BadRequest("Server URL is required".into()));
    }
    let base = Url::parse(&server_url)
        .map_err(|error| CalDavError::BadRequest(format!("Invalid server URL: {error}")))?;
    let username = input.username.unwrap_or_default().trim().to_string();
    if username.is_empty() {
        return Err(CalDavError::BadRequest("Username is required".into()));
    }
    let password = input.password.unwrap_or_default();
    let allow_insecure = input.allow_insecure.unwrap_or(false);
    let sync_interval_secs = match input.sync_interval_secs {
        Some(value) if value <= 2_592_000 => value,
        Some(_) => {
            return Err(CalDavError::BadRequest(
                "Pull refresh interval must be 0 (manual) or at most 2592000 seconds".into(),
            ))
        }
        None => std::env::var("CALDAV_SYNC_INTERVAL_SECS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|value| *value <= 2_592_000)
            .unwrap_or(30),
    };
    let name = input
        .name
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| {
            let host = base.host_str().unwrap_or("CalDAV");
            format!("CalDAV ({host})")
        });

    let temp_secret = CalDavAccountSecret {
        account: CalDavAccount {
            id: 0,
            name: name.clone(),
            server_url: server_url.clone(),
            username: username.clone(),
            allow_insecure,
            sync_interval_secs: 30,
        },
        password: password.clone(),
    };
    let client = build_client(allow_insecure)?;
    let session = AuthSession::new(Auth::from_secret(&temp_secret));
    let calendars = discover_calendars(&client, &session).await?;

    let _sync_guard = state.sync_coord.lock().await;
    let (account, lists) = {
        let conn = state
            .db
            .lock()
            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
        let account = db::create_account(
            &conn,
            &name,
            &server_url,
            &username,
            &password,
            allow_insecure,
            sync_interval_secs,
        )
        .map_err(|error| CalDavError::Internal(error.to_string()))?;
        let mut lists = Vec::new();
        for calendar in &calendars {
            let list = db::create_caldav_list(
                &conn,
                account.id,
                &calendar.name,
                &calendar.color,
                "cloud",
                &calendar.url,
            )
            .map_err(|error| CalDavError::Internal(error.to_string()))?;
            lists.push(list);
        }
        (account, lists)
    };

    let mut sync = SyncStats {
        lists: lists.len(),
        ..Default::default()
    };
    for list in &lists {
        match sync_list(state, list.id).await {
            Ok(result) => {
                sync.synced += 1;
                sync.created += result.created;
                sync.updated += result.updated;
                sync.deleted += result.deleted;
                sync.remote_changes += result.remote_changes;
                if !result.errors.is_empty() {
                    sync.failed += 1;
                    for error in result.errors {
                        sync.errors.push(format!("{}: {error}", list.name));
                    }
                }
            }
            Err(error) => {
                sync.failed += 1;
                sync.errors.push(format!("{}: {}", list.name, error.message()));
            }
        }
    }

    let refreshed_lists = {
        let conn = state
            .db
            .lock()
            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
        let mut refreshed = Vec::new();
        for list in lists {
            if let Ok(Some(fresh)) = db::get_list(&conn, list.id) {
                refreshed.push(fresh);
            }
        }
        refreshed
    };

    Ok(ConnectedAccount {
        account,
        lists: refreshed_lists,
        sync,
    })
}

pub async fn update_account(
    state: &AppState,
    id: i64,
    input: CalDavAccountInput,
) -> Result<CalDavAccount, CalDavError> {
    let existing = {
        let conn = state
            .db
            .lock()
            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
        db::get_account_secret(&conn, id)
            .map_err(|error| CalDavError::Internal(error.to_string()))?
            .ok_or_else(|| CalDavError::NotFound("CalDAV account not found".into()))?
    };
    let old = existing.account;
    let old_password = existing.password;

    let name = input
        .name
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| old.name.clone());
    let server_url = match input.server_url {
        Some(value) => {
            let value = value.trim().to_string();
            if value.is_empty() {
                return Err(CalDavError::BadRequest("Server URL is required".into()));
            }
            Url::parse(&value)
                .map_err(|error| CalDavError::BadRequest(format!("Invalid server URL: {error}")))?;
            value
        }
        None => old.server_url.clone(),
    };
    let username = match input.username {
        Some(value) => {
            let value = value.trim().to_string();
            if value.is_empty() {
                return Err(CalDavError::BadRequest("Username is required".into()));
            }
            value
        }
        None => old.username.clone(),
    };
    let password = match input.password {
        Some(value) if !value.is_empty() => value,
        _ => old_password.clone(),
    };
    let allow_insecure = input.allow_insecure.unwrap_or(old.allow_insecure);
    let sync_interval_secs = match input.sync_interval_secs {
        Some(value) if value <= 2_592_000 => value,
        Some(_) => {
            return Err(CalDavError::BadRequest(
                "Pull refresh interval must be 0 (manual) or at most 2592000 seconds".into(),
            ))
        }
        None => old.sync_interval_secs,
    };
    let connection_changed = server_url != old.server_url
        || username != old.username
        || password != old_password
        || allow_insecure != old.allow_insecure;

    let discovered = if connection_changed {
        let temp_secret = CalDavAccountSecret {
            account: CalDavAccount {
                id,
                name: name.clone(),
                server_url: server_url.clone(),
                username: username.clone(),
                allow_insecure,
                sync_interval_secs,
            },
            password: password.clone(),
        };
        let client = build_client(allow_insecure)?;
        let session = AuthSession::new(Auth::from_secret(&temp_secret));
        Some(discover_calendars(&client, &session).await?)
    } else {
        None
    };

    let _sync_guard = state.sync_coord.lock().await;
    let (account, list_ids) = {
        let conn = state
            .db
            .lock()
            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
        let account = db::update_account(
            &conn,
            id,
            &name,
            &server_url,
            &username,
            &password,
            allow_insecure,
            sync_interval_secs,
        )
        .map_err(|error| CalDavError::Internal(error.to_string()))?
        .ok_or_else(|| CalDavError::NotFound("CalDAV account not found".into()))?;

        if let Some(calendars) = discovered {
            let existing_lists: Vec<TaskList> = db::all_lists(&conn)
                .map_err(|error| CalDavError::Internal(error.to_string()))?
                .into_iter()
                .filter(|list| list.caldav_account_id == Some(id))
                .collect();
            let mut matched_ids: HashSet<i64> = HashSet::new();
            for calendar in calendars {
                let matched = existing_lists
                    .iter()
                    .find(|list| {
                        !matched_ids.contains(&list.id)
                            && list.caldav_url.as_deref() == Some(calendar.url.as_str())
                    })
                    .or_else(|| {
                        existing_lists.iter().find(|list| {
                            !matched_ids.contains(&list.id) && list.name == calendar.name
                        })
                    });
                if let Some(list) = matched {
                    matched_ids.insert(list.id);
                    if list.caldav_url.as_deref() != Some(calendar.url.as_str()) {
                        db::update_caldav_list_url(&conn, list.id, &calendar.url)
                            .map_err(|error| CalDavError::Internal(error.to_string()))?;
                        db::set_list_sync_error(&conn, list.id, None)
                            .map_err(|error| CalDavError::Internal(error.to_string()))?;
                    }
                } else {
                    let list = db::create_caldav_list(
                        &conn,
                        id,
                        &calendar.name,
                        &calendar.color,
                        "cloud",
                        &calendar.url,
                    )
                    .map_err(|error| CalDavError::Internal(error.to_string()))?;
                    matched_ids.insert(list.id);
                }
            }
        }

        let list_ids: Vec<i64> = db::all_lists(&conn)
            .map_err(|error| CalDavError::Internal(error.to_string()))?
            .into_iter()
            .filter(|list| list.caldav_account_id == Some(id))
            .map(|list| list.id)
            .collect();
        (account, list_ids)
    };

    if connection_changed {
        for list_id in list_ids {
            state.request_sync(list_id);
        }
    }

    Ok(account)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_baikal_digest_challenge() {
        let header = r#"Digest realm="BaikalDAV",qop="auth",nonce="6b3496cc026d9",opaque="d66d5f0524036afcb61420e358f990ce""#;
        let challenge = parse_digest_challenge(header).expect("challenge");
        assert_eq!(challenge.realm, "BaikalDAV");
        assert_eq!(challenge.nonce, "6b3496cc026d9");
        assert_eq!(
            challenge.opaque.as_deref(),
            Some("d66d5f0524036afcb61420e358f990ce")
        );
        assert_eq!(challenge.qop, vec!["auth"]);
        assert_eq!(challenge.algorithm, "MD5");
    }

    #[test]
    fn digest_response_matches_rfc2617_example() {
        let mut challenge = DigestChallenge {
            realm: "testrealm@host.com".into(),
            nonce: "dcd98b7102dd2f0e8b11d0f600bfb0c093".into(),
            opaque: Some("5ccc069c403ebaf9f0171e9517f40e41".into()),
            qop: vec!["auth".into(), "auth-int".into()],
            algorithm: "MD5".into(),
            nc: 0,
        };
        let auth = Auth {
            server_url: "http://example.test/".into(),
            username: "Mufasa".into(),
            password: "Circle Of Life".into(),
        };
        let header = challenge
            .authorization_with_cnonce("GET", "/dir/index.html", None, &auth, "0a4f113b")
            .expect("digest header");
        assert!(header.starts_with("Digest "));
        assert!(header.contains("username=\"Mufasa\""), "{header}");
        assert!(header.contains("realm=\"testrealm@host.com\""), "{header}");
        assert!(header.contains("uri=\"/dir/index.html\""), "{header}");
        assert!(header.contains("qop=auth"), "{header}");
        assert!(header.contains("nc=00000001"), "{header}");
        assert!(header.contains("cnonce=\"0a4f113b\""), "{header}");
        assert!(
            header.contains("response=\"6629fae49393a05397450978507c4ef1\""),
            "{header}"
        );
        assert!(
            header.contains("opaque=\"5ccc069c403ebaf9f0171e9517f40e41\""),
            "{header}"
        );
        let second = challenge
            .authorization_with_cnonce("GET", "/dir/index.html", None, &auth, "0a4f113b")
            .expect("second digest header");
        assert!(second.contains("nc=00000002"), "{second}");
    }
}
