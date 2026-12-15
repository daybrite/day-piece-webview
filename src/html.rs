// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
//! Locally generated documents with a native web origin.
use super::{IntoReactive, Reactive, Signal, WebView, web_view};
use super::{
    ResourceProvider, ResourceResponse, WebPatch,
    navigation::{Observer, tagged},
};
use day_spec::Support;
use std::fmt::Write as _;
use std::sync::RwLock;
use std::{fmt, sync::Arc};

/// Whether the native renderer can assign a web origin to locally supplied HTML.
pub fn html_support() -> Support {
    if cfg!(any(
        all(
            any(feature = "appkit", feature = "gtk"),
            target_os = "macos"
        ),
        all(feature = "uikit", target_os = "ios"),
        all(feature = "material", target_os = "android"),
        all(feature = "gtk", target_os = "linux"),
        all(feature = "qt", day_qt_webengine),
        all(feature = "arkui", target_env = "ohos"),
    )) {
        Support::Native
    } else if cfg!(any(
        all(feature = "dom", target_arch = "wasm32"),
        all(feature = "xaml", windows)
    )) {
        Support::Emulated
    } else {
        Support::Unsupported
    }
}

/// A snapshot of an application's HTML for the native renderer.
#[derive(Clone, PartialEq, Eq)]
pub struct HtmlDocument {
    pub(crate) base_url: Arc<str>,
    pub(crate) html: Arc<str>,
}

impl fmt::Debug for HtmlDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HtmlDocument")
            .field("base_url", &self.base_url)
            .field("bytes", &self.html.len())
            .finish()
    }
}

#[derive(Clone)]
pub(super) struct HtmlSource {
    pub base_url: Arc<str>,
    pub html: Reactive<Arc<str>>,
    pub automatic: bool,
    pub frame_origins: Option<String>,
}

type DocumentSlot = Arc<RwLock<(Option<String>, Arc<str>)>>;
#[derive(Clone)]
pub(super) struct Loader {
    pub source: HtmlSource,
    pub fallback: Option<(ResourceProvider, DocumentSlot)>,
    pub observer: Observer,
}
impl Loader {
    pub(super) fn new(source: HtmlSource, observer: Observer, emulate: bool) -> Self {
        let fallback = emulate.then(|| {
            let slot: DocumentSlot = Arc::new(RwLock::new((None, "".into())));
            let content = slot.clone();
            let provider = ResourceProvider::new(move |request| {
                if request.path != "document" {
                    return ResourceResponse::not_found();
                }
                let body = content
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if body.0 != request.query {
                    return ResourceResponse::error(410);
                }
                ResourceResponse::new("text/html; charset=utf-8", body.1.as_bytes())
            });
            (provider, slot)
        });
        Self {
            source,
            fallback,
            observer,
        }
    }

    pub(super) fn load(&self, html: Arc<str>) -> WebPatch {
        let base = &self.source.base_url;
        let id = self.observer.start(base, true);
        let html = prepare(
            html,
            self.source.frame_origins.as_deref(),
            self.fallback.as_ref().map(|_| base.as_ref()),
        );
        if let Some((provider, slot)) = &self.fallback {
            let address = tagged(&provider.url("document"), id);
            let query = address.split_once('?').map(|(_, query)| query.to_owned());
            *slot
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = (query, html);
            WebPatch::Load(address)
        } else {
            WebPatch::LoadHtml(HtmlDocument {
                base_url: if id == 0 {
                    base.clone()
                } else {
                    tagged(base, id).into()
                },
                html,
            })
        }
    }
}

/// Only complete, credential-free origins are accepted. A caller cannot splice
/// wildcards, paths, or additional CSP directives into a generated policy.
pub(super) fn origins<I, S>(values: I) -> Result<Vec<String>, HtmlError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    values
        .into_iter()
        .map(|value| {
            let raw = value.as_ref();
            let parsed = url::Url::parse(raw).map_err(|_| HtmlError::InvalidOrigin)?;
            if validated_base(raw).is_err()
                || parsed.path() != "/"
                || parsed.query().is_some()
                || parsed.fragment().is_some()
                || raw.contains(['*', ';', '\'', '"', '<', '>', ','])
                || raw.chars().any(char::is_whitespace)
            {
                return Err(HtmlError::InvalidOrigin);
            }
            Ok(parsed.origin().ascii_serialization())
        })
        .collect()
}

fn prepare(html: Arc<str>, frames: Option<&str>, base: Option<&str>) -> Arc<str> {
    if frames.is_none() && base.is_none() {
        return html;
    }
    let mut prefix = String::from("<meta charset=\"utf-8\">");
    if let Some(frames) = frames {
        let allow = if frames.is_empty() { "'none'" } else { frames };
        let _ = write!(
            prefix,
            r#"<meta http-equiv="Content-Security-Policy" content="frame-src {allow}">"#
        );
    }
    let trimmed = html.trim_start_matches('\u{feff}').trim_start();
    let standard = "<!doctype html>";
    let body = trimmed
        .get(..standard.len())
        .filter(|head| head.eq_ignore_ascii_case(standard))
        .map_or(trimmed, |_| &trimmed[standard.len()..]);
    // The first base wins. Preserve a publisher-supplied base in generated articles.
    if let Some(base) = base
        && !body
            .as_bytes()
            .windows(5)
            .any(|w| w.eq_ignore_ascii_case(b"<base"))
    {
        let escaped = base
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;");
        let _ = write!(prefix, r#"<base href="{escaped}">"#);
    }
    format!("{standard}{prefix}{body}").into()
}
/// Why a locally supplied HTML document could not be displayed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HtmlError {
    /// The supplied base is not an absolute HTTP(S) URL without credentials.
    InvalidBase,
    /// A frame or message policy contains something other than a web origin.
    InvalidOrigin,
    /// The target lacks a suitable document loader.
    Unsupported,
}

impl fmt::Display for HtmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidBase => "expected an absolute HTTP(S) base URL without credentials",
            Self::InvalidOrigin => "expected an HTTP(S) origin without a path or credentials",
            Self::Unsupported => "loading HTML with a base URL is unavailable on this target",
        })
    }
}

impl std::error::Error for HtmlError {}

fn validated_base(base: &str) -> Result<Arc<str>, HtmlError> {
    let url = url::Url::parse(base).map_err(|_| HtmlError::InvalidBase)?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(HtmlError::InvalidBase);
    }
    Ok(url.as_str().into())
}

/// Display trusted, locally generated HTML with an app-controlled HTTP(S) base URL.
/// Native HTML loading uses the supplied base for the document and relative references.
/// Emulated loading uses a local resource URL with an injected base for relative references.
/// Check [`WebRenderer::html_support`](crate::WebRenderer::html_support) when origin matters.
/// A document's own `<base href>` can
/// change link resolution independently. Only use an origin you control and sanitize any
/// untrusted content before including it, as scripts run with that origin's privileges.
///
/// Pass a string, signal, or closure. The view samples it on creation and on each
/// [`go`](WebView::go). The URL binding reports navigation independently of the HTML source.
/// External main-frame links follow [`crate::LinkPolicy`]. Embedded frames can load normally.
///
/// # Errors
///
/// Returns [`HtmlError::InvalidBase`] for a non-web base or embedded credentials, or
/// [`HtmlError::Unsupported`] when [`html_support`] is [`Support::Unsupported`].
pub fn web_view_html<M>(
    html: impl IntoReactive<String, M>,
    base_url: &str,
) -> Result<WebView, HtmlError> {
    let html = html.into_reactive();
    web_view_html_shared(move || Arc::<str>::from(html.get()), base_url)
}

/// Like [`web_view_html`], accepting shared buffers to avoid copying a whole article per read.
///
/// # Errors
/// Returns the same errors as [`web_view_html`].
pub fn web_view_html_shared<M>(
    html: impl IntoReactive<Arc<str>, M>,
    base_url: &str,
) -> Result<WebView, HtmlError> {
    let base_url = validated_base(base_url)?;
    let renderer = if html_support() != Support::Unsupported {
        crate::WebRenderer::WebView
    } else if crate::WebRenderer::Servo.available() {
        crate::WebRenderer::Servo
    } else {
        return Err(HtmlError::Unsupported);
    };
    let mut view = web_view(Signal::new(base_url.to_string()));
    view.renderer = renderer;
    view.html = Some(HtmlSource {
        base_url,
        html: html.into_reactive(),
        automatic: false,
        frame_origins: None,
    });
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_bases_are_absolute_and_credential_free() {
        for base in [
            "",
            "/relative",
            "//host/path",
            "https://",
            "file:///tmp/index.html",
            "data:text/html,test",
            "javascript:alert(1)",
            "day-resource://p1/",
            "https://me@host/",
            "http://:secret@host/",
        ] {
            assert_eq!(validated_base(base), Err(HtmlError::InvalidBase), "{base}");
        }
        assert_eq!(
            &*validated_base("https://org.example.Reader").unwrap(),
            "https://org.example.reader/"
        );
        assert_eq!(
            &*validated_base("http://localhost:1234/path/").unwrap(),
            "http://localhost:1234/path/"
        );
    }

    #[test]
    fn unsupported_targets_never_navigate_to_the_base() {
        if html_support() == Support::Unsupported {
            assert!(matches!(
                web_view_html(String::new(), "https://example.invalid/"),
                Err(HtmlError::Unsupported)
            ));
        }
    }

    #[test]
    fn policy_and_shared_document() {
        for invalid in [
            "https://*.example",
            "https://user@example.org",
            "data:,",
            "https://example.org/child",
            "https://example.org; script-src *",
            "https://example.org?x",
        ] {
            assert_eq!(origins([invalid]), Err(HtmlError::InvalidOrigin));
        }
        assert_eq!(
            origins(["https://EXAMPLE.org:443/"]).unwrap(),
            ["https://example.org"]
        );
        let html: Arc<str> =
            r#"<!DOCTYPE html><base href="https://publisher.example/"><p>private text</p>"#.into();
        assert!(Arc::ptr_eq(&html, &prepare(html.clone(), None, None)));
        let result = prepare(html.clone(), Some(""), Some("https://app.example/"));
        assert_eq!(result.matches("<base").count(), 1);
        assert!(result.contains("frame-src 'none'"));
        assert!(!result.contains("app.example"));
        let doc = HtmlDocument {
            html,
            base_url: "https://app.example/".into(),
        };
        assert!(!format!("{doc:?}").contains("private text"));
    }
}
