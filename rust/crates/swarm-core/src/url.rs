//! Minimal URL parsing for local tour targets (http/https only).

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlParts {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub path: String,
    pub query: String,
}

impl UrlParts {
    pub fn is_local(&self) -> bool {
        matches!(self.host.as_str(), "localhost" | "127.0.0.1" | "::1")
    }

    /// scheme://host[:port] with default port omitted.
    pub fn origin(&self) -> String {
        let default = if self.scheme == "https" { 443 } else { 80 };
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == default {
            format!("{}://{}", self.scheme, host)
        } else {
            format!("{}://{}:{}", self.scheme, host, self.port)
        }
    }

    pub fn start_request(&self) -> String {
        let mut out = if self.path.is_empty() {
            "/".to_string()
        } else {
            self.path.clone()
        };
        if !self.query.is_empty() {
            out.push('?');
            out.push_str(&self.query);
        }
        out
    }
}

pub fn parse_url(raw: &str) -> Result<UrlParts, String> {
    let (scheme, rest) = raw
        .split_once("://")
        .ok_or_else(|| "missing scheme (expected http:// or https://)".to_string())?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(format!("unsupported scheme {scheme:?}"));
    }

    let (authority, tail) = match rest.find(|c| c == '/' || c == '?' || c == '#') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return Err("missing host".to_string());
    }
    if authority.contains('@') {
        return Err("credentials in the URL are not allowed".to_string());
    }

    let (host, port_text) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let end = after_bracket
            .find(']')
            .ok_or_else(|| "unterminated IPv6 host".to_string())?;
        let host = &after_bracket[..end];
        let rest = &after_bracket[end + 1..];
        if rest.is_empty() {
            (host, None)
        } else if let Some(port) = rest.strip_prefix(':') {
            (host, Some(port))
        } else {
            return Err("invalid authority after IPv6 host".to_string());
        }
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if host.contains(':') {
            return Err("IPv6 hosts must be wrapped in brackets".to_string());
        }
        (host, Some(port))
    } else {
        (authority, None)
    };

    let host = host.to_ascii_lowercase();
    if host.is_empty() {
        return Err("missing host".to_string());
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    let port = match port_text {
        Some(text) => text
            .parse::<u16>()
            .map_err(|_| format!("invalid port {text:?}"))?,
        None => default_port,
    };
    if port == 0 {
        return Err("port must not be zero".to_string());
    }

    let tail = tail.split('#').next().unwrap_or("");
    let (path, query) = if tail.is_empty() {
        ("/".to_string(), String::new())
    } else if let Some(query) = tail.strip_prefix('?') {
        ("/".to_string(), query.to_string())
    } else {
        match tail.split_once('?') {
            Some((path, query)) => (path.to_string(), query.to_string()),
            None => (tail.to_string(), String::new()),
        }
    };

    Ok(UrlParts {
        scheme,
        host,
        port,
        path,
        query,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_local_urls() {
        let url = parse_url("http://127.0.0.1:8765/next?x=1#frag").unwrap();
        assert_eq!(url.scheme, "http");
        assert_eq!(url.host, "127.0.0.1");
        assert_eq!(url.port, 8765);
        assert_eq!(url.path, "/next");
        assert_eq!(url.query, "x=1");
        assert!(url.is_local());
        assert_eq!(url.origin(), "http://127.0.0.1:8765");
        assert_eq!(url.start_request(), "/next?x=1");
    }

    #[test]
    fn parses_defaults_and_ipv6() {
        let url = parse_url("https://localhost/").unwrap();
        assert_eq!(url.port, 443);
        assert_eq!(url.origin(), "https://localhost");

        let url = parse_url("http://[::1]:9000/a").unwrap();
        assert_eq!(url.host, "::1");
        assert_eq!(url.port, 9000);
        assert_eq!(url.origin(), "http://[::1]:9000");
    }

    #[test]
    fn rejects_bad_urls() {
        assert!(parse_url("ftp://localhost/").is_err());
        assert!(parse_url("http://user:pass@localhost:8765/").is_err());
        assert!(parse_url("http://localhost:notaport/").is_err());
        assert!(parse_url("http://:8765/").is_err());
    }
}
