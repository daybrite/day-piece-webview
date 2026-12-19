<!-- Copyright © The Daybrite Project; SPDX-License-Identifier: CC-BY-SA-4.0 -->
# Resource providers

A `ResourceProvider` serves application-owned bytes by path. Open a document with
`web_view_resources(provider, path)`; the browser requests its images, stylesheets, scripts,
fonts, and child documents as needed. Relative links keep their ordinary meaning.

Use this for EPUBs, archive viewers, generated reports, or a bundled editor with runtime data.
Use `web_view_inline(res::assets::site)` when everything is already bundled. Providers avoid
whole-archive extraction, base64 transport, and rewriting every resource reference. They do
not implement an HTTP server or an asynchronous network client.

## A generated report

This helper accepts already-rendered HTML, including any localized headings, and shares the
response bytes across repeated requests:

```rust
use day_piece_webview::{ResourceProvider, ResourceResponse, WebView, web_view_resources};

fn report_view(html: String) -> WebView {
    let document = ResourceResponse::new("text/html", html.into_bytes());
    let provider = ResourceProvider::new(move |request| match request.path.as_str() {
        "report.html" => document.clone(),
        _ => ResourceResponse::not_found(),
    });
    web_view_resources(provider, "report.html")
}
```

`ResourceResponse::mime` also accepts a Content-Type with parameters, such as
`text/html; charset=utf-8`. Android and HarmonyOS pass the MIME type and charset to separate
native fields; the response body stays byte-for-byte unchanged. An explicit charset is
required when the document's encoding cannot be inferred from its own metadata. The demo's
resource tests cover HTML parsing and a Windows-1252 child document without a meta charset.

Generate app-owned text from `res::str` accessors on the UI thread before calling the helper.
Use an HTML template engine that escapes text and attribute values. Publication text and
user-entered content are data; neither should be interpreted as markup without validation.

For a report with existing binary attachments, use a path-to-response map:

```rust
use std::collections::HashMap;
use day_piece_webview::{ResourceProvider, ResourceResponse};

fn report_resources(entries: HashMap<String, ResourceResponse>) -> ResourceProvider {
    ResourceProvider::new(move |request| {
        entries.get(&request.path).cloned().unwrap_or_else(ResourceResponse::not_found)
    })
}
```

For example, a runtime-generated `reports/month.html` entry can reference
`../images/chart.png`. Return `image/png` for the image and `text/css` for a stylesheet.
`ResourceResponse::clone()` shares its `Arc<[u8]>` body. This map is suitable for small reports;
use on-demand reads for large archives.

## Load an archive one entry at a time

The piece does not parse ZIP or EPUB. Keep the archive parser and manifest checks in the app.
The following adapter defines the boundary explicitly:

```rust
use std::sync::Arc;
use day_piece_webview::{ResourceProvider, ResourceResponse};

trait Publication: Send + Sync + 'static {
    // Read one manifest-approved entry. Return None for unknown/disallowed paths.
    // The result contains its media type and complete, bounded bytes.
    fn read_resource(&self, path: &str) -> Option<(String, Vec<u8>)>;
}

fn publication_provider(publication: Arc<dyn Publication>) -> ResourceProvider {
    ResourceProvider::new(move |request| {
        match publication.read_resource(&request.path) {
            Some((mime, bytes)) => ResourceResponse::new(mime, bytes),
            None => ResourceResponse::not_found(),
        }
    })
}
```

Open `OPS/chapters/first.xhtml` with `web_view_resources`. The chapter can reference
`../images/cover.jpg`, `../styles/book.css`, or `second.xhtml#heading`. CSS can contain
`url('../fonts/body.woff2')`. These paths come from the publication, not from bundled app
resource names. Return `application/xhtml+xml` for XHTML and the actual MIME type for each
resource; the adapters send `nosniff`.

A ZIP library requiring mutable access can be protected by a mutex, but a single archive lock
serializes reads. Keep decompression and resource-size limits explicit. Cache frequently used
stylesheets and fonts in a bounded cache; do not preload the entire book to satisfy this API.

## Bundled shell and dynamic content

`with_site` mounts an app's generated asset directory at `__day_assets/`. Other paths go to the
provider callback. This lets a reader shell and a publication share an origin:

```rust
use day_piece_webview::{
    JsHandle, ResourceProvider, ResourceRequest, ResourceResponse, WebView, web_view_resources,
};

fn reader_shell(
    js: JsHandle,
    serve_publication: impl Fn(ResourceRequest) -> ResourceResponse + Send + Sync + 'static,
) -> WebView {
    let provider = ResourceProvider::with_site(res::assets::reader, serve_publication);
    web_view_resources(provider, "__day_assets/index.html").js(js)
}
```

Inside `resource/assets/reader/index.html`, a document-relative frame source such as
`../book/OPS/chapter.xhtml` requests `book/OPS/chapter.xhtml` from the callback. Resolve that
prefix against the publication manifest. Within the chapter, relative resources resolve from
`book/OPS/`. The shell's own `./reader.css` remains under the bundled mount.

For chapter changes, update the frame's `src` to the next publication path. A bundled shell
can animate the transition, track reading position, and communicate through the
[JavaScript API](webview-eval.md). Supply app-owned web UI translations through generated
accessors; do not ship English fallback labels in the shell.

`__day_assets/` and the `X-Day-Bundled-Asset` response header are reserved. Use the generated
`res::assets::reader` constant to mount the bundle, rather than loading bundled resources with
literal names in the callback.

## App-served pages in a browsing view

`web_view(url).resources(provider)` attaches a provider to an ordinary view instead of
confining the view to it. The view navigates anywhere, and provider pages are reached at
`provider.url(path)` or under `provider.base_url()`. A browser's test mode uses this to answer
for the network: it maps a web address such as `https://example.test/a?b=1` to
`base_url() + "https/example.test/a?b=1"`, serves the recorded page from the callback, and maps
reported URLs back for its address bar:

```rust
use day_piece_webview::{ResourceProvider, ResourceResponse, WebView, web_view};
use day::prelude::*;

fn fixture_tab(pages: std::collections::HashMap<String, Vec<u8>>) -> WebView {
    let provider = ResourceProvider::new(move |request| match pages.get(&request.path) {
        Some(html) => ResourceResponse::new("text/html; charset=utf-8", html.clone()),
        None => ResourceResponse::not_found(),
    });
    let start = format!("{}https/example.test/index.html", provider.base_url());
    web_view(Signal::new(start)).resources(provider)
}
```

Links between the served pages behave as they would on the web when they are relative:
document-relative links, `<form method="get">` and `location` assignments resolve against
the page, and their query arrives as `ResourceRequest::query`. A root-relative URL (`/about`)
resolves against the root of `base_url()`'s origin, which is outside the `https/<host>/`
prefix (and on Android, WebView2 and ArkWeb outside the provider's own segment), so it
returns 403. Navigation reports, `on_load`, page state, `on_new_tab` and Back/Forward work
for provider pages as for remote ones; the demo's `dayscript/page-state.yaml` covers them.

## Requests and responses

| Request field | Meaning |
|---|---|
| `path: String` | Percent-decoded path relative to the provider root; no leading slash |
| `query: Option<String>` | Raw query string, without `?`; parse it if needed |
| `method: String` | `GET` or `HEAD`; other methods are rejected before the callback |

Fragments remain in the browser. The dispatcher rejects invalid UTF-8, NULs, backslashes,
traversal components, and requests outside the provider namespace. Browser URL normalization
may resolve `..` before sending a request. The provider must still restrict reads to its
manifest/root; these checks do not authorize arbitrary filesystem access.

| Response field | Meaning |
|---|---|
| `status: u16` | Defaults to 200; 2xx and 4xx–5xx accepted; redirects/informational statuses rejected |
| `mime: String` | Resource media type, such as `text/css` or `image/jpeg` |
| `body: Arc<[u8]>` | Complete bytes for this resource; `new` also accepts `Vec<u8>` |
| `headers: Vec<(String, String)>` | Additional valid response headers, subject to backend limitations |

`ResourceResponse::not_found()` returns 404 with an empty body. `ResourceResponse::error(500)`
returns an empty error response. When using `new`, supply the complete resource even for HEAD. The dispatcher
sets its length, strips the HEAD body, and applies a single byte range, including suffix ranges.
Invalid, multiple, or unsatisfiable ranges return 416. Statuses 204 and 205 have empty bodies.

Invalid header names/values are removed. Content type, length, range, cache, and `nosniff`
headers belong to the adapter. Responses use `Cache-Control: no-store` so engine caches do not
retain old provider data. Qt cannot expose arbitrary HTTP status semantics, and custom response
headers require Qt 6.6+. Do not assume identical `fetch` status or media-seeking behavior across
engines; see [Platforms](platforms.md#resource-loading).

## Lazy byte ranges

Use `ResourceResponse::ranged(mime, length, limit, read)` for a large immutable snapshot.
The dispatcher parses the Range header and passes the validated half-open interval to
`read`. A successful callback returns exactly that many bytes. The dispatcher skips the
reader on HEAD, unsatisfiable ranges, empty bodies, or a response larger than the limit.
An oversized response returns 413. Short reads, I/O errors or panics return 500.
A plain GET reads the entire resource if it fits. Some engines issue a plain GET even when
the app expects a range, so set the limit deliberately.

```rust
use day_piece_webview::ResourceResponse;

fn snapshot(length: usize, read: impl Fn(std::ops::Range<usize>)
    -> std::io::Result<Vec<u8>> + Send + Sync + 'static) -> ResourceResponse {
    ResourceResponse::ranged("application/octet-stream", length, 1024 * 1024, read)
}
```

Keep backing data stable across requests. For shared file handles, use positional reads
or synchronize seeking and reading. On web-dom use nonblocking in-memory data.
The new private reader field makes struct literals incompatible. Construct responses
with `new`, `ranged`, `not_found` or `error`, then modify public fields as needed.

## URLs

`provider.url(path)` percent-encodes each path segment. Literal `?`, `#`, and `%` in filenames
are encoded as filename characters. Append a separately encoded query or fragment if needed.
`base_url()` includes a trailing slash. Both are engine-specific and temporary; the web base
is relative to the deployed app. Do not persist these URLs or reconstruct their scheme.

Prefer relative URLs inside the served document. There is no OS scheme registration to perform
and no public web address for another app to open.

## Threads, memory, and lifetime

The callback is `Fn(ResourceRequest) -> ResourceResponse + Send + Sync + 'static`. Native
adapters run it on I/O workers: a fixed four-worker pool where the toolkit does not supply its
own worker. Android uses WebView's request thread. **On web-dom the callback runs synchronously
on the app's WASM thread and can block the UI.** It cannot await a network request.

Capture shared bytes or thread-safe archive state. Do not access Day signals, create widgets,
or format localized messages inside the callback. Native requests may run concurrently. Do not
panic; normal read failures should become responses.

The adapter buffers each returned interval. For sequential transfer with acknowledgement, use a [channel stream](channel.md#binary-messages-and-streams). `Arc` avoids copying bodies when responses
are cloned, but ranges and native/browser transfers may still copy bytes. A large individual
image or chapter can still consume substantial memory. Bound input sizes and cache usage.

A view retains its provider; clones can retain it longer. Requests after the last owner is gone
receive 410. Request cancellation is adapter-specific; a callback already reading/decompressing
bytes is not forcibly interrupted. Do not use cancellation as a memory or computation bound.

A `WebSession` pins its first provider and initial URL for the process lifetime. Engine retention
is supported only on [some backends](webview.md#retain-a-page-across-app-navigation); it is not
a way to swap publications under one stable key. Use ordinary views for transient documents.

## Browser deployment

`day build` stages `web/resource-worker.js`. Resource views use that service worker beneath
`assets/data/day-piece-webview/`; it does not claim the application's root/PWA scope. HTTPS or
localhost is required, service workers must be permitted, and the owning app tab must stay alive.
A deployment under a subdirectory is supported. An unknown owner returns 410; a nonresponsive
owner times out. No document bodies are stored in the service-worker cache.

The browser path uses transferable buffers and preserves Day's cross-origin isolation headers.
It still follows browser origin/CSP rules. Regular inline sites do not require this worker.
There is currently no dedicated `resource_support()` or provider-startup result API;
`inline_support()` alone cannot verify service-worker availability.

## Untrusted documents

Resource providers route bytes; they do not sanitize HTML, disable scripts, or block remote
requests. Restrict access to known resources, sanitize imported content, and apply a CSP suited
to the document. If the policy must work on older Qt, embed an appropriate CSP in the document
as well as using response headers. Do not serve secrets based only on possession of a generated
URL. External-link handling is a navigation convenience, not a security boundary.

## Verification

The [demo](../demo/src/lib.rs) and [walkthrough](../demo/dayscript/webview.yaml) exercise relative
JavaScript, CSS imports, a binary image response, a nested document, bundled CSS, and reload.
The [testing guide](testing.md) distinguishes native execution from host mocks and records the
Linux GTK failure found in the first CI run. Range, lifetime, and validation tests exist, but
not every native response/lifecycle path has end-to-end coverage yet.

Godot/WebAssembly consumers require `application/wasm` for `.wasm` resources. Qt 6.6+
registers the provider scheme with `FetchApiAllowed` as well as CORS and secure-origin
flags, so ordinary `fetch` can read runtime binaries and game packs. Qt versions before
6.6 cannot use Fetch API with this custom scheme.

Interactive content may request fullscreen from a user gesture. DOM delegates fullscreen,
autoplay and gamepad access to the iframe; Apple enables the public element-fullscreen
preference when the OS supports it. Android installs a WebChromeClient custom-view overlay
and restores system UI flags on exit or view detachment. Qt accepts fullscreen requests
and restores the previous top-level window state. These do not grant camera/microphone
access or override autoplay gesture requirements.
