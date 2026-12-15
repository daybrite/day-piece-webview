// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
//! Synthetic surface engine for document replacement and provider lifetimes.
use day_core::RNode;
use day_piece_webview::{NavigationKind, WebPatch, WebRenderer, renderer, web_view_html_shared};
use day_pieces::Decorate;
use day_reactive::Signal;
use day_spec::Support;
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
};

thread_local! {
    static PAGES: RefCell<Vec<(u64, String)>> = const {RefCell::new(Vec::new())};
    static LAST_NODE: Cell<Option<RNode>> = const { Cell::new(None) };
    static RELEASES: Cell<usize> = const {Cell::new(0)};
}
fn record(node: RNode, provider: u64, url: String) {
    PAGES.with(|pages| pages.borrow_mut().push((provider, url)));
    LAST_NODE.with(|v| v.set(Some(node)));
}
fn finish() {
    let node = LAST_NODE.with(Cell::get).unwrap();
    let url = PAGES.with(|pages| pages.borrow().last().unwrap().1.clone());
    day_core::enqueue_event(day_core::rnode_to_id(node), renderer::load_event(url));
}
static HOST: renderer::surface::Host = renderer::surface::Host {
    capabilities: renderer::Capabilities {
        private_browsing: Support::Unsupported,
        profiles: Support::Unsupported,
        clear_data: Support::Unsupported,
    },
    attach: |_, node, props| {
        assert!(props.html.is_none());
        assert!(props.resource_site);
        record(
            node,
            props.resources.as_ref().unwrap().id(),
            props.url.clone(),
        );
    },
    update: |node, patch| {
        if let WebPatch::Load(address) = patch {
            let provider = PAGES.with(|pages| pages.borrow().last().unwrap().0);
            record(node, provider, address.clone());
        }
    },
    release: |_| RELEASES.with(|count| count.set(count.get() + 1)),
};

fn check(replace: bool) {
    PAGES.with(|pages| pages.borrow_mut().clear());
    RELEASES.with(|count| count.set(0));
    let (mock, _probe) = day_mock::MockToolkit::new();
    let text = Signal::new(Arc::<str>::from("<p>first</p>"));
    let completed = Signal::new(0);
    let base = "https://reader.example/books/";
    day_core::launch_with(mock, day_spec::WindowOptions::default(), move || {
        renderer::surface::register(WebRenderer::Servo, &HOST).unwrap();
        let view = web_view_html_shared(text, base)
            .unwrap()
            .renderer(WebRenderer::Servo)
            .unwrap()
            .allowed_frame_origins(["https://media.example"])
            .unwrap()
            .on_navigation(move |event| {
                if event.kind == NavigationKind::Finished {
                    assert_eq!(event.url, base);
                    completed.set(event.document_id);
                }
            });
        if replace {
            view.reader_documents().any()
        } else {
            view.reactive_html(true).any()
        }
    });
    finish();
    day_core::pump_events();
    assert_eq!(completed.get_untracked(), 1);
    let (provider, url) = PAGES.with(|pages| pages.borrow()[0].clone());
    let first = renderer::resource_response(provider, &url, "GET", "");
    let body = std::str::from_utf8(&first.body).unwrap();
    assert!(body.contains("<p>first</p>"));
    assert!(body.contains(r#"<base href="https://reader.example/books/">"#));
    assert!(body.contains("frame-src https://media.example"));
    text.set("<p>first</p>".into());
    day_reactive::flush_sync();
    assert_eq!(PAGES.with(|pages| pages.borrow().len()), 1);
    text.set("<p>second</p>".into());
    day_reactive::flush_sync();
    finish();
    day_core::pump_events();
    assert_eq!(completed.get_untracked(), 2);
    let (next, address) = PAGES.with(|pages| {
        assert_eq!(pages.borrow().len(), 2);
        pages.borrow()[1].clone()
    });
    assert_eq!(provider != next, replace);
    assert_eq!(RELEASES.with(Cell::get), usize::from(replace));
    assert_eq!(
        renderer::resource_response(provider, &url, "GET", "").status,
        410
    );
    let second = renderer::resource_response(next, &address, "GET", "");
    assert!(
        std::str::from_utf8(&second.body)
            .unwrap()
            .ends_with("<p>second</p>")
    );
    day_core::uninstall_tree();
}
#[test]
fn reactive_updates_reuse_the_engine() {
    check(false);
}
#[test]
fn reader_replaces_the_engine_and_discards_history() {
    check(true);
}
