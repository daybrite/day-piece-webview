// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
//! A page's `<input type=file>` in a native `WKWebView`. WebKit on macOS has no chooser of its
//! own: it asks its UI delegate for the files and takes none when the delegate lacks the
//! method. This drives two real inputs through `WebView::on_file_chooser` and reads back, from
//! the page, the files each one received.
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
    use std::{
        cell::Cell,
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        rc::Rc,
        time::Duration,
    };

    /// Two inputs, one of which takes several files. Each writes what it received, or that
    /// its chooser was canceled, into the page's title.
    const PAGE: &str = r#"<!doctype html><title>waiting</title>
<input id="many" type="file" multiple><input id="one" type="file">
<script>
for (const input of document.querySelectorAll('input')) {
  input.addEventListener('change', () => {
    document.title = input.id + ':' + [...input.files].map(f => f.name + '=' + f.size).join(',');
  });
  input.addEventListener('cancel', () => { document.title = input.id + ':canceled'; });
}
</script>"#;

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
                let (status, body) = if first.starts_with("GET /form ") {
                    ("200 OK", PAGE)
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

    /// Open `input`'s chooser as a press on it does, and wait for the page's title to say what
    /// came of it.
    async fn choose(js: JsHandle, input: &str, expected: &str) {
        js.eval(format!("document.getElementById('{input}').click(); 0"))
            .await
            .unwrap();
        let wanted = serde_json::to_string(expected).unwrap();
        let mut title = String::new();
        for _ in 0..100 {
            title = js.eval("document.title").await.unwrap();
            if title == wanted {
                return;
            }
            day_core::sleep(50).await;
        }
        panic!("the page's title is {title}, not {wanted}");
    }

    pub fn run() {
        let origin = serve();
        let root = std::env::temp_dir().join(format!("day-file-chooser-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let (first, second) = (root.join("first.txt"), root.join("second.txt"));
        std::fs::write(&first, "one").unwrap();
        std::fs::write(&second, "three").unwrap();
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(25));
            eprintln!("native file-chooser test timed out");
            std::process::exit(1);
        });
        day_core::launch_with(
            day_toolkit_appkit::AppKit::new(),
            day_spec::WindowOptions::default(),
            move || {
                let js = JsHandle::new();
                let asked = Rc::new(Cell::new(0_usize));
                let (counted, started) = (asked.clone(), Rc::new(Cell::new(false)));
                let (offered, cleanup) = ([first.clone(), second.clone()], root.clone());
                let form = web_view(day_reactive::Signal::new(format!("{origin}/form")))
                    .profile(WebProfile::private("file-chooser-fixture"))
                    .js(js)
                    .on_file_chooser(move |request, responder| {
                        let step = counted.get();
                        counted.set(step + 1);
                        // WebKit on macOS says whether the input takes several files and
                        // nothing of its `accept` list.
                        assert_eq!(request.accept, Vec::<String>::new());
                        assert_eq!(request.multiple, step == 0);
                        if step < 2 {
                            responder.choose(&offered);
                        } else {
                            responder.cancel();
                        }
                    })
                    .on_load(move || {
                        if started.replace(true) {
                            return;
                        }
                        let (asked, cleanup) = (asked.clone(), cleanup.clone());
                        day_core::task(async move {
                            choose(js, "many", "many:first.txt=3,second.txt=5").await;
                            // An input without `multiple` takes the first file offered.
                            choose(js, "one", "one:first.txt=3").await;
                            choose(js, "one", "one:canceled").await;
                            assert_eq!(asked.get(), 3);
                            std::fs::remove_dir_all(&cleanup).unwrap();
                            println!(
                                "Verified a file input's files, its single-file limit, and its cancel"
                            );
                            std::process::exit(0);
                        });
                    });
                day_core::AnyPiece::new(form)
            },
        );
    }
}
