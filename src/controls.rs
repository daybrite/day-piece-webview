// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
//! Commands use the view's existing request/reply channel so teardown cancels pending work.
use super::{EvalError, JsHandle, NavigationKind, WebRenderer, navigation::Observer};
use day_spec::Support;
use std::{cell::Cell, rc::Rc};

const APPLE: bool = cfg!(any(
    all(
        target_os = "macos",
        any(feature = "appkit", feature = "gtk")
    ),
    all(target_os = "ios", feature = "uikit")
));
const QT: bool = cfg!(all(feature = "qt", day_qt_webengine));
const ARK: bool = cfg!(all(target_env = "ohos", feature = "arkui"));
const WINDOWS: bool = cfg!(all(windows, feature = "xaml"));
const ANDROID: bool = cfg!(all(target_os = "android", feature = "material"));
const GTK: bool = cfg!(all(target_os = "linux", feature = "gtk"));

fn capability(native: bool) -> Support {
    if native {
        Support::Native
    } else if super::eval_support() == Support::Native
        && !cfg!(all(feature = "qt", not(day_qt_webengine)))
    {
        Support::Emulated
    } else {
        Support::Unsupported
    }
}

/// Emulation controls accessible HTML media elements. It cannot control arbitrary cross-origin frames.
pub fn media_suspension_support() -> Support {
    capability(APPLE || ARK)
}
/// Native document search or the engine's window.find interface.
pub fn find_support() -> Support {
    capability(APPLE || QT || ANDROID || GTK || ARK || WINDOWS)
}
/// Native print UI or a browser print request.
pub fn print_support() -> Support {
    capability(APPLE || WINDOWS || ANDROID || GTK || ARK || QT)
}
/// Direct, in-memory PDF export. The system print dialog may offer additional destinations.
pub fn pdf_support() -> Support {
    if APPLE || QT || WINDOWS || ARK {
        Support::Native
    } else {
        Support::Unsupported
    }
}

impl WebRenderer {
    /// Suspension can reach only the frames that this engine can access.
    pub fn media_suspension_support(self) -> Support {
        match self {
            Self::WebView => media_suspension_support(),
            Self::Servo if self.available() => Support::Emulated,
            Self::Servo => Support::Unsupported,
        }
    }
    /// Document search may require a scriptable page with window.find.
    pub fn find_support(self) -> Support {
        match self {
            Self::WebView => find_support(),
            Self::Servo if self.available() => Support::Emulated,
            Self::Servo => Support::Unsupported,
        }
    }
    /// Whether the engine can present a print dialog.
    pub fn print_support(self) -> Support {
        match self {
            Self::WebView => print_support(),
            Self::Servo => Support::Unsupported,
        }
    }
    /// Whether the engine can render a document into a PDF buffer.
    pub fn pdf_support(self) -> Support {
        match self {
            Self::WebView => pdf_support(),
            Self::Servo => Support::Unsupported,
        }
    }
}

const MEDIA: &str = r"((suspended) => {
    const key = Symbol.for('dev.daybrite.webview.media');
    function apply(doc) {
        const state = doc[key];
        if (suspended && !state) {
            const playing = new Set();
            function pause(media) {
                if (!media.paused && !media.ended) { playing.add(media); media.pause(); }
            }
            const started = e => { if (e.target?.matches?.('video,audio')) pause(e.target); };
            doc.addEventListener('play',started,true);
            doc.querySelectorAll('video,audio').forEach(pause);
            doc[key] = {playing,started};
        } else if (!suspended && state) {
            doc.removeEventListener('play',state.started,true);
            delete doc[key];
            for (const item of state.playing)
                if (item.isConnected && !item.ended) item.play().catch(()=>{});
        }
        for (const frame of doc.querySelectorAll('iframe')) {
            try { if (frame.contentDocument) apply(frame.contentDocument); } catch {}
        }
    }
    apply(document);
    return true;
})";

impl JsHandle {
    async fn command(&self, request: &serde_json::Value) -> Result<String, EvalError> {
        self.data_request_value(request).await.map_err(|e| match e {
            EvalError::Threw { name, .. } if name == "Unsupported" => EvalError::Unsupported,
            _ => e,
        })
    }

    /// Suspend currently playing media until [`Self::resume_all_media`].
    /// # Errors
    /// Returns an evaluation error if the view is gone or the engine refuses the command.
    pub async fn pause_all_media(&self) -> Result<(), EvalError> {
        self.set_media(true).await
    }

    /// Lift suspension without starting media that was already paused.
    /// # Errors
    /// Returns an evaluation error if the command is unavailable.
    pub async fn resume_all_media(&self) -> Result<(), EvalError> {
        self.set_media(false).await
    }

    async fn set_media(&self, value: bool) -> Result<(), EvalError> {
        if (APPLE || ARK) && self.renderer() == WebRenderer::WebView {
            self.command(&serde_json::json!({"operation":"suspend-media","value":value}))
                .await?;
        } else {
            self.eval(format!("{MEDIA}({value})")).await?;
        }
        Ok(())
    }

    /// Select the next or previous occurrence, wrapping at the document boundary.
    /// An empty query clears the selection. The bool reports whether a match was found.
    /// # Errors
    /// Returns an evaluation error for an unavailable engine or inaccessible frame.
    pub async fn find_in_page(&self, text: &str, backwards: bool) -> Result<bool, EvalError> {
        if self.renderer() == WebRenderer::WebView && find_support() == Support::Native {
            match self
                .command(&serde_json::json!({"operation":"find","text":text,"backwards":backwards}))
                .await
            {
                Ok(reply) => {
                    return serde_json::from_str(&reply).map_err(|_| EvalError::Unsupported);
                }
                Err(EvalError::Unsupported) => {} // Legacy WebView2 runtime.
                Err(error) => return Err(error),
            }
        }
        let text = serde_json::Value::String(text.to_owned());
        let result = self
            .eval(format!(
                r"(() => {{
                const q={text};
                if (!q) {{ getSelection()?.removeAllRanges(); return false; }}
                if (!window.find) return null;
                return window.find(q,false,{backwards},true,false,false,false);
            }})()"
            ))
            .await?;
        serde_json::from_str(&result).map_err(|_| EvalError::Unsupported)
    }

    /// Ask for the system print dialog. Success means the request was accepted.
    /// # Errors
    /// Returns an evaluation error if printing is unavailable.
    pub async fn print(&self) -> Result<(), EvalError> {
        const PRINT: &str = r"(() => {
            if (typeof window.print !== 'function') return false;
            window.print();
            return true;
        })()";
        let support = self.renderer().print_support();
        if support == Support::Unsupported {
            return Err(EvalError::Unsupported);
        }
        if support == Support::Native {
            self.command(&serde_json::json!({"operation":"print"}))
                .await?;
        } else if self.eval(PRINT).await? != "true" {
            return Err(EvalError::Unsupported);
        }
        Ok(())
    }

    /// Render this document to PDF in memory without opening a dialog or writing a file.
    /// # Errors
    /// Returns [`EvalError::Unsupported`] where the engine has no PDF export.
    pub async fn pdf(&self) -> Result<Vec<u8>, EvalError> {
        if self.renderer().pdf_support() != Support::Native {
            return Err(EvalError::Unsupported);
        }
        let reply = self
            .command(&serde_json::json!({"operation":"pdf"}))
            .await?;
        serde_json::from_str::<String>(&reply)
            .ok()
            .and_then(|s| super::decode_engine_bytes(&s))
            .filter(|bytes| bytes.starts_with(b"%PDF-"))
            .ok_or_else(|| EvalError::Engine("Invalid PDF response".into()))
    }
}

#[derive(Clone)]
pub(super) struct Media {
    handle: JsHandle,
    observer: Observer,
    suspended: Rc<Cell<bool>>,
}
impl Media {
    pub(super) fn new(handle: JsHandle, observer: Observer, value: bool) -> Self {
        Self {
            handle,
            observer,
            suspended: Rc::new(Cell::new(value)),
        }
    }
    pub(super) fn loaded(&self) {
        if self.suspended.get() {
            self.set(true);
        }
    }
    pub(super) fn set(&self, value: bool) {
        self.suspended.set(value);
        let controller = self.clone();
        day_core::task(async move {
            if controller.suspended.get() == value
                && controller.handle.set_media(value).await.is_ok()
                && controller.suspended.get() == value
            {
                controller
                    .observer
                    .emit(NavigationKind::MediaSuspended(value));
            }
        });
    }
}

/// Latest document and resource timing observations from the browser.
/// URLs can contain private data. The application decides what to retain.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct PageDiagnostics {
    pub url: String,
    /// HTTP status when exposed by the engine.
    pub status: Option<u16>,
    pub redirects: Option<u32>,
    pub load_ms: Option<f64>,
    pub resources: Vec<ResourceTiming>,
    /// Media elements in the top document, excluding isolated frames.
    pub media: u32,
    pub playing: u32,
}

/// A single resource in the browser's performance timeline.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct ResourceTiming {
    pub url: String,
    pub initiator: String,
    pub duration_ms: f64,
    pub status: Option<u16>,
    /// Some engines report zero for cache hits and for redacted cross-origin responses.
    pub transfer_bytes: Option<u64>,
}

impl JsHandle {
    /// Request performance and media diagnostics on demand. No polling or logging.
    /// Details omitted by the browser remain absent, including cross-origin HTTP statuses.
    ///
    /// # Errors
    /// Returns an evaluation error for inaccessible documents or disabled scripting.
    pub async fn diagnostics(&self) -> Result<PageDiagnostics, EvalError> {
        let data = self
            .eval(
                r"(() => {
            const nav = performance.getEntriesByType('navigation')[0];
            const media = [...document.querySelectorAll('audio,video')];
            return {
                url: location.href, status: nav?.responseStatus || null,
                redirects: nav?.redirectCount ?? null, load_ms: nav?.loadEventEnd || null,
                resources: performance.getEntriesByType('resource').map(r=>({
                    url:r.name, initiator:r.initiatorType, duration_ms:r.duration,
                    status:r.responseStatus || null, transfer_bytes:r.transferSize ?? null
                })),
                media: media.length, playing: media.filter(m=>!m.paused && !m.ended).length
            };
        })()",
            )
            .await?;
        serde_json::from_str(&data)
            .map_err(|_| EvalError::Engine("Invalid performance report".into()))
    }
}
