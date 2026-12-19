<!-- Copyright © The Daybrite Project; SPDX-License-Identifier: CC-BY-SA-4.0 -->
# Application documents and runtime capabilities

Use a `WebChannel` when Rust and a bundled page implement one application. Examples include
a code editor, chart, diagram surface, or a viewer for large local files. The
[demo binding](../demo/src/channel.rs) and [page](../demo/resource/assets/site/js/app.js)
run on all ten platform-toolkit combinations in [Platforms](platforms.md).
The page needs no npm package or special script URL.

## Connect a site

Register callbacks on the UI thread before mounting the piece. The handle is cloneable.
Use one channel per live view. A second concurrent binding is declined. An optional
`JsHandle` can coexist with the channel.

```rust
use day_piece_webview::{DocumentCommand, JsHandle, WebChannel, web_view_inline};

let js = JsHandle::new();
let channel = WebChannel::new();
channel.on_request(|method, input| async move {
    match method.as_str() {
        "echo" => Ok(input),
        _ => Err("UnknownMethod".into()),
    }
});
channel.on_ready(|active| {
    day::task(async move {
        let result = active.request::<_, u64>("revision", ()).await;
        if let Ok(revision) = result {
            // Record the document revision in application state.
            let _ = revision;
        }
    });
});
channel.on_disconnect(|generation| {
    // Release any partial transfers for this generation.
    let _ = generation;
});
let view = web_view_inline(res::assets::site).js(js).channel(channel.clone());
```

Attach the listener from a document-relative page script. Install handlers synchronously in
the listener so they exist when the first host request arrives.

```js
function connect(channel) {
  channel.onrequest = async (method, value, signal) => {
    if (signal.aborted) throw Error('Cancelled');
    if (method === 'revision') return 12;
    throw Error('UnknownMethod');
  };
  channel.request('echo', { revision: 12 }).then(handleEcho, handleFailure);
}
window.addEventListener('daychannelready', event => connect(event.detail));
if (window.dayChannel && !window.dayChannel.closed) connect(window.dayChannel);
```

`handleEcho` and `handleFailure` stand for application callbacks. Error codes and method names
are protocol data. Map errors to the app's generated localized messages before displaying
them. Keep user document text separate from application labels.

### Trust boundary and lifecycle

* Opt in only for an entirely trusted `web_view_inline` site. Any script executing in the
  document, including a dependency or a same-origin frame with access to its parent, can
  act as the document. Treat method arguments and selection text as untrusted. Validate
  permissions and limits in Rust. Never serve untrusted executable content in this site.
* Remote views, generated HTML, provider-only views, blocked private views, and Servo have
  no binding. The host checks the bundled directory on each exchange. Navigation outside
  that site cannot opt itself in. The web host also verifies the current frame against the
  resolved bundle URL, including Day's versioned service-worker path.
* An empty script message on the reserved name `__dayChannelSignal` wakes the native host.
  An iframe uses a private browser message port. A wake contains no application data and
  carries no authority. Rust reads the pending packet by evaluating in the main document.
  Existing `Frames::Main` and origin filters remain independent. The legacy
  `on_script_message` API still needs engine-supplied provenance for those checks.
* A successful installation sets `generation()` to `Some(id)` and calls `on_ready`.
  A new main load resets the connection, even on a same-URL reload. Generations are local
  to a handle. Discard late work by comparing the generation you captured at dispatch.
  Never use that number as a credential. A retained session that emits no new load event
  needs a reload after reattachment to establish a new channel.
* The page closes on `pagehide` or `dayChannel.close()`. Rust retires a connection on a
  replacement load, disposal, disabling JavaScript, reported renderer loss, failed exchange,
  or observing the closed page. Queued requests fail and running Rust handlers are aborted.
  Re-enable JavaScript and reload to connect again. A dead renderer that emits no notice
  can only be detected on a subsequent exchange or teardown.
* Missing script support, a failed installation, inaccessible frame, or an engine that
  cannot evaluate under the site's CSP can leave the handle disconnected. Gate commands
  on readiness and provide an application timeout for initial loading. The page requires
  async iteration, AbortController, TextEncoder, promises, typed arrays, atob and btoa.
  Do not capture a strong clone of a channel permanently in its own registered handlers.

### Messages, ordering and cancellation

| Operation | Contract |
|---|---|
| `channel.request::<T, R>(method, value).await` | Serialize T and deserialize the JSON result as R. `request_timeout` takes a third argument in milliseconds. |
| `channel.send(method, value).await` | Wait for the handler's acknowledgement and ignore the return value. |
| `dayChannel.request(method, value, {timeout, signal})` | Promise resolved by Rust's `on_request`. Both options are optional. Supply an AbortSignal to cancel. |
| `dayChannel.onrequest` | Receives method, JSON value and AbortSignal. Return a JSON value or a promise. An absent result is null. |
| `ChannelError` | `Busy`, `TooLarge`, `Disconnected`, `Timeout`, `Invalid` for conversion failures, or `Remote(String)` for a rejected handler. |

Each direction admits 16 pending calls. The serialized envelope, including method name,
is limited to 65,536 UTF-8 bytes. Extra queue capacity is reserved for responses and
cancellations. A saturated control queue or malformed protocol packet closes the connection.
Use JSON-safe numbers and strings for integers outside JavaScript's safe range. Reserve
`$menu` and `$bytes` for the runtime.

The host serializes evaluations. Calls are delivered FIFO, handlers may overlap, and replies
are matched by ID. Await an acknowledgement before issuing dependent edits. The default
deadline is 15 seconds. The transport and incoming Rust handlers also have 15-second
deadlines. Dropping a pending Rust future or aborting a page request retracts unsent work
or forwards a cancellation. A running operation can already have side effects. Late replies
are discarded. There is no automatic replay, idle polling, or background retry loop.

## Binary messages and streams

`send_bytes(method, &[u8])` and `send_stream(method, blocks)` use the same protocol.
The Rust iterator supplies items implementing `AsRef<[u8]>`. Pulling it runs on Day's
UI thread, so keep each step nonblocking. JavaScript accepts a Uint8Array with
`sendBytes(method, bytes, options)` or an iterable or async iterable of Uint8Arrays with
`sendStream(method, source, options)`.

```js
dayChannel.onbytes = async (method, bytes, {stream, offset, end}, signal) => {
  if (signal.aborted) throw Error('Cancelled');
  await consumeBlock(method, stream, offset, bytes, end);
};
```

Register `channel.on_bytes(|block: WebChunk| async move { ... })` for the reverse
direction. Each block carries the method, stream ID, byte offset, bytes and an end flag.
Data blocks contain at most 24,576 bytes. A final empty block with `end=true` commits
a stream, including an empty stream. Only one block per stream is awaiting acknowledgement.
Independent streams can interleave. Consumers should validate offsets, bound total length
and concurrent streams, expire abandoned partial writes and commit only at the terminal
block. A failed block stops that producer without sending a successful end marker.

The channel uses base64 in bounded JSON packets on every engine. It provides flow control
and avoids a whole-document JSON string. It still copies data and incurs a round trip per
block. Prefer [lazy resource ranges](resource-provider.md#lazy-byte-ranges) for random
access. Neither API guarantees a zero-copy pipeline or a particular large-file throughput.

## Document commands

```rust
channel.document_menu(
    [DocumentCommand::new("select", res::str::select_status().format()).target("status")],
    |action| {
        // Validate application state again before acting on the hit snapshot.
        let _ = (action.id, action.x, action.y, action.selection);
    },
);
```

Without `.target(...)` a command applies throughout the document. A targeted command
matches the closest ancestor with the corresponding `data-day-menu` attribute, for
example `<section data-day-menu="status">`. Use unique command IDs. The host checks
the command and target again before dispatch. `DocumentAction` includes the target,
viewport CSS coordinates, up to 4,096 UTF-16 units of selected text, and a truncation
flag. The page captures selection before moving focus.

The document renders an HTML menu with menu and menuitem roles, text-only localized
buttons, focus movement, arrow keys, Home, End, Escape, and focus restoration.
A contextmenu event, the Menu key or Shift+F10 opens it. Unmatched targets keep their
usual behavior. Native long-press gestures can be consumed by the operating system before
a DOM event exists. Use the separate `web_context_menu` for native link and image actions.
Avoid configuring competing handlers on the same target.

## Runtime inspection

Read `WebRenderer::WebView.host_capabilities()` before a page loads for a toolkit estimate
including OS checks. Once the page is ready, use `js.capabilities().await?` or
`channel.capabilities().await?`. These return `WebCapabilities` for the current instance.
The live probe may start one short-lived blob worker per document, checks a minimal WASM
module and message ports, and times out after five seconds. An inaccessible page, failed
evaluation or torn-down view returns `EvalError`. Recheck after navigation or a runtime
change. A capability describes an available mechanism. Individual operations can still
fail because of permissions, policy, content or resource constraints.

| Fields | Interpretation |
|---|---|
| `renderer`, `inline`, `html`, `evaluation`, `force_reload` | Selected engine, bundled sites, generated HTML, live evaluation, cache bypass. A Qt build without WebEngine has no live engine. |
| `channel_configured`, `menu_configured` | A binding was accepted, and a connected document has a nonempty command model, respectively. |
| `channel`, `generation`, `transport` | Active only when the page and Rust agree on the generation. Emulated with ScriptMessage or BrowserMessagePort wakeups. |
| `binary`, `streaming`, `document_menu` | Emulated on an active channel. The menu field indicates the mechanism even if no commands were registered. |
| `resource_ranges` | Provider range support. Qt has limited HTTP status semantics. The browser requires a service worker and a secure origin. Both are classified as emulated. |
| `script_messages`, `message_source`, `document_start` | Legacy message transport, engine provenance and user script timing. Opaque origins can lack a usable origin even with main-frame identification. |
| `blob_workers`, `wasm`, `message_ports` | Successful worker round trip, minimal module compilation and port creation. External worker URLs, threads and arbitrary module loading require separate checks. |
| `secure_context`, `cross_origin_isolated`, `user_agent` | Values reported by the document. User agents may be overridden. Never authorize an operation using these fields. |
| `file_chooser`, `downloads`, `link_image_menu` | Application interception and existing link/image actions. System UI may still work without app interception. |
| `named_profiles`, `private_browsing`, `clear_data` | Toolkit storage isolation and erasure mechanisms. Check each independently. |
| `renderer_gone`, `automatic_recovery` | Renderer-loss notification on Apple and Android API 26+. Automatic recovery is unsupported. Recreate the view from application state. |
| `request_filter`, `blocked_reports`, `content_rules` | Request interception, blocked-load reporting, and compiled rule lists. |
| `zoom`, `desktop_mode`, `javascript`, `find`, `print`, `pdf`, `media_suspension` | Support for each view control. These fields describe whether the control exists. Inspect application state for the current setting. |

Document-only support defaults to Unsupported in the host estimate. Native indicates
an engine or toolkit implementation, Emulated indicates a fallback or constrained
implementation, and Unsupported means the queried path is unavailable.

| Host | Runtime differences |
|---|---|
| macOS AppKit, macOS GTK, iOS UIKit | WKWebView supplies main-frame and origin metadata. File interception on iOS requires 18.4 and WKOpenPanelParameters. Downloads check WKDownload. Named profiles check the data-store selector. |
| Linux GTK, Linux and macOS Qt, Harmony ArkUI | Script-message senders are Unverified. The channel reads the main document on wake. The appropriate WebKitGTK, Qt WebEngine or ArkWeb runtime must be installed. |
| Android Material | The installed WebView provider determines AndroidX message listeners, document-start scripts, profiles and data clearing. Without listeners the Java bridge is Unverified. API level independently controls renderer-loss notifications. |
| Windows WinUI | The live WebView2 core and environment are queried for virtual hosts, menu items, profiles, clearing, printing, resource filters, file events and search. The shipped SDK alone cannot establish support. |
| web-dom | Same-origin access is required. The browser owns cross-origin frames. Raw script messages are unavailable. A dedicated port wakes the host for an attached site. |
| Experimental Servo | The adapter reports its registered capabilities. Application channels and document commands are unavailable. |
