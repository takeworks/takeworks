//! Opens web pages, as what it is: a tool that says so and does not pretend to be a browser.

use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use futures_util::StreamExt;
use reqwest::{
    Client, Response, Url,
    header::{ACCEPT, ACCEPT_LANGUAGE, CONTENT_TYPE, LOCATION, USER_AGENT},
    redirect::Policy,
};

use crate::{Error, Result, address};

const NAME: &str = "Mozilla/5.0 (compatible; video-research-tool/1.0)";
const PATIENCE: Duration = Duration::from_secs(12);
const MAX_REDIRECTS: usize = 10;
/// The rest of a longer page is not read.
const MAX_PAGE_BYTES: usize = 3_000_000;

/// Opens pages on the public internet.
#[derive(Debug, Clone, Copy)]
pub struct Web {
    may_open: fn(IpAddr) -> bool,
    /// Pages live on the two usual ports. Other ports are often someone's internal service.
    any_port: bool,
}

impl Default for Web {
    fn default() -> Self {
        Self { may_open: address::is_public, any_port: false }
    }
}

/// A page as it arrived.
#[derive(Debug)]
pub(crate) struct Page {
    /// After redirects.
    pub url: String,
    pub text: String,
}

impl Web {
    /// Also opens pages on this computer.
    #[cfg(test)]
    pub(crate) fn for_tests() -> Self {
        Self { may_open: |_| true, any_port: true }
    }

    /// Whether an address is on the public internet.
    pub async fn is_public(&self, url: &str) -> bool {
        match Url::parse(url) {
            Ok(url) => self.look_up(&url).await.is_ok(),
            Err(_) => false,
        }
    }

    /// Where a page lives. Every address of its name has to be public.
    async fn look_up(&self, url: &Url) -> Result<Vec<SocketAddr>> {
        if !matches!(url.scheme(), "http" | "https") || !(self.any_port || matches!(url.port(), None | Some(80 | 443)))
        {
            return Err(Error::ForbiddenAddress);
        }
        let port = url.port_or_known_default().ok_or(Error::ForbiddenAddress)?;
        let host = url.host_str().ok_or(Error::ForbiddenAddress)?.trim_matches(['[', ']']);
        let found = tokio::time::timeout(PATIENCE, tokio::net::lookup_host((host, port))).await;
        let found: Vec<SocketAddr> = found.ok().and_then(std::result::Result::ok).into_iter().flatten().collect();
        if found.is_empty() || !found.iter().all(|a| (self.may_open)(a.ip())) {
            return Err(Error::ForbiddenAddress);
        }
        Ok(found)
    }

    /// One request, sent to exactly the addresses that were checked. A second look-up could give others.
    async fn ask(&self, url: &Url) -> Result<Response> {
        let places = self.look_up(url).await?;
        let mut client = Client::builder().redirect(Policy::none()).timeout(PATIENCE);
        if let Some(name) = url.domain() {
            client = client.resolve_to_addrs(name, &places);
        }
        let request = client.build()?.get(url.clone());
        let accept = "text/html,application/xhtml+xml,application/json;q=0.9";
        let request = request.header(USER_AGENT, NAME).header(ACCEPT, accept).header(ACCEPT_LANGUAGE, "en,vi;q=0.8");
        Ok(request.send().await?)
    }

    /// Opens a page. Every redirect is checked like the first address.
    pub(crate) async fn open(&self, url: &str) -> Result<Page> {
        let mut url = Url::parse(url).map_err(|_| Error::ForbiddenAddress)?;
        for _ in 0..=MAX_REDIRECTS {
            let response = self.ask(&url).await?;
            if response.status().is_redirection() {
                let next = response.headers().get(LOCATION).and_then(|next| next.to_str().ok());
                url = next.and_then(|next| url.join(next).ok()).ok_or(Error::ForbiddenAddress)?;
                continue;
            }
            return Ok(Page { text: read(response.error_for_status()?).await?, url: url.into() });
        }
        Err(Error::Unanswered("it redirects forever".into()))
    }
}

async fn read(response: Response) -> Result<String> {
    let kind = response.headers().get(CONTENT_TYPE).and_then(|kind| kind.to_str().ok()).unwrap_or("text/plain");
    let kind = kind.to_lowercase();
    if !["html", "json", "text/plain"].iter().any(|text| kind.contains(text)) {
        return Err(Error::NotText);
    }
    let charset = kind.split("charset=").nth(1).map(|name| name.split(';').next().unwrap_or(name));
    let encoding =
        charset.and_then(|name| encoding_rs::Encoding::for_label(name.trim_matches(['"', '\'', ' ']).as_bytes()));
    let mut bytes = Vec::new();
    let mut parts = response.bytes_stream();
    while let Some(part) = parts.next().await {
        bytes.extend_from_slice(&part?);
        if bytes.len() >= MAX_PAGE_BYTES {
            bytes.truncate(MAX_PAGE_BYTES);
            break;
        }
    }
    Ok(encoding.unwrap_or(encoding_rs::UTF_8).decode(&bytes).0.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::tests::serve;

    #[tokio::test]
    async fn pages_on_this_computer_stay_closed() {
        let web = Web::default();
        let local = serve(|_| (200, "text/html", b"secret".to_vec())).await;
        for url in [
            local.as_str(),
            "http://localhost/",
            "http://[::1]/",
            "http://169.254.169.254/",
            "file:///etc/hosts",
            "ftp://example.com/",
            "nonsense",
        ] {
            assert!(!web.is_public(url).await, "{url}");
            assert!(matches!(web.open(url).await, Err(Error::ForbiddenAddress)), "{url}");
        }
    }

    #[tokio::test]
    async fn a_redirect_is_checked_too() {
        // the first page may be opened, the one it points at may not
        let web = Web { may_open: |ip| ip == IpAddr::from([127, 0, 0, 1]), any_port: true };
        let server = serve(|_| (302, "location: http://[::1]:1/", Vec::new())).await;
        assert!(matches!(web.open(&server).await, Err(Error::ForbiddenAddress)));
    }

    #[tokio::test]
    async fn reads_text_in_any_encoding_and_nothing_else() {
        let web = Web::for_tests();
        let server = serve(|path| match path {
            "/old" => (200, "text/html; charset=windows-1258", b"Tr\xe0".to_vec()),
            "/picture" => (200, "image/png", b"x".to_vec()),
            "/gone" => (404, "text/html", b"no".to_vec()),
            "/long" => (200, "text/html", vec![b'a'; MAX_PAGE_BYTES + 5]),
            "/loop" => (302, "location: /loop", Vec::new()),
            _ => (302, "location: /old", Vec::new()),
        })
        .await;
        let page = web.open(&format!("{server}start")).await.unwrap();
        assert_eq!((page.text.as_str(), page.url), ("Trà", format!("{server}old")));
        assert!(matches!(web.open(&format!("{server}picture")).await, Err(Error::NotText)));
        assert!(matches!(web.open(&format!("{server}gone")).await, Err(Error::Unanswered(_))));
        assert!(matches!(web.open(&format!("{server}loop")).await, Err(Error::Unanswered(_))));
        assert_eq!(web.open(&format!("{server}long")).await.unwrap().text.len(), MAX_PAGE_BYTES);
    }
}
