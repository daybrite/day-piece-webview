// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
//! A page nobody can see, in a native `WKWebView`. WebKit suspends the process of such a page
//! a few seconds after its load ends, and a script that was waiting on a timer or a request
//! stops in the middle. This takes the test's window off the screen, waits until the page
//! would have been suspended, hands it a script that waits twice and then answers, and checks
//! that `WebView::runs_unseen` lets the answer arrive.
//! AppKit requires a main-thread event loop, hence the standalone test harness.
#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
}

#[cfg(target_os = "macos")]
mod mac {
    use day_piece_webview::{JsHandle, WebProfile, web_view};
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use std::{
        cell::Cell,
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        rc::Rc,
        time::{Duration, Instant},
    };

    /// What the app hands the page once nobody can see it. The call returns at once, and the
    /// work goes on in the page: a timer, a request, another timer, then the answer. Nothing
    /// asks the page how far it is, because every question would wake it for a moment.
    const WORK: &str = r"(async () => {
  await new Promise((resolve) => setTimeout(resolve, 2000));
  const answer = await fetch('/ping');
  const text = await answer.text();
  await new Promise((resolve) => setTimeout(resolve, 2000));
  window.dayMessage('unseen', 'finished after ' + text);
})(); 0";

    fn serve() -> String {
        let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = server.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut stream in server.incoming().flatten() {
                let mut reader = BufReader::new(&stream);
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                }
                let (status, body) = if first.starts_with("GET /page ") {
                    (
                        "200 OK",
                        "<!doctype html><title>unseen</title><p>unseen</p>",
                    )
                } else if first.starts_with("GET /ping ") {
                    ("200 OK", "ping")
                } else {
                    ("404 Not Found", "fixture miss")
                };
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    pub fn run() {
        let origin = serve();
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(45));
            eprintln!("the unseen page never finished its script");
            std::process::exit(1);
        });
        day_core::launch_with(
            day_toolkit_appkit::AppKit::new(),
            day_spec::WindowOptions::default(),
            move || {
                let js = JsHandle::new();
                let started = Rc::new(Cell::new(false));
                let handed = Rc::new(Cell::new(None::<Instant>));
                let asked = handed.clone();
                let page = web_view(day_reactive::Signal::new(format!("{origin}/page")))
                    .profile(WebProfile::private("runs-unseen-fixture"))
                    .js(js)
                    .runs_unseen(true)
                    .on_script_message("unseen", move |message| {
                        assert_eq!(message.payload, "finished after ping");
                        let took = asked.get().map(|at| at.elapsed());
                        println!(
                            "Verified a page nobody sees finished a script that waits ({took:?})"
                        );
                        std::process::exit(0);
                    })
                    .on_load(move || {
                        if started.replace(true) {
                            return;
                        }
                        // Off the screen, the view is one WebKit calls not visible.
                        let mtm = MainThreadMarker::new().unwrap();
                        for window in NSApplication::sharedApplication(mtm).windows() {
                            window.orderOut(None);
                        }
                        let handed = handed.clone();
                        day_core::task(async move {
                            // WebKit asks an unseen page's process to suspend about three
                            // seconds after its load ends.
                            day_core::sleep(6000).await;
                            handed.set(Some(Instant::now()));
                            assert_eq!(js.eval(WORK).await.unwrap(), "0");
                        });
                    });
                day_core::AnyPiece::new(page)
            },
        );
    }
}
