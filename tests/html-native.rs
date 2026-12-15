// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
//! Verify native HTML loading with a cross-origin frame, entirely on loopback.
//! The native toolkit needs its event loop on the process main thread.

fn main() {
    #[cfg(any(
        all(target_os = "macos", feature = "appkit"),
        all(target_os = "ios", feature = "uikit"),
        all(feature = "qt", day_qt_webengine),
        all(feature = "gtk", any(target_os = "linux", target_os = "macos"))
    ))]
    native::run();
}

#[cfg(any(
    all(target_os = "macos", feature = "appkit"),
    all(target_os = "ios", feature = "uikit"),
    all(feature = "qt", day_qt_webengine),
    all(feature = "gtk", any(target_os = "linux", target_os = "macos"))
))]
mod native {
    // This standalone test links directly, outside the generated Day app.
    #[cfg(target_os = "ios")]
    #[link(name = "WebKit", kind = "framework")]
    unsafe extern "C" {}

    use day_piece_webview::{JsHandle, LinkPolicy, NavigationKind, WebProfile, web_view_html};
    use day_reactive::{Signal, Trigger};
    #[cfg(all(target_os = "macos", feature = "appkit"))]
    use day_toolkit_appkit::AppKit as Toolkit;
    #[cfg(all(
        any(target_os = "linux", target_os = "macos"),
        not(feature = "appkit"),
        feature = "gtk",
        not(all(feature = "qt", day_qt_webengine))
    ))]
    use day_toolkit_gtk::Gtk as Toolkit;
    #[cfg(all(feature = "qt", day_qt_webengine, not(feature = "appkit")))]
    use day_toolkit_qt::Qt as Toolkit;
    #[cfg(target_os = "ios")]
    use day_toolkit_uikit::Uikit as Toolkit;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::atomic::{AtomicUsize, Ordering},
        time::Duration,
    };

    static FRAMES: AtomicUsize = AtomicUsize::new(0);

    // A second host makes this a cross-origin request. A request for the parent
    // document (even on reload) fails the test.
    fn serve() -> String {
        let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = server.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in server.incoming().flatten() {
                let headers = BufReader::new(&stream)
                    .lines()
                    .map(Result::unwrap)
                    .take_while(|line| !line.is_empty())
                    .collect::<Vec<_>>();
                if headers.is_empty() {
                    continue;
                }
                let referer = format!("Referer: http://localhost:{port}/");
                if !headers[0].starts_with("GET /frame ")
                    || !headers
                        .iter()
                        .any(|line| line.eq_ignore_ascii_case(&referer))
                {
                    eprintln!("Unexpected HTTP request: {headers:?}");
                    std::process::exit(1);
                }
                FRAMES.fetch_add(1, Ordering::SeqCst);
                let body = "<!doctype html><title>frame</title>";
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        format!("http://localhost:{port}/article")
    }

    fn article(base: &str, title: &str) -> String {
        let frame = base
            .replace("localhost", "127.0.0.1")
            .replace("/article", "/frame");
        format!(
            r#"<!doctype html><meta charset="utf-8"><title>{title}</title>
            <link rel="icon" href="data:,"><base href="https://publisher.invalid/posts/story">
            <a href="next">find-fixture</a><iframe src="{frame}"></iframe>
            <iframe src="{base}/blocked"></iframe>"#
        )
    }

    pub fn run() {
        let base = serve();
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(35));
            eprintln!("Timed out waiting for local HTML");
            std::process::exit(1);
        });
        day_core::launch_with(
            Toolkit::new(),
            day_spec::WindowOptions::default(),
            move || {
                let js = JsHandle::new();
                let go = Trigger::new();
                let reload = Trigger::new();
                let force = Trigger::new();
                let html = Signal::new(article(&base, "first"));
                let page_url = Signal::new(String::new());
                let step = Signal::new(0);
                let scripts = Signal::new(true);
                let link = Signal::new(String::new());
                let loaded_id = Signal::new(0_u64);
                let suspended = Signal::new(false);
                let media_state = Signal::new(None);
                let page = web_view_html(html, &base).unwrap()
                    .allowed_frame_origins([base.replace("localhost","127.0.0.1").replace("/article","")]).unwrap()
                    .on_navigation(move |event| {
                        if event.kind == NavigationKind::Finished {
                            loaded_id.set(event.document_id);
                        } else if let NavigationKind::MediaSuspended(value) = event.kind {
                            media_state.set(Some(value));
                        }
                    })
                    .media_suspended(suspended)
                    .profile(WebProfile::private("html-fixture"))
                    .url_binding(page_url)
                    .go(go)
                    .reload(reload)
                    .force_reload(force)
                    .javascript(scripts)
                    .js(js)
                    .on_load_error(|error| {
                        eprintln!("Load failed: {error:?}");
                        std::process::exit(1);
                    })
                    .on_external_link(move |url| {
                        link.set(url.to_owned());
                        LinkPolicy::Ignore
                    })
                    .on_load(move || {
                        let index = step.get_untracked();
                        step.set(index + 1);
                        let base = base.clone();
                        day_core::task(async move {
                            assert_eq!(page_url.get_untracked(), base);
                            assert_eq!(loaded_id.get_untracked(), if index==0 {1} else {2});
                            assert_eq!(FRAMES.load(Ordering::SeqCst), index + 1);
                            if index == 4 {
                                scripts.set(true);
                                return;
                            }
                            let title = js.eval("document.title").await.unwrap();
                            assert_eq!(title, if index == 0 { r#""first""# } else { r#""café""# });
                            match index {
                                0 => {
                                    let report=js.diagnostics().await.unwrap();
                                    assert_eq!(report.playing, 0);
                                    assert!(report.url.starts_with(&base));
                                    assert!(js.find_in_page("find-fixture",false).await.unwrap());
                                    assert!(!js.find_in_page("no-such-word",true).await.unwrap());
                                    js.pause_all_media().await.unwrap();
                                    js.pause_all_media().await.unwrap();
                                    js.resume_all_media().await.unwrap();
                                    for value in [true, false] {
                                        suspended.set(value);
                                        while media_state.get_untracked() != Some(value) {
                                            day_core::sleep(10).await;
                                        }
                                    }
                                    if day_piece_webview::pdf_support()==day_spec::Support::Native {
                                        assert!(js.pdf().await.unwrap().starts_with(b"%PDF-"));
                                    }
                                    html.set(article(&base, "café"));
                                    go.notify();
                                }
                                1 => {
                                    // Only go should read the new value.
                                    html.set(String::new());
                                    reload.notify();
                                }
                                2 => force.notify(),
                                3 => scripts.set(false),
                                5 => {
                                    js.eval("document.querySelector('a').click(); true").await.unwrap();
                                    while link.get_untracked().is_empty() {
                                        day_core::sleep(10).await;
                                    }
                                    assert_eq!(link.get_untracked(), "https://publisher.invalid/posts/next");
                                    println!("Verified inline HTML, iframe referrer, navigation and reloads");
                                    #[cfg(target_os="ios")]
                                    std::process::exit(0);
                                    #[cfg(not(target_os="ios"))]
                                    day_core::quit();
                                }
                                _ => panic!("Unexpected extra navigation"),
                            }
                        });
                    });
                day_core::AnyPiece::new(page)
            },
        );
    }
}
