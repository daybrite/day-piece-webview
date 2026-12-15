// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
//! Per-view navigation observations. The clock is shared with Day's frame scheduler.
use crate::{BlockedLoad, LoadError, PageState, RendererGone};
use std::{cell::RefCell, rc::Rc};

/// An observation on the UI thread. Times are monotonic seconds, including on the web.
#[derive(Clone, Debug, PartialEq)]
pub struct NavigationEvent {
    /// Unique within this view. A reload retains the generated document's identity.
    pub document_id: u64,
    pub url: String,
    pub started_at: f64,
    pub elapsed: f64,
    pub kind: NavigationKind,
}

/// Only events observed by the renderer are emitted.
#[derive(Clone, Debug, PartialEq)]
pub enum NavigationKind {
    Started,
    /// The engine changed its reported address during a load, e.g. a redirect.
    LocationChanged,
    Finished,
    Failed(LoadError),
    RendererGone(RendererGone),
    Blocked(Vec<BlockedLoad>),
    MediaSuspended(bool),
}

pub(super) type Handler = Rc<dyn Fn(&NavigationEvent)>;

#[derive(Default)]
struct State {
    id: u64,
    url: String,
    started: f64,
    loading: bool,
    local: bool,
}
#[derive(Clone, Default)]
pub(super) struct Observer {
    callback: Option<Handler>,
    state: Rc<RefCell<State>>,
}
impl Observer {
    pub(super) fn enabled(&self) -> bool {
        self.callback.is_some()
    }
    pub(super) fn new(callback: Option<Handler>) -> Self {
        Self {
            callback,
            ..Self::default()
        }
    }

    pub(super) fn emit(&self, kind: NavigationKind) {
        let Some(callback) = &self.callback else {
            return;
        };
        let event = {
            let state = self.state.borrow();
            NavigationEvent {
                document_id: state.id,
                url: state.url.clone(),
                started_at: state.started,
                elapsed: (day_core::frame::now_secs() - state.started).max(0.0),
                kind,
            }
        };
        day_reactive::untrack(|| callback(&event));
    }

    pub(super) fn start(&self, url: &str, local: bool) -> u64 {
        if self.callback.is_none() {
            return 0;
        }
        let id = {
            let mut state = self.state.borrow_mut();
            state.id += 1;
            state.started = day_core::frame::now_secs();
            state.loading = true;
            state.local = local;
            url.clone_into(&mut state.url);
            state.id
        };
        self.emit(NavigationKind::Started);
        id
    }

    pub(super) fn reload(&self) {
        if self.callback.is_none() {
            return;
        }
        {
            let mut state = self.state.borrow_mut();
            state.started = day_core::frame::now_secs();
            state.loading = true;
        }
        self.emit(NavigationKind::Started);
    }

    pub(super) fn progress(&self, page: &PageState) {
        if self.callback.is_none() || !page.loading || page.url.is_empty() {
            return;
        }
        let current = self.state.borrow();
        if current.local {
            let restart = !current.loading && document_id(&page.url) == Some(current.id);
            drop(current);
            if restart {
                self.reload();
            }
            return;
        }
        let start = !current.loading;
        let changed = current.url != page.url;
        drop(current);
        if start {
            self.start(&page.url, false);
        } else if changed {
            self.state.borrow_mut().url.clone_from(&page.url);
            self.emit(NavigationKind::LocationChanged);
        }
    }

    /// Ignore completions from a previous article. Never label an untagged URL as
    /// the latest generated page just because its callback arrived last.
    pub(super) fn finish(&self, url: &str) -> Option<String> {
        if self.callback.is_none() {
            return Some(url.to_owned());
        }
        let display = {
            let mut state = self.state.borrow_mut();
            if state.local {
                if document_id(url) != Some(state.id) {
                    return None;
                }
            } else {
                url.clone_into(&mut state.url);
            }
            state.loading = false;
            state.url.clone()
        };
        self.emit(NavigationKind::Finished);
        Some(display)
    }

    pub(super) fn failed(&self, error: &LoadError) {
        {
            let mut state = self.state.borrow_mut();
            if state.local && document_id(&error.url) != Some(state.id) {
                return;
            }
            state.loading = false;
        }
        self.emit(NavigationKind::Failed(error.clone()));
    }
}

pub(super) fn tagged(url: &str, id: u64) -> String {
    if id == 0 {
        return url.to_owned();
    }
    let (address, hash) = url.split_at(url.find('#').unwrap_or(url.len()));
    let join = if address.contains('?') { '&' } else { '?' };
    format!("{address}{join}day-document-id={id}{hash}")
}
fn document_id(url: &str) -> Option<u64> {
    let (_, query) = url.split_once('?')?;
    query
        .split('#')
        .next()?
        .rsplit('&')
        .next()?
        .strip_prefix("day-document-id=")?
        .parse()
        .ok()
}

#[derive(Clone, Default)]
pub(super) struct MessagePolicy {
    pub frames: crate::Frames,
    pub origins: Option<Vec<String>>,
}
impl MessagePolicy {
    pub fn accepts(&self, message: &crate::ScriptMessage) -> bool {
        if self.frames == crate::Frames::Main && !message.main_frame {
            return false;
        }
        self.origins.as_ref().is_none_or(|origins| {
            let Ok(origin) = url::Url::parse(&message.origin) else {
                return false;
            };
            matches!(origin.scheme(), "http" | "https")
                && origins.contains(&origin.origin().ascii_serialization())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_late_completion_cannot_finish_the_next_article() {
        let observed = Rc::new(RefCell::new(Vec::new()));
        let sink = observed.clone();
        let observer = Observer::new(Some(Rc::new(move |e| sink.borrow_mut().push(e.clone()))));
        let url = "https://reader.example/?q=1#anchor";
        let first = tagged(url, observer.start(url, true));
        let second = tagged(url, observer.start(url, true));
        assert!(observer.finish(&first).is_none());
        assert!(observer.finish("about:blank").is_none());
        assert_eq!(observer.finish(&second).as_deref(), Some(url));
        assert_eq!(observed.borrow().len(), 3);
        assert_eq!(observed.borrow()[2].document_id, 2);
    }

    #[test]
    fn restricted_messages_require_verified_frame_and_origin() {
        let mut message = crate::ScriptMessage {
            name: "sample".into(),
            payload: String::new(),
            origin: "https://app.example:443/path".into(),
            main_frame: true,
        };
        let policy = MessagePolicy {
            frames: crate::Frames::Main,
            origins: Some(vec!["https://app.example".into()]),
        };
        assert!(policy.accepts(&message));
        message.main_frame = false;
        assert!(!policy.accepts(&message));
        message.main_frame = true;
        for spoof in [
            "",
            "null",
            "https://app.example.evil",
            "https://app.example:80",
            "blob:https://app.example/id",
            "http://app.example",
        ] {
            spoof.clone_into(&mut message.origin);
            assert!(!policy.accepts(&message));
            assert!(MessagePolicy::default().accepts(&message));
        }
    }
}
