// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
//! Runtime inspection. Keep toolkit capabilities separate from document probes.
use super::*;
use day_spec::Support::{self, Emulated, Native, Unsupported};

/// Source information supplied by the engine for the legacy script-message callback.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MessageSource {
    #[default]
    Unavailable,
    Unverified,
    MainFrameAndOrigin,
}

/// Wakeup mechanism used by a connected application channel. Payloads are always
/// read through a guarded evaluation in the top document of the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelTransport {
    ScriptMessage,
    BrowserMessagePort,
}

/// Availability in the active view. Document probes are a snapshot, never an authorization
/// decision. A successful blob worker probe does not imply permission for arbitrary worker URLs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebCapabilities {
    pub renderer: WebRenderer,
    pub inline: Support,
    pub force_reload: Support,
    pub blocked_reports: Support,
    /// Whether the provider can return a range with the corresponding response status.
    pub resource_ranges: Support,
    pub evaluation: Support,
    pub script_messages: Support,
    pub message_source: MessageSource,
    pub document_start: Support,
    /// True when the view accepted a channel binding, even before it connects.
    pub channel_configured: bool,
    /// True for a live document with a registered application command model.
    pub menu_configured: bool,
    pub transport: Option<ChannelTransport>,
    pub channel: Support,
    pub generation: Option<u64>,
    pub binary: Support,
    pub streaming: Support,
    pub document_menu: Support,
    pub link_image_menu: Support,
    pub blob_workers: Support,
    pub wasm: Support,
    pub message_ports: Support,
    pub secure_context: bool,
    pub cross_origin_isolated: bool,
    /// The document's user agent. May be customized by the app.
    pub user_agent: String,
    pub file_chooser: Support,
    pub downloads: Support,
    pub named_profiles: Support,
    pub private_browsing: Support,
    pub clear_data: Support,
    pub renderer_gone: Support,
    pub automatic_recovery: Support,
    pub pdf: Support,
    pub print: Support,
    pub find: Support,
    pub media_suspension: Support,
    pub request_filter: Support,
    pub content_rules: Support,
    pub html: Support,
    pub zoom: Support,
    pub desktop_mode: Support,
    pub javascript: Support,
}

fn native(ok: bool) -> Support {
    if ok { Native } else { Unsupported }
}

fn source() -> MessageSource {
    if script_message_support() == Unsupported {
        return MessageSource::Unavailable;
    }
    #[cfg(all(feature = "material", target_os = "android"))]
    if android_impl::capability("supportsMessageListener") == Native {
        return MessageSource::MainFrameAndOrigin;
    }
    if cfg!(any(
        all(feature = "xaml", windows),
        all(
            any(feature = "appkit", feature = "gtk"),
            target_os = "macos"
        ),
        all(feature = "uikit", target_os = "ios")
    )) {
        MessageSource::MainFrameAndOrigin
    } else {
        MessageSource::Unverified
    }
}

impl WebRenderer {
    /// Query runtime toolkit availability without evaluating page code. Fields that require a
    /// document default to unsupported until [`JsHandle::capabilities`] verifies them.
    pub fn host_capabilities(self) -> WebCapabilities {
        if !self.available()
            || (self == Self::WebView && cfg!(all(feature = "qt", not(day_qt_webengine))))
        {
            return WebCapabilities {
                renderer: self,
                ..WebCapabilities::default()
            };
        }
        let mut c = WebCapabilities {
            renderer: self,
            named_profiles: self.profile_support(),
            private_browsing: self.private_browsing_support(),
            clear_data: self.clear_data_support(),
            link_image_menu: self.context_menu_support(),
            pdf: self.pdf_support(),
            print: self.print_support(),
            find: self.find_support(),
            media_suspension: self.media_suspension_support(),
            request_filter: self.request_filter_support(),
            html: self.html_support(),
            zoom: self.zoom_support(),
            desktop_mode: self.desktop_mode_support(),
            javascript: self.javascript_support(),
            ..WebCapabilities::default()
        };
        if self == Self::WebView {
            c.inline = inline_support();
            c.force_reload = force_reload_support();
            c.blocked_reports = blocked_report_support();
            c.resource_ranges = if cfg!(feature = "qt") || cfg!(target_arch = "wasm32") {
                Emulated
            } else {
                Native
            };
            c.file_chooser = file_chooser_support();
            c.downloads = download_support();
            c.document_start = user_script_support();
            c.script_messages = script_message_support();
            c.message_source = source();
            c.content_rules = content_rules_support();
            c.renderer_gone = native(cfg!(any(
                all(
                    target_os = "macos",
                    any(feature = "appkit", feature = "gtk")
                ),
                all(target_os = "ios", feature = "uikit")
            )));
            #[cfg(all(feature = "material", target_os = "android"))]
            {
                c.renderer_gone = android_impl::capability("supportsRendererGone");
            }
        }
        c
    }
}

#[derive(serde::Deserialize)]
struct Probe {
    channel: Option<u64>,
    worker: Option<bool>,
    wasm: bool,
    ports: bool,
    secure: bool,
    isolated: bool,
    agent: String,
}
const PROBE: &str = r"(() => {
    const key = Symbol.for('dev.daybrite.worker-probe');
    if (!(key in window)) {
        window[key] = null;
        let url, worker, timer;
        const finish = ok => {
            if (window[key] !== null) return;
            window[key] = ok; clearTimeout(timer);
            if (worker) worker.terminate();
            if (url) URL.revokeObjectURL(url);
        };
        try {
            url = URL.createObjectURL(new Blob(['postMessage(1)'], {type:'text/javascript'}));
            worker = new Worker(url);
            worker.onmessage = e => finish(e.data === 1);
            worker.onerror = e => {e.preventDefault();finish(false);};
            timer = setTimeout(() => finish(false),1500);
        } catch (e) {finish(false);}
    }
    let wasm=false,ports=false;
    try { new WebAssembly.Module(new Uint8Array([0,97,115,109,1,0,0,0])); wasm=true; } catch (e) {}
    try { const pair=new MessageChannel(); pair.port1.close(); pair.port2.close(); ports=true; } catch (e) {}
    return {channel:window.dayChannel && !window.dayChannel.closed ? window.dayChannel.generation : null,worker:window[key],wasm,ports,
        secure:!!window.isSecureContext,isolated:!!window.crossOriginIsolated,agent:navigator.userAgent};
})()";

impl JsHandle {
    /// Probe this live document. May briefly start an empty blob worker. Recheck after a load.
    /// # Errors
    /// Returns an evaluation failure for an inaccessible page, timeout or disposed view.
    pub async fn capabilities(&self) -> Result<WebCapabilities, EvalError> {
        use futures_util::future::{Either, select};
        let probe = async {
            loop {
                let raw = self.eval(PROBE).await?;
                let probe: Probe =
                    serde_json::from_str(&raw).map_err(|_| EvalError::Engine(raw))?;
                if let Some(worker) = probe.worker {
                    let mut c = self.renderer().host_capabilities();
                    #[cfg(all(feature = "xaml", windows))]
                    if c.renderer == WebRenderer::WebView {
                        let raw = self.data_request("capabilities", "", "").await?;
                        let flags: serde_json::Value =
                            serde_json::from_str(&raw).map_err(|_| EvalError::Engine(raw))?;
                        c.webview2(&flags);
                    }
                    c.evaluation = Native;
                    let binding =
                        day_reactive::untrack(|| self.channel_binding.try_get()).flatten();
                    c.channel_configured = binding.is_some();
                    c.blob_workers = native(worker);
                    c.wasm = native(probe.wasm);
                    c.message_ports = native(probe.ports);
                    c.secure_context = probe.secure;
                    c.cross_origin_isolated = probe.isolated;
                    c.user_agent = probe.agent;
                    if let Some(generation) = probe.channel
                        && day_reactive::untrack(|| self.channel_generation.try_get())
                            == Some(Some(generation))
                    {
                        c.menu_configured = binding == Some(true);
                        c.transport = Some(if cfg!(target_arch = "wasm32") {
                            ChannelTransport::BrowserMessagePort
                        } else {
                            ChannelTransport::ScriptMessage
                        });
                        c.channel = Emulated;
                        c.generation = Some(generation);
                        c.binary = Emulated;
                        c.streaming = Emulated;
                        c.document_menu = Emulated;
                    }
                    return Ok(c);
                }
                day_core::sleep(30).await;
            }
        };
        match select(std::pin::pin!(probe), std::pin::pin!(day_core::sleep(5000))).await {
            Either::Left((result, _)) => result,
            Either::Right(_) => Err(EvalError::Engine("ProbeTimeout".into())),
        }
    }
}

#[cfg(any(test, all(feature = "xaml", windows)))]
impl WebCapabilities {
    fn webview2(&mut self, flags: &serde_json::Value) {
        let has = |key: &str| native(flags[key].as_bool().unwrap_or(false));
        self.inline = has("inline");
        self.link_image_menu = has("menus");
        self.named_profiles = has("profiles");
        self.private_browsing = has("profiles");
        self.clear_data = has("clear");
        self.print = has("print");
        self.pdf = self.print;
        self.resource_ranges = has("resources");
        self.request_filter = self.resource_ranges;
        self.blocked_reports = self.request_filter;
        self.find = has("find");
        self.file_chooser = has("files");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn older_webview2_interfaces_are_independent_and_unknown_flags_fail_closed() {
        let mut c = WebCapabilities::default();
        c.webview2(&serde_json::json!({"inline":true,"menus":true,"print":false,"resources":false,"profiles":true,"files":"true"}));
        assert_eq!(
            (c.inline, c.link_image_menu, c.named_profiles),
            (Native, Native, Native)
        );
        assert_eq!(
            (c.find, c.clear_data, c.file_chooser),
            (Unsupported, Unsupported, Unsupported)
        );
        assert_eq!(
            (c.pdf, c.print, c.request_filter),
            (Unsupported, Unsupported, Unsupported)
        );
        c.webview2(&serde_json::json!({"resources":true,"find":true,"print":true}));
        assert_eq!(
            (c.pdf, c.print, c.request_filter, c.find),
            (Native, Native, Native, Native)
        );
        assert_eq!(
            (c.link_image_menu, c.file_chooser),
            (Unsupported, Unsupported)
        );
    }
}
