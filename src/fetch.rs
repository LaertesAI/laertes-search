//! Thin HTTP layer: one shared client, hard byte cap, every body counted.

use std::time::Duration;

pub const DEFAULT_CAP: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Fetched {
    pub status: u16,
    /// Body text, cut at `cap` bytes.
    pub body: String,
    /// Bytes read, at most `cap`.
    pub bytes_raw: usize,
    pub truncated: bool,
}

/// Addresses of this machine and of the local network. A page that a model fetches on the word of another page must not
/// reach a router, a cloud metadata service or a program on localhost.
pub fn is_private(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            a.is_loopback() || a.is_private() || a.is_link_local() || a.is_unspecified() || a.is_broadcast() || a.is_multicast()
                || o[0] == 0 || (o[0] == 100 && (64..128).contains(&o[1]))
        }
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(v4) => is_private(IpAddr::V4(v4)),
            None => a.is_loopback() || a.is_unspecified() || a.is_multicast() || (a.segments()[0] & 0xfe00) == 0xfc00 || (a.segments()[0] & 0xffc0) == 0xfe80,
        },
    }
}

fn private_allowed() -> bool {
    std::env::var("SEARCH_ALLOW_PRIVATE").map(|v| v == "1").unwrap_or(false)
}

/// Resolves names and drops private addresses. It runs for every connection, so a redirect and a name that points to
/// 127.0.0.1 are covered too.
struct PublicOnly;

impl reqwest::dns::Resolve for PublicOnly {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let found: Vec<std::net::SocketAddr> = tokio::net::lookup_host((name.as_str(), 0)).await?.filter(|a| !is_private(a.ip())).collect();
            if found.is_empty() {
                return Err(format!("{} has no public address", name.as_str()).into());
            }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// A numeric address in the URL never reaches the resolver, so it is checked here.
fn literal_private(url: &reqwest::Url) -> bool {
    url.host_str().and_then(|h| h.trim_matches(|c| c == '[' || c == ']').parse().ok()).map(is_private).unwrap_or(false)
}

fn build(timeout: Duration, public_only: bool) -> reqwest::Client {
    let base = reqwest::Client::builder().timeout(timeout).user_agent(crate::USER_AGENT);
    let base = if public_only {
        base.dns_resolver(std::sync::Arc::new(PublicOnly)).redirect(reqwest::redirect::Policy::custom(|a| {
            if a.previous().len() > 5 {
                a.error("too many redirects")
            } else if literal_private(a.url()) {
                a.error("redirect to a private address")
            } else {
                a.follow()
            }
        }))
    } else {
        base.redirect(reqwest::redirect::Policy::limited(5))
    };
    base.build().expect("the HTTP client has no invalid setting")
}

/// For the built-in sources. The SearxNG of the person may run on localhost.
pub fn client(timeout: Duration) -> reqwest::Client {
    build(timeout, false)
}

/// For addresses that came in with the call (`fetch_url`, feeds): public hosts only, unless `SEARCH_ALLOW_PRIVATE=1`.
pub fn client_for_foreign_urls(timeout: Duration) -> reqwest::Client {
    build(timeout, !private_allowed())
}

/// An absolute http(s) URL that does not name a private address.
pub fn check_url(url: &str) -> Result<(), String> {
    let parsed = reqwest::Url::parse(url).map_err(|_| "url must be an absolute http(s) URL".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("url must be an absolute http(s) URL".to_string());
    }
    if literal_private(&parsed) && !private_allowed() {
        return Err("this address belongs to the local network. Set SEARCH_ALLOW_PRIVATE=1 to allow it.".to_string());
    }
    Ok(())
}

/// GET one URL as text. Reading stops at `cap` bytes. Errors are strings because they end up in the report.
pub async fn get(client: &reqwest::Client, url: &str, cap: usize) -> Result<Fetched, String> {
    let cap = if cap == 0 { DEFAULT_CAP } else { cap };
    let mut resp = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json, application/atom+xml, text/html;q=0.8, text/plain;q=0.7, */*;q=0.5")
        .send()
        .await
        .map_err(|e| {
            let mut text = format!("request failed: {e}");
            let mut cause = std::error::Error::source(&e);
            while let Some(c) = cause {
                text = format!("{text}: {c}");
                cause = c.source();
            }
            text
        })?;
    let status = resp.status().as_u16();
    let kind = resp.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_lowercase();
    if ["image/", "audio/", "video/", "font/", "application/pdf", "application/zip", "application/octet-stream"].iter().any(|k| kind.starts_with(k)) {
        return Err(format!("the page is {kind}, not text"));
    }
    let mut bytes: Vec<u8> = Vec::new();
    let mut truncated = false;
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("body failed: {e}"))? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > cap {
            bytes.truncate(cap);
            truncated = true;
            break;
        }
    }
    Ok(Fetched { status, bytes_raw: bytes.len(), body: String::from_utf8_lossy(&bytes).to_string(), truncated })
}

/// Percent-encode a query value the way every GET API expects it.
pub fn encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for b in s.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_local_network_is_out_of_reach() {
        for url in ["http://127.0.0.1:631/", "http://169.254.169.254/latest/meta-data", "http://192.168.1.1", "http://[::1]/", "http://[::ffff:10.0.0.1]/", "http://2130706433/", "file:///etc/passwd", "ftp://a.b"] {
            assert!(check_url(url).is_err(), "{url}");
        }
        assert!(check_url("https://example.org/a?b=c").is_ok());
    }

    #[tokio::test]
    async fn a_name_that_points_to_this_machine_is_refused() {
        let e = get(&client_for_foreign_urls(Duration::from_secs(3)), "http://localhost:9/", 0).await.unwrap_err();
        assert!(e.contains("no public address"), "{e}");
    }

    #[test]
    fn encodes_spaces_and_reserved_chars() {
        assert_eq!(encode_query("zero kyc"), "zero%20kyc");
        assert_eq!(encode_query("a&b=c"), "a%26b%3Dc");
        assert_eq!(encode_query("ä"), "%C3%A4");
    }

    #[test]
    fn client_builds_with_custom_timeout() {
        let c = client(Duration::from_millis(1200));
        let _ = c;
    }
}