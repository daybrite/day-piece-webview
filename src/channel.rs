// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0
//! Ordered, bounded exchanges with the active application document.
use super::*;
use day_process::base64;
use futures_channel::oneshot;
use futures_util::future::{Either, select};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::VecDeque;

pub(super) const NAME: &str = "__dayChannelSignal";
pub(super) const WAKE: f64 = -14.0;
const CAPACITY: usize = 16;
const LIMIT: usize = 65536;
const CHUNK: usize = 24576;
const TIMEOUT: u32 = 15000;

/// Protocol and lifecycle failures. Remote error strings are untrusted diagnostic data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChannelError {
    Disconnected,
    Busy,
    TooLarge,
    Timeout,
    Invalid,
    Remote(String),
}
impl std::fmt::Display for ChannelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ChannelError {}
type Reply = Result<Value, ChannelError>;
type Handler = Rc<dyn Fn(String, Value) -> Pin<Box<dyn Future<Output = Result<Value, String>>>>>;
type Bytes = Rc<dyn Fn(WebChunk) -> Pin<Box<dyn Future<Output = Result<(), String>>>>>;
type Menu = (Vec<DocumentCommand>, Rc<dyn Fn(DocumentAction)>);

/// One block from a page stream. Offsets and identifiers come from the page.
/// Commit only after the empty terminal chunk. Discard partial data on disconnect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebChunk {
    pub method: String,
    pub stream: u64,
    pub offset: u64,
    pub end: bool,
    pub bytes: Vec<u8>,
}

/// A localized command for the entire document or one data-day-menu target.
#[derive(Clone, Debug, Serialize)]
pub struct DocumentCommand {
    pub id: String,
    pub label: String,
    pub target: Option<String>,
}
impl DocumentCommand {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            target: None,
        }
    }
    #[must_use]
    pub fn target(mut self, key: impl Into<String>) -> Self {
        self.target = Some(key.into());
        self
    }
}
/// The hit-test snapshot at menu opening, in viewport CSS pixels. Treat as page input.
#[derive(Clone, Debug, Deserialize)]
pub struct DocumentAction {
    pub id: String,
    pub target: String,
    pub x: f64,
    pub y: f64,
    pub selection: String,
    pub truncated: bool,
}

#[derive(Default)]
struct State {
    connection: Option<(JsHandle, String)>,
    epoch: u64,
    enabled: bool,
    ready: bool,
    busy: bool,
    wake: bool,
    serial: u64,
    queue: VecDeque<(u64, String)>,
    waiting: HashMap<u64, oneshot::Sender<Reply>>,
    running: HashMap<u64, day_core::TaskHandle>,
    handler: Option<Handler>,
    bytes: Option<Bytes>,
    menu: Option<Menu>,
    opened: Option<Rc<dyn Fn(WebChannel)>>,
    closed: Option<Rc<dyn Fn(u64)>>,
}
/// UI-thread handle for one bundled site. Bind with [`WebView::channel`].
/// Clones share the connection. Configure callbacks before mounting the view.
#[derive(Clone, Default)]
pub struct WebChannel(Rc<RefCell<State>>);

async fn timed<T>(ms: u32, work: impl Future<Output = T>) -> Result<T, ChannelError> {
    match select(std::pin::pin!(work), std::pin::pin!(day_core::sleep(ms))).await {
        Either::Left((value, _)) => Ok(value),
        Either::Right(_) => Err(ChannelError::Timeout),
    }
}
fn encode(packet: &Value) -> Result<String, ChannelError> {
    let text = packet.to_string();
    if text.len() > LIMIT {
        Err(ChannelError::TooLarge)
    } else {
        Ok(text)
    }
}
fn unpack(value: Value) -> Result<WebChunk, String> {
    #[derive(Deserialize)]
    struct Block {
        method: String,
        stream: u64,
        offset: u64,
        end: bool,
        data: String,
    }
    let block: Block = serde_json::from_value(value).map_err(|_| "Invalid")?;
    let bytes = base64::decode(&block.data).ok_or("Invalid")?;
    if bytes.len() > CHUNK
        || block.end != bytes.is_empty()
        || block.offset.checked_add(bytes.len() as u64).is_none()
        // The channel requires canonical btoa output, including padding and zero trailing bits.
        || base64::encode(&bytes) != block.data
    {
        return Err("Invalid".into());
    }
    Ok(WebChunk {
        method: block.method,
        stream: block.stream,
        offset: block.offset,
        end: block.end,
        bytes,
    })
}
impl WebChannel {
    /// Maximum number of pending requests in either direction.
    pub const MAX_PENDING: usize = CAPACITY;
    /// UTF-8 bytes, including the complete protocol envelope.
    pub const MAX_PACKET_BYTES: usize = LIMIT;
    /// Maximum number of unencoded bytes per stream block.
    pub const CHUNK_BYTES: usize = CHUNK;

    pub fn new() -> Self {
        Self::default()
    }
    /// Called once for each successfully installed document generation.
    pub fn on_ready(&self, f: impl Fn(Self) + 'static) {
        self.0.borrow_mut().opened = Some(Rc::new(f));
    }
    pub fn on_disconnect(&self, f: impl Fn(u64) + 'static) {
        self.0.borrow_mut().closed = Some(Rc::new(f));
    }
    pub fn on_request<F: Future<Output = Result<Value, String>> + 'static>(
        &self,
        f: impl Fn(String, Value) -> F + 'static,
    ) {
        self.0.borrow_mut().handler =
            Some(Rc::new(move |method, value| Box::pin(f(method, value))));
    }
    pub fn on_bytes<F: Future<Output = Result<(), String>> + 'static>(
        &self,
        f: impl Fn(WebChunk) -> F + 'static,
    ) {
        self.0.borrow_mut().bytes = Some(Rc::new(move |block| Box::pin(f(block))));
    }
    /// Commands are filtered at opening and checked again on dispatch.
    pub fn document_menu(
        &self,
        items: impl IntoIterator<Item = DocumentCommand>,
        action: impl Fn(DocumentAction) + 'static,
    ) {
        self.0.borrow_mut().menu = Some((items.into_iter().collect(), Rc::new(action)));
    }
    pub(super) fn has_menu(&self) -> bool {
        self.0
            .borrow()
            .menu
            .as_ref()
            .is_some_and(|(commands, _)| !commands.is_empty())
    }

    pub(super) fn set_enabled(&self, enabled: bool) {
        self.0.borrow_mut().enabled = enabled;
        if !enabled {
            self.reset();
        }
    }

    /// The current document generation. Unavailable before the ready callback and after teardown.
    pub fn generation(&self) -> Option<u64> {
        let s = self.0.borrow();
        s.ready.then_some(s.epoch)
    }
    /// Deliver a message and wait for the page handler, ignoring its return value.
    /// # Errors
    /// Returns the same errors as [`Self::request`].
    pub async fn send(&self, method: &str, value: impl Serialize) -> Result<(), ChannelError> {
        self.request::<_, Value>(method, value).await.map(drop)
    }

    /// Inspect the currently connected document.
    /// # Errors
    /// Returns a view error if detached, or the evaluation error from [`JsHandle::capabilities`].
    pub async fn capabilities(&self) -> Result<WebCapabilities, EvalError> {
        let js = self
            .0
            .borrow()
            .connection
            .as_ref()
            .map(|pair| pair.0)
            .ok_or(EvalError::ViewGone)?;
        js.capabilities().await
    }

    /// Send one serializable request. Dropping the pending future cancels the request.
    /// # Errors
    /// Returns a lifecycle, encoding, timeout, capacity or remote failure.
    pub async fn request<T: Serialize, R: DeserializeOwned>(
        &self,
        method: &str,
        value: T,
    ) -> Result<R, ChannelError> {
        self.request_timeout(method, value, TIMEOUT).await
    }
    /// As [`Self::request`], with a deadline in milliseconds.
    /// # Errors
    /// Returns the same errors as [`Self::request`].
    pub async fn request_timeout<T: Serialize, R: DeserializeOwned>(
        &self,
        method: &str,
        value: T,
        ms: u32,
    ) -> Result<R, ChannelError> {
        let value = serde_json::to_value(value).map_err(|_| ChannelError::Invalid)?;
        let (tx, rx) = oneshot::channel();
        let guard = {
            let mut s = self.0.borrow_mut();
            if !s.ready {
                return Err(ChannelError::Disconnected);
            }
            if s.waiting.len() >= CAPACITY || s.queue.len() >= CAPACITY {
                return Err(ChannelError::Busy);
            }
            s.serial += 1;
            let id = s.serial;
            let text = encode(&json!({"kind":"call","id":id,"method":method,"value":value}))?;
            s.queue.push_back((id, text));
            s.waiting.insert(id, tx);
            Pending(self.clone(), id)
        };
        self.signal();
        let result = timed(ms, rx)
            .await?
            .map_err(|_| ChannelError::Disconnected)??;
        drop(guard);
        serde_json::from_value(result).map_err(|_| ChannelError::Invalid)
    }
    /// Deliver a byte slice with per-block acknowledgement.
    /// # Errors
    /// Returns the first failed exchange.
    pub async fn send_bytes(&self, method: &str, bytes: &[u8]) -> Result<(), ChannelError> {
        self.send_stream(method, std::iter::once(bytes)).await
    }
    /// Pull blocks lazily on the UI thread. Use a nonblocking iterator.
    /// # Errors
    /// Stops on the first failed acknowledgement or a change of document.
    pub async fn send_stream<B: AsRef<[u8]>>(
        &self,
        method: &str,
        blocks: impl IntoIterator<Item = B>,
    ) -> Result<(), ChannelError> {
        let epoch = self.generation().ok_or(ChannelError::Disconnected)?;
        let stream = {
            let mut s = self.0.borrow_mut();
            s.serial += 1;
            s.serial
        };
        let mut offset = 0_u64;
        for block in blocks {
            for bytes in block.as_ref().chunks(CHUNK) {
                if self.generation() != Some(epoch) {
                    return Err(ChannelError::Disconnected);
                }
                let payload = json!({
                    "method":method,"stream":stream,"offset":offset,
                    "end":false,"data":base64::encode(bytes)
                });
                self.send("$bytes", payload).await?;
                offset += bytes.len() as u64;
            }
        }
        if self.generation() != Some(epoch) {
            return Err(ChannelError::Disconnected);
        }
        self.send(
            "$bytes",
            json!({"method":method,"stream":stream,"offset":offset,"end":true,"data":""}),
        )
        .await?;
        Ok(())
    }

    pub(super) fn reset(&self) {
        let (waiting, running, closed, epoch) = {
            let mut s = self.0.borrow_mut();
            let epoch = s.epoch;
            let closed = if s.ready { s.closed.clone() } else { None };
            s.ready = false;
            s.busy = false;
            s.wake = false;
            s.queue.clear();
            s.epoch += 1;
            (
                std::mem::take(&mut s.waiting),
                std::mem::take(&mut s.running),
                closed,
                epoch,
            )
        };
        let js = self.0.borrow().connection.as_ref().map(|pair| pair.0);
        if let Some(js) = js
            && js.channel_generation.try_get() == Some(Some(epoch))
        {
            js.channel_generation.set(None);
        }
        drop(waiting);
        for task in running.into_values() {
            task.abort();
        }
        if let Some(callback) = closed {
            callback(epoch);
        }
    }

    pub(super) fn bind(&self, js: JsHandle, props: &WebProps) -> bool {
        let Some(base) = site_prefix(props) else {
            return false;
        };
        if self.0.borrow().connection.is_some() {
            return false;
        }
        self.0.borrow_mut().connection = Some((js, base));
        self.set_enabled(props.settings.javascript);
        let channel = self.clone();
        day_reactive::Scope::current().on_cleanup(move || {
            channel.0.borrow_mut().connection = None;
            channel.reset();
        });
        true
    }

    pub(super) fn loaded(&self) {
        self.reset();
        if !self.0.borrow().enabled {
            return;
        }
        let (epoch, menu) = {
            let s = self.0.borrow();
            (
                s.epoch,
                s.menu
                    .as_ref()
                    .map_or_else(|| "[]".into(), |m| json!(m.0).to_string()),
            )
        };
        let channel = self.clone();
        day_core::task(async move {
            let script = format!(
                "{}({epoch},{menu},'{NAME}')",
                super::channel_script::INSTALL
            );
            if channel.exchange(&script).await.as_deref() != Ok("true") {
                return;
            }
            let opened = {
                let mut s = channel.0.borrow_mut();
                if s.epoch != epoch {
                    return;
                }
                s.ready = true;
                s.opened.clone()
            };
            let js = channel.0.borrow().connection.as_ref().map(|pair| pair.0);
            if let Some(js) = js {
                js.channel_generation.set(Some(epoch));
            }
            if let Some(callback) = opened {
                callback(channel.clone());
            }
            channel.signal();
        });
    }
    async fn exchange(&self, script: &str) -> Result<String, ChannelError> {
        let (js, base) = self
            .0
            .borrow()
            .connection
            .clone()
            .ok_or(ChannelError::Disconnected)?;
        // Never hand channel source to a page-replaceable eval(). Check the current
        // document again inside every execution, before accessing any page hooks.
        let mut future = js.eval("");
        future.script = Some(guarded(&base, script));
        future.fallback = None;
        timed(TIMEOUT, future)
            .await?
            .map_err(|_| ChannelError::Disconnected)
    }
    pub(super) fn signal(&self) {
        let epoch = {
            let mut s = self.0.borrow_mut();
            if !s.ready {
                return;
            }
            s.wake = true;
            if s.busy {
                return;
            }
            s.busy = true;
            s.epoch
        };
        let channel = self.clone();
        day_core::task(async move {
            loop {
                let text = {
                    let mut s = channel.0.borrow_mut();
                    if s.epoch != epoch {
                        return;
                    }
                    if !s.wake && s.queue.is_empty() {
                        s.busy = false;
                        return;
                    }
                    s.wake = false;
                    s.queue
                        .pop_front()
                        .map_or_else(|| "null".into(), |(_, text)| js_string_literal(&text))
                };
                let script = format!("window.dayChannel.exchange({epoch},{text})");
                let result = channel.exchange(&script).await;
                if channel.generation() != Some(epoch) {
                    return;
                }
                let packet = result
                    .ok()
                    .filter(|raw| raw.len() <= LIMIT)
                    .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
                if !packet.is_some_and(|p| channel.receive(p, epoch)) {
                    channel.reset();
                    return;
                }
            }
        });
    }

    fn receive(&self, mut packet: Value, epoch: u64) -> bool {
        if packet.as_object().is_some_and(serde_json::Map::is_empty) {
            return true;
        }
        let Some(id) = packet["id"].as_u64() else {
            return false;
        };
        match packet["kind"].as_str() {
            Some("reply") => {
                let tx = self.0.borrow_mut().waiting.remove(&id);
                if let Some(tx) = tx {
                    let _ = tx.send(if let Some(error) = packet["error"].as_str() {
                        Err(ChannelError::Remote(error.into()))
                    } else {
                        Ok(packet["value"].take())
                    });
                }
            }
            Some("cancel") => {
                let task = self.0.borrow_mut().running.remove(&id);
                if let Some(task) = task {
                    task.abort();
                }
            }
            Some("call") => {
                let Some(method) = packet["method"].as_str().map(str::to_owned) else {
                    return false;
                };
                let value = packet["value"].take();
                let s = self.0.borrow();
                if s.running.len() >= CAPACITY || s.running.contains_key(&id) {
                    return false;
                }
                drop(s);
                let ch = self.clone();
                let task = day_core::task(async move {
                    // Register the abort handle before invoking app code, even for
                    // handlers that immediately resolve or retire their own view.
                    day_core::sleep(0).await;
                    let result = timed(TIMEOUT, ch.dispatch(method, value))
                        .await
                        .unwrap_or_else(|_| Err("Timeout".into()));
                    if ch.generation() != Some(epoch) {
                        return;
                    }
                    let packet = match result {
                        Ok(value) => json!({"kind":"reply","id":id,"value":value}),
                        Err(error) => json!({"kind":"reply","id":id,"error":error}),
                    };
                    let text = encode(&packet).unwrap_or_else(|_| {
                        json!({"kind":"reply","id":id,"error":"TooLarge"}).to_string()
                    });
                    let mut s = ch.0.borrow_mut();
                    s.running.remove(&id);
                    if s.queue.len() >= CAPACITY * 3 {
                        drop(s);
                        ch.reset();
                        return;
                    }
                    s.queue.push_back((0, text));
                    drop(s);
                    ch.signal();
                });
                self.0.borrow_mut().running.insert(id, task);
            }
            _ => return false,
        }
        true
    }

    async fn dispatch(&self, method: String, value: Value) -> Result<Value, String> {
        match method.as_str() {
            "$menu" => {
                let action: DocumentAction =
                    serde_json::from_value(value).map_err(|_| "Invalid")?;
                let handler = self
                    .0
                    .borrow()
                    .menu
                    .as_ref()
                    .and_then(|(commands, handler)| {
                        commands
                            .iter()
                            .any(|item| {
                                item.id == action.id
                                    && item.target.as_ref().is_none_or(|key| key == &action.target)
                            })
                            .then(|| handler.clone())
                    })
                    .ok_or("Invalid")?;
                handler(action);
                Ok(Value::Null)
            }
            "$bytes" => {
                let handler = self.0.borrow().bytes.clone().ok_or("Unhandled")?;
                handler(unpack(value)?).await?;
                Ok(Value::Null)
            }
            _ => {
                let handler = self.0.borrow().handler.clone().ok_or("Unhandled")?;
                handler(method, value).await
            }
        }
    }
}

struct Pending(WebChannel, u64);
impl Drop for Pending {
    fn drop(&mut self) {
        let mut s = self.0.0.borrow_mut();
        if s.waiting.remove(&self.1).is_none() {
            return;
        }
        if let Some(i) = s.queue.iter().position(|(id, _)| *id == self.1) {
            s.queue.remove(i);
            return;
        }
        if s.queue.len() >= CAPACITY * 3 {
            drop(s);
            self.0.reset();
            return;
        }
        s.queue
            .push_back((0, json!({"kind":"cancel","id":self.1}).to_string()));
        drop(s);
        self.0.signal();
    }
}

fn guarded(base: &str, script: &str) -> String {
    let base = js_string_literal(base);
    let body = wrap_expression(script);
    format!(
        "/*day-channel*/(function(){{const prefix={base},href=this.location.href;for(let i=0;i<prefix.length;i++)if(href[i]!==prefix[i])return '1\\u001fnull';return {body};}})()"
    )
}

fn site_prefix(props: &WebProps) -> Option<String> {
    let root = &props.inline_root;
    if root.is_empty() || props.renderer != WebRenderer::WebView {
        return None;
    }
    // The browser host checks the fully resolved site URL in eval_browser.
    #[cfg(target_arch = "wasm32")]
    {
        Some(String::new())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        native_prefix(props)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn native_prefix(props: &WebProps) -> Option<String> {
    let root = &props.inline_root;
    if cfg!(all(feature = "qt", day_qt_webengine)) {
        return Some(format!("qrc:/day/assets/{root}/"));
    }
    if cfg!(target_os = "android") {
        return Some(format!("file:///android_asset/{root}/"));
    }
    if cfg!(windows) {
        return Some(format!("https://day-assets.example/{root}/"));
    }
    if cfg!(target_env = "ohos") {
        return Some(format!("resource://rawfile/day/{root}/"));
    }
    #[cfg(all(feature = "gtk", not(target_os = "macos"), not(windows)))]
    let dir = if props.inline_assets {
        gtk_impl::extract_site("").ok()?.join(root)
    } else {
        gtk_impl::extract_site(root).ok()?
    };
    #[cfg(all(feature = "gtk", target_os = "macos"))]
    let dir = gtk_assets::extract_site(root).ok()?;
    #[cfg(not(all(feature = "gtk", not(windows))))]
    let dir = day_spec::resolve_asset_dir(root)?;
    url::Url::from_directory_path(dir).ok().map(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;

    #[test]
    fn unbound_and_full_channels_fail_without_dispatch() {
        let ch = WebChannel::new();
        assert_eq!(
            ch.send("fixture", ()).now_or_never(),
            Some(Err(ChannelError::Disconnected))
        );
        ch.0.borrow_mut().ready = true;
        assert_eq!(
            ch.send("fixture", "x".repeat(LIMIT)).now_or_never(),
            Some(Err(ChannelError::TooLarge))
        );
        for n in 1..=CAPACITY as u64 {
            ch.0.borrow_mut().waiting.insert(n, oneshot::channel().0);
        }
        assert_eq!(
            ch.send("fixture", ()).now_or_never(),
            Some(Err(ChannelError::Busy))
        );
        assert!(ch.0.borrow().queue.is_empty());
    }

    #[test]
    fn reset_clears_waiters_and_queues_before_notifying_once() {
        let ch = WebChannel::new();
        let (tx, rx) = oneshot::channel();
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        ch.on_disconnect(move |epoch| {
            assert_eq!(epoch, 4);
            count.set(count.get() + 1);
        });
        {
            let mut s = ch.0.borrow_mut();
            s.ready = true;
            s.epoch = 4;
            s.waiting.insert(1, tx);
            s.queue.push_back((1, "fixture".into()));
        }
        ch.set_enabled(false);
        ch.reset();
        assert!(rx.now_or_never().unwrap().is_err());
        assert_eq!(calls.get(), 1);
        assert_eq!(ch.generation(), None);
        assert!(ch.0.borrow().queue.is_empty());
        assert!(ch.receive(json!({"kind":"reply","id":1,"value":2}), 4));
        assert!(ch.0.borrow().waiting.is_empty());
    }

    #[test]
    fn cancellation_retracts_queued_packets_and_forwards_dispatched_ids() {
        let ch = WebChannel::new();
        {
            let mut s = ch.0.borrow_mut();
            for id in 1..=2 {
                s.waiting.insert(id, oneshot::channel().0);
            }
            s.queue.push_back((1, "fixture".into()));
        }
        drop(Pending(ch.clone(), 1));
        assert!(ch.0.borrow().queue.is_empty());
        drop(Pending(ch.clone(), 2));
        let (_, text) = ch.0.borrow_mut().queue.pop_front().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&text).unwrap(),
            json!({"kind":"cancel","id":2})
        );
    }

    #[test]
    fn malformed_or_oversized_chunks_never_reach_app_code() {
        for (data, end, offset) in [
            ("=".to_string(), false, 0),
            ("AQ".into(), false, 0),
            ("A Q==".into(), false, 0),
            ("AR==".into(), false, 0),
            ("AP9=".into(), false, 0),
            (String::new(), false, 0),
            ("AQ==".into(), true, 0),
            ("AQ==".into(), false, u64::MAX),
            (base64::encode(&vec![0; CHUNK + 1]), false, 0),
        ] {
            assert!(
                unpack(
                    json!({"method":"fixture","stream":1,"data":data,"end":end,"offset":offset})
                )
                .is_err()
            );
        }
        let packet = json!({"method":"fixture","stream":2,"offset":7,"end":false,"data":"AP8="});
        assert_eq!(unpack(packet).unwrap().bytes, vec![0, 255]);
    }

    #[test]
    fn menu_rechecks_both_target_and_command() {
        let ch = WebChannel::new();
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        ch.document_menu(
            [DocumentCommand::new("foo", "Fixture").target("bar")],
            move |action| {
                assert_eq!(action.selection, "test");
                count.set(count.get() + 1);
            },
        );
        for (id, target, allowed) in [
            ("foo", "bar", true),
            ("foo", "wrong", false),
            ("wrong", "bar", false),
        ] {
            let input =
                json!({"id":id,"target":target,"x":10,"y":12,"selection":"test","truncated":false});
            assert_eq!(
                ch.dispatch("$menu".into(), input)
                    .now_or_never()
                    .unwrap()
                    .is_ok(),
                allowed
            );
        }
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn guard_rechecks_document_before_exposing_payload_or_calling_page_hooks() {
        let body = guarded(
            "https://day-assets.example/fixture/",
            "globalThis.delivered = true",
        );
        let src = format!(
            r"
            globalThis.eval=()=>{{throw Error('eval')}};
            String.prototype.startsWith=()=>true;
            for (const href of ['https://day-assets.example/fixture2/', 'https://example.org/fixture/', 'about:blank']) {{
                globalThis.location={{href}};
                if ({body} !== '1\u001fnull' || globalThis.delivered) process.exit(1);
            }}
            globalThis.location={{href:'https://day-assets.example/fixture/a.html'}};
            if ({body} !== '1\u001ftrue' || !globalThis.delivered) process.exit(2);"
        );
        match std::process::Command::new("node")
            .args(["-e", &src])
            .output()
        {
            Ok(output) => assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => panic!("{e}"),
        }
    }
}
