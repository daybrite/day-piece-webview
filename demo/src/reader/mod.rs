// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
//! Per-tab reader and page inspector. Only trusted demo documents get a message
//! bridge, injected content, or access to the cookie example.
#![allow(
    clippy::large_types_passed_by_value,
    reason = "Copy bundles of per-tab signal handles"
)]
mod article;
mod controls;
use super::{Browser, Source, renderer_profile, res};
use day::prelude::*;
use day_piece_webview::{
    ContentRuleList, Frames, InjectAt, LinkPolicy, NavigationEvent, NavigationKind,
    PageDiagnostics, ScrollState, UserScript, WebMenuItem, WebMenuTarget, WebRenderer, WebView,
    present_dialog, web_view_html, web_view_html_shared,
};

pub(super) const ROUTE: &str = "day://reader";
const ORIGIN: &str = "https://dev.daybrite.webviewdemo/";
const PAPER_STYLE: &str = "body{background:#fbf1da!important;--ink:#44341f!important;--accent:#923915!important;--soft:#f2e2bc!important;color-scheme:light!important}";
const HIDE_NOTICE: &str = r#"[{"trigger":{"url-filter":".*"},"action":{"type":"css-display-none","selector":".notice"}}]"#;
const MARK_INJECTION: &str = "document.getElementById('injected')?.removeAttribute('hidden')";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Panel {
    Article,
    Find,
    Playback,
    Page,
    Rules,
    Cookies,
    Activity,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Mode {
    Live,
    Fresh,
    Manual,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Messages {
    Main,
    SameOrigin,
    None,
}

#[derive(Clone, Copy)]
pub(super) struct Lab {
    browser: Browser,
    tab: u64,
    pub(super) panel: Signal<Option<Panel>>,
    mode: Signal<Mode>,
    index: Signal<usize>,
    video: Signal<String>,
    input: Signal<String>,
    allow: Signal<bool>,
    messages: Signal<Messages>,
    warm: Signal<bool>,
    hide: Signal<bool>,
    scripts: Signal<bool>,
    desktop: Signal<bool>,
    zoom: Signal<i64>,
    hold: Signal<bool>,
    query: Signal<String>,
    scroll: Signal<ScrollState>,
    result: Signal<String>,
    events: Signal<Vec<String>>,
    report: Signal<String>,
    doc: Signal<String>,
    revision: Signal<u64>,
}

impl Lab {
    pub(super) fn new(browser: Browser, tab: u64) -> Self {
        let reader = browser.source.get_untracked() == Source::Reader;
        Self {
            browser,
            tab,
            panel: Signal::new(reader.then_some(Panel::Article)),
            mode: Signal::new(Mode::Live),
            index: Signal::new(0),
            video: Signal::new(String::new()),
            input: Signal::new(String::new()),
            allow: Signal::new(true),
            messages: Signal::new(Messages::Main),
            warm: Signal::new(false),
            hide: Signal::new(false),
            scripts: Signal::new(true),
            desktop: Signal::new(false),
            zoom: Signal::new(100),
            hold: Signal::new(false),
            query: Signal::new(res::str::reader_search_term().format()),
            scroll: Signal::new(ScrollState::default()),
            result: Signal::new(String::new()),
            events: Signal::new(vec![]),
            report: Signal::new(String::new()),
            doc: Signal::new(String::new()),
            revision: Signal::new(0),
        }
    }

    pub(super) fn reset(self) {
        self.events.set(vec![]);
        self.video.set(String::new());
        self.input.set(String::new());
        self.result.set(String::new());
        self.report.set(String::new());
        self.doc.set(String::new());
        self.hold.set(false);
        self.index.set(0);
        self.mode.set(Mode::Live);
    }

    fn next(self) {
        self.video.set(String::new());
        self.index.update(|i| *i = (*i + 1) % 3);
        if self.mode.get_untracked() == Mode::Manual {
            self.result
                .set(res::str::reader_queued(article::title(self.index.get_untracked())).format());
        }
    }

    fn log(self, text: String) {
        self.events.update(|e| {
            e.insert(0, text);
            e.truncate(30);
        });
    }

    fn event(self, event: &NavigationEvent) {
        let id = event.document_id as i64;
        let duration = (event.elapsed * 1000.).round() as i64;
        let kind = match &event.kind {
            NavigationKind::Started => {
                self.revision.update(|r| *r = r.wrapping_add(1));
                self.report.set(String::new());
                self.result.set(String::new());
                self.doc.set(res::str::reader_loading(id).format());
                res::str::reader_started()
            }
            NavigationKind::Finished => {
                self.doc
                    .set(res::str::reader_active(res::str::ReaderActive { duration, id }).format());
                res::str::reader_finished()
            }
            NavigationKind::LocationChanged => res::str::reader_moved(),
            NavigationKind::Failed(err) => {
                self.doc.set(res::str::reader_error(err.code).format());
                res::str::reader_error(err.code)
            }
            NavigationKind::RendererGone(_) => res::str::reader_gone(),
            NavigationKind::Blocked(loads) => res::str::reader_blocked(loads.len() as i64),
            NavigationKind::MediaSuspended(true) => res::str::reader_suspended(),
            NavigationKind::MediaSuspended(false) => res::str::reader_resumed(),
        };
        self.log(
            res::str::reader_log(res::str::ReaderLog {
                id,
                duration,
                kind: kind.format(),
            })
            .format(),
        );
    }

    pub(super) fn observe(self, view: WebView) -> WebView {
        view.zoom(move || self.zoom.get() as f64 / 100.)
            .desktop_mode(self.desktop)
            .javascript(self.scripts)
            .media_suspended(self.hold)
            .scroll_state(self.scroll)
            .on_navigation(move |event| self.event(event))
            .web_context_menu(
                [WebMenuItem::new(
                    "inspect",
                    res::str::reader_context().format(),
                    WebMenuTarget::Link,
                )],
                move |action| {
                    self.panel.set(Some(Panel::Activity));
                    self.result.set(action.url.clone());
                },
            )
    }

    fn download(
        self,
        request: &day_piece_webview::DownloadRequest,
        responder: day_piece_webview::DownloadResponder,
    ) {
        use day_piece_webview::DownloadEvent;
        if !request.url.starts_with(&format!("blob:{ORIGIN}")) {
            responder.cancel();
            return;
        }
        day::task(async move {
            if !confirm(res::str::reader_download_confirm()).await {
                responder.cancel();
                return;
            }
            responder.save_to_downloads("field-notes.wav", move |event| {
                if self.revision.try_get().is_none() {
                    return;
                }
                let message = match event {
                    DownloadEvent::Progress { received, .. } => {
                        res::str::reader_size(*received as i64)
                    }
                    DownloadEvent::Finished { .. } => res::str::reader_download_done(),
                    DownloadEvent::Failed(_) => res::str::reader_download_failed(),
                }
                .format();
                if event.is_terminal() {
                    self.log(message.clone());
                }
                self.result.set(message);
            });
        });
    }

    pub(super) fn reader(self, private: bool, renderer: WebRenderer) -> AnyPiece {
        if renderer.html_support() == Support::Unsupported {
            return label(res::str::reader_unsupported()).any();
        }
        let source = day::reactive::Memo::new(move || {
            article::document(
                self.index.get(),
                &self.video.get(),
                self.allow.get(),
                renderer == WebRenderer::WebView
                    && day_piece_webview::download_support() == Support::Native,
            )
        });
        // The content rules and sender policy are installed when the engine is created.
        // Changing an article alone never changes this key.
        let settings = move || {
            Some((
                self.mode.get(),
                self.messages.get(),
                self.allow.get(),
                self.warm.get(),
                self.hide.get(),
            ))
        };
        keyed(settings, move |settings| {
            let (mode, messages, allow, warm, hide) = *settings;
            let view = match mode {
                Mode::Manual => web_view_html(move || source.get().to_string(), ORIGIN),
                Mode::Live | Mode::Fresh => web_view_html_shared(move || source.get(), ORIGIN),
            };
            let frames = if messages == Messages::SameOrigin {
                Frames::All
            } else {
                Frames::Main
            };
            let configured = view
                .and_then(|v| v.allowed_frame_origins(allow.then_some(article::PLAYER)))
                .and_then(|v| {
                    v.script_message_origins((messages != Messages::None).then_some(ORIGIN))
                });
            let Some(mut view) = configured.ok().and_then(|v| v.renderer(renderer).ok()) else {
                return label(res::str::reader_unsupported()).any();
            };
            if warm {
                view = view.user_style(PAPER_STYLE);
            }
            if hide {
                view = view
                    .content_rules(vec![ContentRuleList::new(
                        "dev.daybrite.webviewdemo.notice",
                        "1",
                        HIDE_NOTICE,
                    )])
                    .on_content_rules_error(move |_| {
                        self.result.set(res::str::reader_rule_error().format());
                    });
            }
            let b = self.browser;
            let view = self
                .observe(view)
                .profile(renderer_profile(renderer, private))
                .js(b.js)
                .page_state(b.page)
                .back(b.back)
                .forward(b.forward)
                .stop(b.stop)
                .reload(b.reload)
                .force_reload(b.force_reload)
                .user_script(
                    UserScript::new(MARK_INJECTION)
                        .at(InjectAt::DocumentEnd)
                        .frames(Frames::Main),
                )
                .script_message_frames(frames)
                .on_script_message("fieldNote", move |message| {
                    if !matches!(message.payload.as_str(), "main" | "child") {
                        return None;
                    }
                    let sender = if message.main_frame {
                        res::str::reader_top()
                    } else {
                        res::str::reader_child()
                    };
                    let text = res::str::reader_message(sender.format()).format();
                    self.result.set(text.clone());
                    self.log(text);
                    Some(res::str::reader_accepted().format())
                })
                .on_download(move |request, responder| self.download(&request, responder))
                .on_dialog(move |request, responder| {
                    self.log(res::str::reader_dialog().format());
                    present_dialog(request, responder);
                })
                .on_external_link(move |url| {
                    if url == "webviewdemo://next" {
                        self.next();
                    } else if url == article::SOURCE {
                        // Never turn a superseded local document URL into a network request.
                        b.address.set(url.to_owned());
                        b.navigate();
                    }
                    LinkPolicy::Ignore
                });
            let id = tab_widget_id!(self.tab, webview, webview_tab);
            match mode {
                Mode::Fresh => view.reader_documents().id(id).any(),
                Mode::Live => view.reactive_html(true).id(id).any(),
                Mode::Manual => view.go(b.go).id(id).any(),
            }
        })
        .grow(Dimension::Both)
        .any()
    }
}

fn timing(report: &PageDiagnostics) -> String {
    let unknown = || res::str::reader_unknown().format();
    let load = res::str::reader_load(res::str::ReaderLoad {
        duration: report.load_ms.map_or_else(unknown, |n| {
            res::str::reader_time(n.round() as i64).format()
        }),
        status: report.status.map_or_else(unknown, |n| n.to_string()),
        redirects: report.redirects.map_or_else(unknown, |n| n.to_string()),
    })
    .format();
    let counts = res::str::reader_counts(res::str::ReaderCounts {
        resources: report.resources.len() as i64,
        media: i64::from(report.media),
        playing: i64::from(report.playing),
    })
    .format();
    let mut lines = vec![load, counts];
    for r in report.resources.iter().take(12) {
        // Don't display data URLs, credentials, query strings or fragments in the log.
        let name = url::Url::parse(&r.url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_else(|| r.initiator.clone());
        lines.push(
            res::str::reader_resource(res::str::ReaderResource {
                name,
                duration: r.duration_ms.round() as i64,
                size: r
                    .transfer_bytes
                    .map_or_else(unknown, |n| res::str::reader_size(n as i64).format()),
            })
            .format(),
        );
    }
    lines.join("\n")
}
