// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0

// ---------------------------------------------------------------------------
// Web (web-dom): an `<iframe>`.
//
// The one backend with no browser engine to embed, because the host page already is one. An iframe
// displays a URL faithfully; everything beyond that is governed by the same-origin policy, which
// forbids a parent document from reading or driving a cross-origin child. Three consequences, all
// documented in docs/webview.md:
//
// - **Session history is unreachable.** `contentWindow.history.back()` throws `SecurityError` on a
//   cross-origin frame, so `Back` and `Forward` are no-ops. Driving the top-level history instead
//   would be worse than doing nothing: day's web router owns that stack (`pushState` on hash
//   routes), so a "back" press would navigate the app off the page hosting the frame.
// - **A load cannot be cancelled.** `contentWindow.stop()` is blocked for the same reason.
// - **Navigation does not report back.** Reading `contentWindow.location.href` throws, so the URL
//   binding is one-way here: `.go()` loads the field's value, but the field does not follow the
//   user's clicks inside the frame. `Reload` therefore re-loads the last URL day itself set, not
//   wherever the frame has since navigated to.
//
// Same-origin content has none of these limits, but a piece cannot know the origin before loading
// and the failure is silent when it guesses wrong, so this arm reports `Support::Emulated` and
// behaves identically either way rather than working only sometimes. An app gates its history
// controls on `day_piece_webview::support()`.
//
// A cross-origin frame that refuses embedding (`X-Frame-Options`, CSP `frame-ancestors`) renders
// blank, and the parent cannot detect it; the load event fires either way. That is the browser's
// policy, not day's, and no arm of this piece can report it.
// ---------------------------------------------------------------------------

use super::*;
use day_spec::{NodeId, Proposal, Size};
use day_toolkit_dom::{Dom, DomHandle};
use std::cell::RefCell;
use std::collections::HashMap;

day_core::tls_group! {
    /// The last URL day assigned per frame, so `Reload` has something to re-assign. day-toolkit-dom is
    /// write-only (`set_attr` with no getter) and `WebPatch::Reload` carries no URL, so without
    /// this the command would have nothing to act on. Keyed by the shim element id; web-dom is
    /// single-threaded and handles are never reused, so a plain map is enough.
    static LAST_SRC: RefCell<HashMap<DomHandle, String>> = RefCell::new(HashMap::new());

}

/// Point the frame at `url` and remember it for `Reload`. Assigning `src` navigates, and assigning
/// the value it already holds re-navigates, which is what lets one helper serve both commands.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "called from the renderer callbacks, which hold the handle by reference"
)]
fn load(h: &DomHandle, url: &str) {
    super::browser::navigate(h.0 as i32, url);
    LAST_SRC.with(|m| m.borrow_mut().insert(*h, url.to_string()));
}

#[expect(
    clippy::float_cmp,
    reason = "a zoom of exactly 1 is the default that needs no call"
)]
fn make(backend: &mut Dom, p: &WebProps, _id: NodeId) -> DomHandle {
    if p.profile.private {
        return backend.element("div");
    }
    let h = backend.element("iframe");
    // A DOM load report re-enters Day synchronously. Install the site boundary
    // and wake port first so the initial exchange sees the new document.
    if p.resources.is_none() && !p.inline_root.is_empty() {
        if p.content.messages.iter().any(|name|name==channel::NAME) {
            backend.set_attr(&h, "data-day-channel", "true");
        }
        super::browser::attach(h.0 as i32, &format!("assets/data/{}/", p.inline_root));
    }
    super::browser::observe_load(h.0 as i32);
    if !p.context_menu.is_empty() {
        super::browser::menu(h.0 as i32, &p.context_menu, p.tabs.as_ref());
    }
    if let Some(labels) = &p.tabs {
        super::browser::tabs(h.0 as i32, labels);
    }
    backend.set_attr(&h, "allow", "autoplay; fullscreen; gamepad");
    backend.set_attr(&h, "allowfullscreen", "");
    // Settings before the first page: a sandbox only governs loads made after it is set.
    if !p.settings.javascript {
        super::browser::scripts(h.0 as i32, false);
    }
    if p.settings.zoom != 1.0 {
        super::browser::zoom(h.0 as i32, p.settings.zoom);
    }
    if let Some(provider) = &p.resources {
        super::browser::resources(h.0 as i32, &provider.base_url(), &p.url, p.resource_site);
        LAST_SRC.with(|m| m.borrow_mut().insert(h, p.url.clone()));
    } else if !p.inline_root.is_empty() {
        // Inline mode (docs/webview.md): the bundled site deploys under `assets/data/` beside
        // the host page (web.rs), so a relative src is same-origin and the browser resolves
        // the site's internal references natively. The crate's browser bridge arms its
        // same-origin click hook before the first load: links leaving the site are cancelled
        // in-frame and reported (num -1), and the front-end runs the app's LinkPolicy.
        let base = format!("assets/data/{}/", p.inline_root);
        // Preserve the declared AssetDir boundary, including a start page in a nested folder.
        // app_assets explicitly allows the document to address the app's entire data tree.
        backend.set_attr(
            &h,
            "data-day-site-root",
            if p.inline_assets {
                "assets/data/"
            } else {
                &base
            },
        );

        load(&h, &format!("{base}{}", p.inline_start));
    } else if !p.url.is_empty() {
        load(&h, &p.url);
    }
    // No `sandbox` attribute unless page scripts are off: present-but-empty is deny-everything,
    // which breaks scripts, forms and same-origin reads on nearly every site. Absent is the
    // permissive default we want; `scripts_browser` grants all of it but scripts.
    // The inline style fills the frame day's layout assigns, the growing-leaf contract the native
    // arms honor by sizing their native view to the same rect.
    // A frame is transparent wherever its page is, with one exception: when the frame's color
    // scheme differs from the page's, the browser paints an opaque canvas under it so light text
    // cannot land on a light parent. A page that declares no scheme is `normal`, so a
    // transparent frame declares the same, whatever the host page chose.
    let style = if p.transparent {
        "width:100%;height:100%;border:0;background:transparent;color-scheme:normal"
    } else {
        "width:100%;height:100%;border:0"
    };
    backend.set_attr(&h, "style", style);
    if p.transparent {
        // The legacy spelling some engines still read.
        backend.set_attr(&h, "allowtransparency", "true");
    }
    h
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the renderer table fixes this signature"
)]
#[expect(
    clippy::match_same_arms,
    reason = "the arms carry separate comments on why each patch does nothing here"
)]
fn update(_backend: &mut Dom, h: &DomHandle, patch: &WebPatch) {
    match patch {
        WebPatch::LoadHtml(_) => {}
        WebPatch::Load(url) => load(h, url),
        WebPatch::ForceReload => {} // No iframe API can guarantee a server reload.
        // No retained frames: a fresh one reports as its first load proceeds.
        WebPatch::ReportState => {}
        WebPatch::Reload => {
            // Re-assign whatever we last set. Nothing to do before the first load.
            if let Some(url) = LAST_SRC.with(|m| m.borrow().get(h).cloned()) {
                super::browser::navigate(h.0 as i32, &url);
            }
        }
        // Unreachable across origins (see the header). Faking them through the top-level history
        // would drive day's router rather than the frame, so they stay no-ops and the app disables
        // the controls via `support()`.
        WebPatch::Back | WebPatch::Forward | WebPatch::Stop => {}
        // Same-origin frames can evaluate; the browser bridge reports cross-origin access as an error.
        WebPatch::Eval { req, script } => super::browser::eval(h.0 as i32, *req as f64, script),
        WebPatch::Zoom(zoom) => super::browser::zoom(h.0 as i32, *zoom),
        // A frame cannot change what the host browser tells sites about itself.
        WebPatch::DesktopMode(_) => {}
        // An iframe offers no request hook, no rule lists and no script injection into another
        // origin's document (docs/webview.md), so the content patches change nothing here.
        WebPatch::ContentRules(_)
        | WebPatch::ScriptReply { .. }
        | WebPatch::MediaDecision { .. }
        | WebPatch::PromptAnswer { .. } => {}
        // The sandbox applies from the next load: load the last URL again under it.
        WebPatch::JavaScript(enabled) => {
            super::browser::scripts(h.0 as i32, *enabled);
            if let Some(url) = LAST_SRC.with(|m| m.borrow().get(h).cloned()) {
                super::browser::navigate(h.0 as i32, &url);
            }
        }
    }
}

/// A growing leaf: take whatever the layout proposes, with a modest default when it proposes
/// nothing, the same posture as the native arms, which report their web view's intrinsic size.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the renderer table fixes this signature"
)]
fn measure(_backend: &mut Dom, _h: &DomHandle, p: Proposal) -> Size {
    Size::new(p.width.unwrap_or(320.0), p.height.unwrap_or(240.0))
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the renderer table fixes this signature"
)]
fn release(_backend: &mut Dom, h: &DomHandle) {
    LAST_SRC.with(|m| m.borrow_mut().remove(h));
}

// Defines `register()`, which `web_view()` calls: web-dom's registry is populated at runtime,
// unlike the link-time `renderer!` the native arms use (wasm has no `linkme` slice).
day_spec::dom_renderer!(day_toolkit_dom::register_renderer, Dom,
    kind: KIND, props: WebProps, patch: WebPatch,
    make: make, update: update, measure: measure, release: release);
