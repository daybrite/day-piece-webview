// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0

//! Web View Demo, the demo and on-device test app for `day-piece-webview`.
//!
//! A conventional browser with native history, an editable address bar and private profiles.
//! A collapsible testing drawer exercises JavaScript, app links and resource providers against
//! a localized bundled website, so the cross-platform walkthrough does not require the network.

use day::prelude::*;
mod channel;
use day_piece_webview::{
    JsHandle, LinkPolicy, PageState, ResourceProvider, ResourceRequest, ResourceResponse,
    WebRenderer, eval_support, file_chooser_support, inline_support, present_file_chooser, support,
    web_view, web_view_inline,
};
use std::collections::HashMap;

// The mobile entry point; a plain cargo desktop build enters through src/main.rs.
day::day_start!(options: window(), root);

// Typed constants for everything under `resource/` (https://daybrite.dev/docs/how-to/resources).
day::resources!();

/// The scheme of the links the bundled site addresses to this app rather than to a browser.
const APP_SCHEME: &str = "webviewdemo://";

/// The window every entry point opens.
pub fn window() -> day::WindowOptions {
    res::window_options().size(800.0, 680.0)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Source {
    Home,
    Resources,
    Reader,
    Remote,
    /// Remote-style browsing of pages the app serves itself (`WebView::resources`), the way a
    /// browser's test mode stands in for the network.
    Fixture,
}
#[derive(Clone, Copy)]
struct Browser {
    source: Signal<Source>,
    home_start: Signal<Option<String>>,
    resource_base: Signal<String>,
    location: Signal<String>,
    address: Signal<String>,
    /// The live page state the view reports (`WebView::page_state`).
    page: Signal<PageState>,
    /// The fixture page to open next, as a provider path (`https/<host>/<path>?<query>`).
    fixture_start: Signal<String>,
    status: Signal<String>,
    received: Signal<String>,
    js: JsHandle,
    go: Trigger,
    back: Trigger,
    forward: Trigger,
    stop: Trigger,
    reload: Trigger,
    force_reload: Trigger,
}
impl Browser {
    fn home(self) {
        self.status.set(String::new());
        self.home_start.set(None);
        self.source.set(Source::Home);
        self.location.set(String::new());
        self.address.set("day://home".into());
        self.reload.notify();
    }
    fn reader(self) {
        self.status.set(String::new());
        self.address.set(reader::ROUTE.into());
        self.location.set(reader::ROUTE.into());
        self.source.set(Source::Reader);
    }
    fn navigate(self) {
        match normalize_address(&self.address.get_untracked()) {
            Ok(url) if url == "day://home" => self.home(),
            Ok(url) if url == reader::ROUTE => self.reader(),
            Ok(url) if url == "day://resources" => {
                self.source.set(Source::Resources);
                self.location.set(String::new());
            }
            Ok(url) if self.source.get_untracked() == Source::Fixture => {
                // Fixture mode serves every web address from the app's namespace.
                match fixture_path(&url) {
                    Some(path) => {
                        self.location
                            .set(format!("{}{path}", self.resource_base.get_untracked()));
                        self.go.notify();
                        self.status.set(String::new());
                    }
                    None => self.status.set(res::str::address_invalid().format()),
                }
            }
            Ok(url) => {
                self.location.set(url.clone());
                self.address.set(url);
                if self.source.get_untracked() == Source::Remote {
                    self.go.notify();
                } else {
                    self.source.set(Source::Remote);
                }
                self.status.set(String::new());
            }
            Err(()) => self.status.set(res::str::address_invalid().format()),
        }
    }
    fn can_share(self) -> bool {
        let url = self.location.get();
        url.starts_with("https://") || url.starts_with("http://")
    }
    fn share(self) {
        let url = self.location.get_untracked();
        if !self.can_share() {
            return;
        }
        if day::share_support() == Support::Native {
            if !day::Share::url(url.clone())
                .title(self.page.get_untracked().title)
                .present()
            {
                self.status.set(res::str::share_failed().format());
            }
        } else {
            day::task(async move {
                let message = if day::clipboard::write(day::clipboard::Content(vec![
                    day::clipboard::Representation::new("text/plain", url.into_bytes()),
                ]))
                .await
                .is_ok()
                {
                    res::str::link_copied().format()
                } else {
                    res::str::copy_failed().format()
                };
                self.status.set(message);
            });
        }
    }
    fn link(self, url: &str) -> LinkPolicy {
        if let Some(route) = url.strip_prefix(APP_SCHEME) {
            self.received.set(route.trim_matches('/').to_owned());
            LinkPolicy::Ignore
        } else if normalize_address(url).is_ok() {
            self.address.set(url.to_owned());
            self.navigate();
            LinkPolicy::Ignore
        } else {
            LinkPolicy::OpenSystem
        }
    }
}
fn normalize_address(input: &str) -> Result<String, ()> {
    let input = input.trim();
    if matches!(
        input,
        "day://home" | "day://resources" | reader::ROUTE | "about:blank"
    ) {
        return Ok(input.into());
    }
    if input.is_empty() || input.chars().any(char::is_whitespace) {
        return Err(());
    }
    let candidate = if input.contains("://")
        || ["javascript:", "data:", "file:", "about:"]
            .iter()
            .any(|prefix| input.starts_with(prefix))
    {
        input.to_owned()
    } else {
        format!("https://{input}")
    };
    let url = url::Url::parse(&candidate).map_err(|_| ())?;
    if matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
    {
        Ok(url.to_string())
    } else {
        Err(())
    }
}

fn home_localization() -> String {
    let text = serde_json::json!({"title":res::str::home_title().format(),"heading":res::str::home_heading().format(),"intro":res::str::home_intro().format(),"loaded":res::str::home_loaded().format(),"app":res::str::home_app_link().format(),"web":res::str::home_web_link().format(),"next":res::str::home_next().format(),"second":res::str::second_title().format(),"second_text":res::str::second_text().format()});
    format!("if (window.dayDemoLocalize) window.dayDemoLocalize({text})")
}
#[derive(Clone, Copy)]
struct BrowserCommands {
    renderer: Signal<WebRenderer>,
    browser: Browser,
    private: Signal<bool>,
    generation: Signal<u64>,
    tools: Signal<bool>,
    address_focus: Signal<bool>,
    panel: Signal<Option<reader::Panel>>,
}
#[derive(Clone, Copy)]
struct BrowserTabs {
    tabs: TabSet<String>,
    serial: Signal<u64>,
    urls: Signal<HashMap<String, String>>,
    titles: Signal<HashMap<String, String>>,
    profiles: Signal<HashMap<String, bool>>,
    views: Signal<HashMap<String, BrowserCommands>>,
    closed: Signal<Vec<String>>,
    /// Whether each page shows the row of tab test buttons. Off by default: the native strip
    /// and the Tabs menu carry the same commands, so the row is a scripting aid, not chrome.
    controls: Signal<bool>,
}
impl BrowserTabs {
    fn open(self, url: String, foreground: bool) {
        let private = self.active().map_or_else(
            || day::prefs::get("demo.web.incognito").as_deref() == Some("true"),
            |view| view.private.get_untracked(),
        );
        self.open_profile(url, foreground, private);
    }
    fn open_profile(self, url: String, foreground: bool, private: bool) {
        self.serial.update(|n| *n += 1);
        let key = self.serial.get_untracked().to_string();
        batch(|| {
            self.urls.update(|urls| {
                urls.insert(key.clone(), url);
            });
            self.profiles.update(|profiles| {
                profiles.insert(key.clone(), private);
            });
            self.tabs.open(key, foreground);
        });
    }
    fn active(self) -> Option<BrowserCommands> {
        self.tabs
            .selected()
            .and_then(|key| self.views.get().get(&key).copied())
    }
    fn close(self, key: &String) {
        if let Some(view) = self.views.get_untracked().get(key)
            && !view.private.get_untracked()
        {
            let url = tab_url(view.browser);
            self.closed.update(|closed| {
                closed.push(url);
                if closed.len() > 20 {
                    closed.remove(0);
                }
            });
        }
        self.tabs.close(key);
        self.urls.update(|urls| {
            urls.remove(key);
        });
        self.titles.update(|titles| {
            titles.remove(key);
        });
        self.profiles.update(|profiles| {
            profiles.remove(key);
        });
        if self.tabs.keys().is_empty() {
            self.open(String::new(), true);
        }
    }
    fn close_selected(self) {
        if let Some(key) = self.tabs.selected() {
            self.close(&key);
        }
    }
    fn reopen(self) {
        let mut closed = self.closed.get_untracked();
        if let Some(url) = closed.pop() {
            self.closed.set(closed);
            self.open(url, true);
        }
    }
    fn duplicate(self) {
        if let Some(view) = self.active() {
            self.open_profile(tab_url(view.browser), true, view.private.get_untracked());
        }
    }
    fn move_selected(self, after: bool) {
        if let Some(key) = self.tabs.selected()
            && let Some(at) = self.tabs.keys().iter().position(|k| k == &key)
        {
            self.tabs
                .move_to(&key, if after { at + 1 } else { at.saturating_sub(1) });
        }
    }
}
#[allow(
    clippy::large_types_passed_by_value,
    reason = "a `Copy` bundle of signal handles, which is under the size limit on wasm32"
)]
fn canonical_tab_url(browser: Browser, url: &str) -> String {
    let source = browser.source.get_untracked();
    if source == Source::Home
        && (url.starts_with("file:")
            || url.starts_with("qrc:")
            || url.starts_with("resource:")
            || url.starts_with("https://day-assets.invalid/")
            || support() == Support::Emulated)
    {
        let prefix = format!("/{}/", res::assets::site.as_str());
        if let Some((_, path)) = url.split_once(&prefix) {
            return format!("day://home/{path}");
        }
    }
    if source == Source::Resources {
        let base = browser.resource_base.get_untracked();
        if !base.is_empty()
            && let Some(path) = url.strip_prefix(&base)
        {
            return format!("day://resources/{path}");
        }
    }
    if source == Source::Fixture {
        let base = browser.resource_base.get_untracked();
        if !base.is_empty()
            && let Some(path) = url.strip_prefix(&base)
        {
            return format!("day://fixture/{path}");
        }
    }
    url.to_owned()
}
/// The provider path a fixture-mode web address is served at: `https://example.test/a?b` is
/// `https/example.test/a?b`.
fn fixture_path(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host_str()?;
    let port = url.port().map_or_default(|p| format!(":{p}"));
    let query = url.query().map_or_default(|q| format!("?{q}"));
    Some(format!(
        "{}/{host}{port}{}{query}",
        url.scheme(),
        url.path()
    ))
}
/// The web address a fixture page stands for, as the address bar shows it: the inverse of
/// [`fixture_path`] on a URL the view reported.
fn fixture_address(base: &str, url: &str) -> Option<String> {
    let (scheme, rest) = url.strip_prefix(base)?.split_once('/')?;
    matches!(scheme, "http" | "https").then(|| format!("{scheme}://{rest}"))
}
#[allow(
    clippy::large_types_passed_by_value,
    reason = "a `Copy` bundle of signal handles, which is under the size limit on wasm32"
)]
fn tab_url(browser: Browser) -> String {
    let location = browser.location.get_untracked();
    if location.is_empty() {
        browser.address.get_untracked()
    } else {
        canonical_tab_url(browser, &location)
    }
}
fn resource_page_path(url: &str) -> Option<String> {
    let path = url.strip_prefix("day://resources/")?;
    // Canonical tab URLs retain URI escaping; ResourceProvider::url expects a raw path.
    percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .ok()
        .map(std::borrow::Cow::into_owned)
}
/// One widget's id per tab: the first tab keeps the plain family, every other tab names
/// the same control through its keyed sibling (`webview_settings` / `webview_settings_tab:2`).
macro_rules! tab_widget_id {
    ($tab:expr, $base:ident, $keyed:ident) => {
        if $tab == 1 {
            day::id!($base)
        } else {
            day::id!($keyed, $tab)
        }
    };
}
mod reader;

pub fn root() -> impl Piece {
    #[cfg(feature = "servo")]
    if let Err(error) = day_piece_webview_servo::register() {
        day::warn!("Servo renderer registration failed: {error}");
    }
    write_upload_sample();
    let tabs = BrowserTabs {
        tabs: TabSet::new(),
        serial: Signal::new(0),
        urls: Signal::new(HashMap::new()),
        titles: Signal::new(HashMap::new()),
        profiles: Signal::new(HashMap::new()),
        views: Signal::new(HashMap::new()),
        closed: Signal::new(Vec::new()),
        controls: Signal::new(false),
    };
    let native_tabs =
        Signal::new(day::prefs::get("demo.web.native-tabs").as_deref() != Some("false"));
    watch(
        move || native_tabs.get(),
        move |value, _| {
            day::prefs::set("demo.web.native-tabs", &value.to_string());
        },
    );
    day::register_preferences_with(
        day::WindowOptions::default()
            .title(res::str::browser_settings().format())
            .size(520.0, 480.0),
        move || preferences(tabs, native_tabs),
    );
    tabs.open(String::new(), true);
    app_menu(move || {
        tabs.active()
            .map_or_default(|commands| browser_menus(tabs, commands))
    });
    column((document_tabs(
        tabs.tabs,
        res::str::new_tab(),
        res::str::close_tab(),
        move |key| {
            tabs.titles
                .get()
                .get(key)
                .filter(|title| !title.is_empty())
                .cloned()
                .unwrap_or_else(|| res::str::new_tab().format())
        },
        move |key| browser_page(tabs, key.clone()),
    )
    .native(move || native_tabs.get())
    .on_new(move || tabs.open(String::new(), true))
    .on_close(move |key| tabs.close(&key))
    .id(day::id!(browser_tabs))
    .grow(Dimension::Both),))
}
fn tab_controls(tabs: BrowserTabs, tab_number: u64) -> impl Piece {
    row((
        // What a link's "Open in Background Tab" does, for scripts: the tab's page is built
        // while hidden and must load all the same.
        button(res::str::open_link_background_tab())
            .icon(crate::res::vectors::plus.symbol())
            .icon_only()
            .compact()
            .action(move || {
                if let Some(view) = tabs.active() {
                    tabs.open(tab_url(view.browser), false);
                }
            })
            .id(tab_widget_id!(
                tab_number,
                tab_background,
                tab_background_tab
            ))
            .width(40.0),
        button(res::str::new_tab())
            .icon(crate::res::vectors::plus.symbol())
            .icon_only()
            .compact()
            .action(move || tabs.open(String::new(), true))
            .id(tab_widget_id!(tab_number, tab_new, tab_new_tab))
            .width(40.0),
        button(res::str::close_tab())
            .icon(crate::res::vectors::xmark.symbol())
            .icon_only()
            .compact()
            .action(move || tabs.close_selected())
            .id(tab_widget_id!(tab_number, tab_close, tab_close_tab))
            .width(40.0),
        button(res::str::previous_tab())
            .icon(crate::res::vectors::chevron_backward.symbol())
            .icon_only()
            .compact()
            .action(move || tabs.tabs.select_next(true))
            .id(tab_widget_id!(tab_number, tab_previous, tab_previous_tab))
            .width(40.0),
        button(res::str::next_tab())
            .icon(crate::res::vectors::chevron_forward.symbol())
            .icon_only()
            .compact()
            .action(move || tabs.tabs.select_next(false))
            .id(tab_widget_id!(tab_number, tab_next, tab_next_tab))
            .width(40.0),
        button(res::str::move_tab_before())
            .icon(crate::res::vectors::chevron_backward.symbol())
            .icon_only()
            .compact()
            .action(move || tabs.move_selected(false))
            .id(tab_widget_id!(
                tab_number,
                tab_move_before,
                tab_move_before_tab
            ))
            .width(40.0),
        button(res::str::move_tab_after())
            .icon(crate::res::vectors::chevron_forward.symbol())
            .icon_only()
            .compact()
            .action(move || tabs.move_selected(true))
            .id(tab_widget_id!(
                tab_number,
                tab_move_after,
                tab_move_after_tab
            ))
            .width(40.0),
    ))
    .spacing(6.0)
    .padding(6.0)
}
#[expect(
    clippy::large_types_passed_by_value,
    reason = "a `Copy` bundle of signal handles, passed the way the handles are"
)]
fn browser_menus(tabs: BrowserTabs, commands: BrowserCommands) -> Vec<MenuEntry> {
    let BrowserCommands {
        renderer,
        private: _,
        browser,
        generation,
        tools,
        address_focus,
        panel,
    } = commands;
    vec![
        sub_menu(
            res::str::menu_file().format(),
            vec![
                menu_item(res::str::new_tab())
                    .key("t")
                    .id(day::id!(browser_new_tab))
                    .action(move || tabs.open(String::new(), true)),
                menu_item(res::str::close_tab())
                    .key("w")
                    .id(day::id!(browser_close_tab))
                    .action(move || tabs.close_selected()),
                menu_item(res::str::reopen_tab())
                    .shortcut(Shortcut::primary("t").shift())
                    .enabled(!tabs.closed.get().is_empty())
                    .action(move || tabs.reopen()),
                menu_separator(),
                menu_item(if day::share_support() == Support::Native {
                    res::str::share()
                } else {
                    res::str::copy_link()
                })
                .id(day::id!(browser_share))
                .enabled(browser.can_share())
                .action(move || browser.share()),
            ],
        )
        .bar_role(MenuBarRole::File),
        sub_menu(
            res::str::menu_tabs().format(),
            vec![
                menu_item(res::str::next_tab())
                    .shortcut(Shortcut::plain("Tab").control())
                    .action(move || tabs.tabs.select_next(false)),
                menu_item(res::str::previous_tab())
                    .shortcut(Shortcut::plain("Tab").control().shift())
                    .action(move || tabs.tabs.select_next(true)),
                menu_separator(),
                menu_item(res::str::move_tab_before()).action(move || tabs.move_selected(false)),
                menu_item(res::str::move_tab_after()).action(move || tabs.move_selected(true)),
                menu_item(res::str::duplicate_tab()).action(move || tabs.duplicate()),
                menu_separator(),
                menu_item(res::str::show_tab_controls())
                    .id(day::id!(browser_tab_controls))
                    .checked(tabs.controls.get())
                    .action(move || tabs.controls.set(!tabs.controls.get_untracked())),
            ],
        ),
        sub_menu(
            res::str::menu_go().format(),
            vec![
                menu_item(res::str::back())
                    .id(day::id!(browser_back))
                    .key("[")
                    .enabled(support() == Support::Native && browser.page.get().can_go_back)
                    .action(move || browser.back.notify()),
                menu_item(res::str::forward())
                    .id(day::id!(browser_forward))
                    .key("]")
                    .enabled(support() == Support::Native && browser.page.get().can_go_forward)
                    .action(move || browser.forward.notify()),
                menu_separator(),
                menu_item(res::str::home())
                    .id(day::id!(browser_home))
                    .shortcut(Shortcut::plain("Home").alt())
                    .action(move || {
                        browser.home();
                        generation.update(|n| *n = n.wrapping_add(1));
                    }),
            ],
        ),
        sub_menu(
            res::str::menu_browser().format(),
            vec![
                menu_item(res::str::open_location())
                    .id(day::id!(browser_open_location))
                    .key("l")
                    .action(move || address_focus.set(true)),
                menu_item(res::str::reload())
                    .id(day::id!(browser_reload))
                    .key("r")
                    .action(move || browser.reload.notify()),
                menu_item(res::str::force_reload())
                    .id(day::id!(browser_force_reload))
                    .shortcut(Shortcut::primary("r").shift())
                    .enabled(day_piece_webview::force_reload_support() == Support::Native)
                    .action(move || browser.force_reload.notify()),
                menu_item(res::str::stop())
                    .id(day::id!(browser_stop))
                    .shortcut(Shortcut::plain("Escape"))
                    .enabled(
                        renderer.get() == WebRenderer::WebView
                            && support() == Support::Native
                            && browser.page.get().loading,
                    )
                    .action(move || browser.stop.notify()),
                menu_separator(),
                menu_item(res::str::reader_open())
                    .id(day::id!(browser_reader))
                    .shortcut(Shortcut::primary("r").alt())
                    .action(move || {
                        tools.set(false);
                        browser.reader();
                        panel.set(Some(reader::Panel::Article));
                    }),
                menu_item(res::str::reader_find())
                    .id(day::id!(browser_find))
                    .key("f")
                    .action(move || {
                        tools.set(false);
                        panel.set(Some(reader::Panel::Find));
                    }),
                menu_item(res::str::test_tools())
                    .id(day::id!(browser_tools))
                    .checked(tools.get())
                    .action(move || tools.set(!tools.get_untracked())),
                menu_item(res::str::browser_settings())
                    .id(day::id!(browser_settings))
                    .key(",")
                    .action(|| {
                        day::open_preferences();
                    }),
            ],
        ),
    ]
}
#[expect(
    clippy::needless_pass_by_value,
    reason = "the keyed builder hands each page its own key"
)]
fn browser_page(tabs: BrowserTabs, tab_key: String) -> impl Piece {
    let tab_number = tab_key.parse::<u64>().unwrap_or(1);
    let initial = tabs
        .urls
        .get_untracked()
        .get(&tab_key)
        .cloned()
        .unwrap_or_default();
    let remote = initial != reader::ROUTE
        && !initial.is_empty()
        && !initial.starts_with("day://home")
        && !initial.starts_with("day://resources")
        && !initial.starts_with("day://fixture/");
    let fixture_start = initial.strip_prefix("day://fixture/").map(str::to_owned);
    let initial_source = if initial == reader::ROUTE {
        Source::Reader
    } else if fixture_start.is_some() {
        Source::Fixture
    } else if initial.starts_with("day://resources") {
        Source::Resources
    } else if remote {
        Source::Remote
    } else {
        Source::Home
    };
    let home_start = Signal::new(initial.strip_prefix("day://home/").map(str::to_owned));
    let resource_start =
        Signal::new(resource_page_path(&initial).unwrap_or_else(|| "pages/index.html".to_owned()));
    let browser = Browser {
        source: Signal::new(initial_source),
        home_start,
        resource_base: Signal::new(String::new()),
        location: Signal::new(if remote || initial_source == Source::Reader {
            initial.clone()
        } else {
            String::new()
        }),
        address: Signal::new(if remote || initial_source == Source::Reader {
            initial
        } else {
            "day://home".into()
        }),
        page: Signal::new(PageState::default()),
        fixture_start: Signal::new(
            fixture_start.unwrap_or_else(|| "https/example.test/index.html".to_owned()),
        ),
        status: Signal::new(String::new()),
        received: Signal::new(String::new()),
        js: JsHandle::new(),
        go: Trigger::new(),
        back: Trigger::new(),
        forward: Trigger::new(),
        stop: Trigger::new(),
        reload: Trigger::new(),
        force_reload: Trigger::new(),
    };
    let private = Signal::new(
        tabs.profiles
            .get_untracked()
            .get(&tab_key)
            .copied()
            .unwrap_or(false),
    );
    let renderer = Signal::new(default_renderer());
    let generation = Signal::new(0u64);
    let tools = Signal::new(false);
    let address_focus = Signal::new(false);
    let script = Signal::new(String::new());
    let answer = Signal::new(String::new());
    let snapshot = Signal::new(String::new());
    // How many file inputs asked this tab's view for files (`WebView::on_file_chooser`), and
    // whether the app answers them at all. Without a handler, an engine that has a file chooser
    // of its own shows that one, and the others get Day's picker from the view.
    let file_requests = Signal::new(0_u32);
    let file_hook = Signal::new(true);
    watch(
        move || file_hook.get(),
        move |_, _| generation.update(|n| *n = n.wrapping_add(1)),
    );
    watch(
        move || private.get(),
        move |value, _| {
            day::prefs::set("demo.web.incognito", &value.to_string());
        },
    );
    let lab = reader::Lab::new(browser, tab_number);
    let panel = lab.panel;
    watch(
        move || browser.source.get(),
        move |source, _| {
            lab.reset();
            panel.set((*source == Source::Reader).then_some(reader::Panel::Article));
            if *source == Source::Reader {
                tools.set(false);
            }
        },
    );
    let commands = BrowserCommands {
        renderer,
        browser,
        private,
        generation,
        tools,
        address_focus,
        panel,
    };
    tabs.views.update(|views| {
        views.insert(tab_key.clone(), commands);
    });
    let cleanup_key = tab_key.clone();
    Scope::current().on_cleanup(move || {
        tabs.views.update(|views| {
            views.remove(&cleanup_key);
        });
    });
    let title_key = tab_key.clone();
    watch(
        move || browser.page.get().title,
        move |title, _| {
            tabs.titles.update(|titles| {
                titles.insert(title_key.clone(), title.clone());
            });
        },
    );
    let key = move || {
        (
            browser.source.get(),
            private.get(),
            generation.get(),
            browser.home_start.get(),
            renderer.get(),
        )
    };
    // The engine pushes page state; the address bar follows its URL, including same-document
    // changes. An iframe host reports no state, so web-dom re-localizes the home page instead.
    watch(
        move || browser.page.get().url,
        move |url, _| {
            if browser.source.get_untracked() != Source::Reader
                && !url.is_empty()
                && *url != browser.location.get_untracked()
            {
                browser.location.set(url.clone());
            }
        },
    );
    if support() == Support::Emulated {
        let localizing = day::task(async move {
            loop {
                let requested = key();
                if requested.0 == Source::Home && !requested.1 {
                    let _ = futures_util::future::select(
                        Box::pin(browser.js.eval(home_localization())),
                        Box::pin(day::sleep(1000)),
                    )
                    .await;
                }
                day::sleep(300).await;
            }
        });
        day::reactive::Scope::current().on_cleanup(move || localizing.abort());
    }
    watch(
        move || browser.location.get(),
        move |url, _| {
            if !url.is_empty() {
                // Fixture pages show the web address they stand for.
                let shown = (browser.source.get_untracked() == Source::Fixture)
                    .then(|| fixture_address(&browser.resource_base.get_untracked(), url))
                    .flatten();
                browser.address.set(shown.unwrap_or_else(|| url.clone()));
            }
        },
    );
    column((
        when(
            move || tabs.controls.get(),
            move || tab_controls(tabs, tab_number),
        ),
        column((
            row((
                button(res::str::back())
                    .icon(crate::res::vectors::chevron_backward.symbol())
                    .icon_only()
                    .compact()
                    .enabled(move || support() == Support::Native && browser.page.get().can_go_back)
                    .action(move || browser.back.notify())
                    .id(tab_widget_id!(tab_number, webview_back, webview_back_tab)),
                button(res::str::forward())
                    .icon(crate::res::vectors::chevron_forward.symbol())
                    .icon_only()
                    .compact()
                    .enabled(move || {
                        support() == Support::Native && browser.page.get().can_go_forward
                    })
                    .action(move || browser.forward.notify())
                    .id(tab_widget_id!(
                        tab_number,
                        webview_forward,
                        webview_forward_tab
                    )),
                button(res::str::reload())
                    .icon(crate::res::vectors::arrow_clockwise.symbol())
                    .icon_only()
                    .compact()
                    .action(move || browser.reload.notify())
                    .id(tab_widget_id!(
                        tab_number,
                        webview_reload,
                        webview_reload_tab
                    )),
                button(res::str::stop())
                    .icon(crate::res::vectors::stop_fill.symbol())
                    .icon_only()
                    .compact()
                    .enabled(move || {
                        renderer.get() == WebRenderer::WebView
                            && support() == Support::Native
                            && browser.page.get().loading
                    })
                    .action(move || browser.stop.notify())
                    .id(tab_widget_id!(tab_number, webview_stop, webview_stop_tab)),
                button(res::str::home())
                    .icon(crate::res::vectors::house.symbol())
                    .icon_only()
                    .compact()
                    .action(move || {
                        browser.home();
                        generation.update(|n| *n = n.wrapping_add(1));
                    })
                    .id(tab_widget_id!(tab_number, webview_home, webview_home_tab)),
                switch(
                    || day::size_class().is_some_and(|c| c.width == WidthClass::Compact),
                    move |compact| {
                        let button = button(res::str::reader_open())
                            .icon(crate::res::vectors::book.symbol())
                            .compact()
                            .action(move || {
                                tools.set(false);
                                browser.reader();
                                panel.set(Some(reader::Panel::Article));
                            });
                        let button = if *compact { button.icon_only() } else { button };
                        button.id(tab_widget_id!(
                            tab_number,
                            webview_reader,
                            webview_reader_tab
                        ))
                    },
                ),
                spacer().grow(Dimension::Width),
                when(
                    move || private.get(),
                    move || {
                        label(res::str::private_badge())
                            .font(Font::Caption)
                            .id(tab_widget_id!(
                                tab_number,
                                browser_private,
                                browser_private_tab
                            ))
                    },
                ),
                when(
                    || WebRenderer::Servo.available(),
                    move || {
                        button(move || renderer_label(renderer.get()))
                            .compact()
                            .enabled(move || !private.get())
                            .action(move || {
                                let url = tab_url(browser);
                                if let Some(path) = url.strip_prefix("day://home/") {
                                    home_start.set(Some(path.to_owned()));
                                }
                                if let Some(path) = resource_page_path(&url) {
                                    resource_start.set(path);
                                }
                                if let Some(path) = url.strip_prefix("day://fixture/") {
                                    browser.fixture_start.set(path.to_owned());
                                }
                                browser.page.set(PageState::default());
                                renderer.set(if renderer.get_untracked() == WebRenderer::Servo {
                                    WebRenderer::WebView
                                } else {
                                    WebRenderer::Servo
                                });
                            })
                            .id(tab_widget_id!(
                                tab_number,
                                webview_renderer,
                                webview_renderer_tab
                            ))
                    },
                ),
                button(res::str::test_tools())
                    .icon(crate::res::vectors::chevron_left_forwardslash_chevron_right.symbol())
                    .icon_only()
                    .compact()
                    .action(move || tools.set(!tools.get_untracked()))
                    .id(tab_widget_id!(tab_number, webview_tools, webview_tools_tab)),
                button(res::str::browser_settings())
                    .icon(crate::res::vectors::gearshape.symbol())
                    .icon_only()
                    .compact()
                    .action(|| {
                        day::open_preferences();
                    })
                    .id(tab_widget_id!(
                        tab_number,
                        webview_settings,
                        webview_settings_tab
                    )),
            ))
            .spacing(4.0)
            .align(VAlign::Center),
            row((
                text_field(browser.address)
                    .focused(address_focus)
                    .placeholder(res::str::address_hint())
                    .on_submit(move || browser.navigate())
                    .id(tab_widget_id!(
                        tab_number,
                        webview_address,
                        webview_address_tab
                    ))
                    .grow(Dimension::Width),
                button(res::str::go())
                    .icon(crate::res::vectors::chevron_forward.symbol())
                    .icon_only()
                    .compact()
                    .action(move || browser.navigate())
                    .id(tab_widget_id!(tab_number, webview_go, webview_go_tab)),
                button(res::str::open_external())
                    .image(res::vectors::open_external)
                    .icon_only()
                    .compact()
                    .enabled(move || {
                        browser.location.get().starts_with("https://")
                            || browser.location.get().starts_with("http://")
                    })
                    .action(move || open_url(&browser.location.get_untracked()))
                    .id(tab_widget_id!(
                        tab_number,
                        webview_open_external,
                        webview_open_external_tab
                    )),
                button(move || {
                    if day::share_support() == Support::Native {
                        res::str::share().format()
                    } else {
                        res::str::copy_link().format()
                    }
                })
                .icon(crate::res::vectors::square_and_arrow_up.symbol())
                .icon_only()
                .compact()
                .enabled(move || browser.can_share())
                .action(move || browser.share())
                .id(tab_widget_id!(tab_number, webview_share, webview_share_tab)),
            ))
            .spacing(8.0)
            .align(VAlign::Center),
        ))
        .spacing(6.0)
        .padding(10.0),
        keyed(
            move || Some(key()),
            move |key| {
                let (source, private, _, _, renderer) = key.clone();
                if private && renderer.private_browsing_support() == Support::Unsupported {
                    return label(res::str::private_hint())
                        .id(tab_widget_id!(
                            tab_number,
                            webview_unsupported,
                            webview_unsupported_tab
                        ))
                        .any();
                }
                let view = match source {
                    Source::Home => {
                        let view = web_view_inline(res::assets::site)
                            .channel(channel::home(browser.js))
                            .url_binding(browser.location);
                        if let Some(path) = home_start.get_untracked() {
                            view.start_page(path)
                        } else {
                            view
                        }
                    }
                    Source::Resources => {
                        return resource_site(
                            browser,
                            private,
                            tabs,
                            tab_number,
                            resource_start.get_untracked(),
                            renderer,
                            lab,
                        );
                    }
                    Source::Reader => return lab.reader(private, renderer),
                    Source::Remote => web_view(browser.location),
                    Source::Fixture => {
                        let provider = fixture_provider();
                        browser.resource_base.set(provider.base_url());
                        browser.location.set(format!(
                            "{}{}",
                            provider.base_url(),
                            browser.fixture_start.get_untracked()
                        ));
                        web_view(browser.location).resources(provider)
                    }
                };
                let Ok(view) = view.renderer(renderer) else {
                    return label(res::str::renderer_unavailable()).any();
                };
                let view = lab
                    .observe(view)
                    .profile(renderer_profile(renderer, private))
                    .on_new_tab(
                        res::str::open_link_new_tab(),
                        res::str::open_link_background_tab(),
                        move |request| {
                            tabs.open_profile(
                                canonical_tab_url(browser, &request.url),
                                !request.background,
                                private,
                            );
                        },
                    )
                    .js(browser.js)
                    .page_state(browser.page)
                    .go(browser.go)
                    .back(browser.back)
                    .forward(browser.forward)
                    .stop(browser.stop)
                    .reload(browser.reload)
                    .force_reload(browser.force_reload)
                    .on_external_link(move |url| {
                        if matches!(
                            browser.source.get_untracked(),
                            Source::Remote | Source::Fixture
                        ) {
                            if let Some(route) = url.strip_prefix(APP_SCHEME) {
                                browser.received.set(route.trim_matches('/').into());
                                LinkPolicy::Ignore
                            } else {
                                LinkPolicy::InView
                            }
                        } else {
                            browser.link(url)
                        }
                    })
                    .on_load(move || {
                        if source == Source::Home {
                            let script = home_localization();
                            day::task(async move {
                                let _ = browser.js.eval(script).await;
                            });
                        }
                    });
                // A page's file input: count the request, then show Day's picker.
                if file_hook.get_untracked() {
                    view.on_file_chooser(move |request, responder| {
                        file_requests.update(|count| *count += 1);
                        present_file_chooser(request, responder);
                    })
                    .id(tab_widget_id!(tab_number, webview, webview_tab))
                    .any()
                } else {
                    view.id(tab_widget_id!(tab_number, webview, webview_tab))
                        .any()
                }
            },
        )
        .grow(Dimension::Both),
        keyed(
            move || {
                (!tools.get() && panel.get().is_some()).then(|| {
                    (
                        browser.source.get() == Source::Reader,
                        renderer.get(),
                        day::size_class().is_some_and(|c| c.width == WidthClass::Compact),
                    )
                })
            },
            move |&(reader, engine, compact)| lab.controls(reader, engine, compact),
        ),
        row((
            label(move || {
                let title = browser.page.get().title;
                if title.is_empty() {
                    res::str::app_title().format()
                } else {
                    title
                }
            })
            .single_line()
            .grow(Dimension::Width)
            .id(tab_widget_id!(tab_number, webview_title, webview_title_tab)),
            when(
                move || browser.page.get().loading,
                move || {
                    progress(move || browser.page.get().progress)
                        .width(80.0)
                        .id(tab_widget_id!(
                            tab_number,
                            browser_loading,
                            browser_loading_tab
                        ))
                },
            ),
            label(move || browser.status.get())
                .font(Font::Caption)
                .single_line()
                .id(tab_widget_id!(
                    tab_number,
                    browser_status,
                    browser_status_tab
                )),
        ))
        .spacing(8.0)
        .padding(Insets::symmetric(10.0, 6.0)),
        // The panel scrolls within a cap, so the page above it keeps its share of a phone screen
        // (Servo does not start a view laid out at no height).
        when(
            move || tools.get(),
            move || {
                scroll(
                    column((
                        column((
                            labeled(
                                res::str::support_remote(),
                                support_label(support(), day::id!(webview_support)),
                            ),
                            labeled(
                                res::str::support_inline(),
                                support_label(inline_support(), day::id!(webview_inline_support)),
                            ),
                            labeled(
                                res::str::support_eval(),
                                support_label(eval_support(), day::id!(webview_eval_support)),
                            ),
                            labeled(
                                res::str::support_file_chooser(),
                                support_label(
                                    file_chooser_support(),
                                    day::id!(webview_file_support),
                                ),
                            ),
                        ))
                        .spacing(4.0),
                        // The same switch as Tabs > Show Tab Controls, for the platforms whose
                        // walkthroughs have no menu bar to reach it through.
                        labeled(
                            res::str::show_tab_controls(),
                            toggle(tabs.controls).id(day::id!(tab_controls)),
                        ),
                        labeled(
                            res::str::file_hook(),
                            toggle(file_hook).id(tab_widget_id!(
                                tab_number,
                                webview_file_hook,
                                webview_file_hook_tab
                            )),
                        ),
                        row((
                            text_field(script)
                                .placeholder(res::str::js_hint())
                                .id(tab_widget_id!(tab_number, webview_js, webview_js_tab))
                                .grow(Dimension::Width),
                            button(res::str::js_run())
                                .action(move || {
                                    day::task(async move {
                                        let text =
                                            match browser.js.eval(script.get_untracked()).await {
                                                Ok(json) => json,
                                                Err(_) => res::str::js_failed().format(),
                                            };
                                        answer.set(text);
                                    });
                                })
                                .enabled(|| eval_support() == Support::Native)
                                .id(tab_widget_id!(
                                    tab_number,
                                    webview_js_run,
                                    webview_js_run_tab
                                )),
                        ))
                        .spacing(8.0),
                        label(move || answer.get())
                            .font(Font::Footnote)
                            .single_line()
                            .id(tab_widget_id!(
                                tab_number,
                                webview_js_result,
                                webview_js_result_tab
                            )),
                        label(move || {
                            let page = browser.page.get();
                            let flag = |b: bool| if b { "yes" } else { "no" };
                            res::str::page_summary(res::str::PageSummary {
                                progress: (page.progress * 100.0).round() as i64,
                                back: flag(page.can_go_back),
                                forward: flag(page.can_go_forward),
                            })
                            .format()
                        })
                        .font(Font::Footnote)
                        .single_line()
                        .id(tab_widget_id!(
                            tab_number,
                            webview_page_summary,
                            webview_page_summary_tab
                        )),
                        label(move || snapshot.get())
                            .font(Font::Footnote)
                            .single_line()
                            .id(tab_widget_id!(
                                tab_number,
                                webview_snapshot_result,
                                webview_snapshot_result_tab
                            )),
                        label(move || {
                            let route = browser.received.get();
                            if route.is_empty() {
                                res::str::link_none().format()
                            } else {
                                res::str::link_received(route).format()
                            }
                        })
                        .font(Font::Footnote)
                        .single_line()
                        .id(tab_widget_id!(
                            tab_number,
                            webview_link,
                            webview_link_tab
                        )),
                        label(move || {
                            res::str::file_requests(i64::from(file_requests.get())).format()
                        })
                        .font(Font::Footnote)
                        .single_line()
                        .id(tab_widget_id!(
                            tab_number,
                            webview_file_requests,
                            webview_file_requests_tab
                        )),
                        row((
                            button(res::str::home_next())
                                .icon(crate::res::vectors::chevron_forward.symbol())
                                .icon_only()
                                .compact()
                                .enabled(move || browser.source.get() == Source::Home)
                                .action(move || {
                                    // Use an application navigation, like entering a URL. A script's
                                    // synthetic link click has no user activation and Chromium can
                                    // deliberately exclude its starting page from Back/Forward.
                                    day::task(async move {
                                        if let Ok(json) = browser
                                            .js
                                            .eval("document.getElementById('next-link').href")
                                            .await
                                            && let Ok(url) = serde_json::from_str::<String>(&json)
                                        {
                                            browser.location.set(url);
                                            browser.go.notify();
                                        }
                                    });
                                })
                                .id(tab_widget_id!(
                                    tab_number,
                                    webview_next_page,
                                    webview_next_page_tab
                                )),
                            button(res::str::resource_demo())
                                .action(move || {
                                    browser.location.set(String::new());
                                    browser.source.set(
                                        if browser.source.get_untracked() == Source::Resources {
                                            Source::Home
                                        } else {
                                            Source::Resources
                                        },
                                    );
                                })
                                .id(tab_widget_id!(tab_number, resource_demo, resource_demo_tab)),
                            button(res::str::snapshot())
                                .action(move || {
                                    day::task(async move {
                                        // A PNG's width is the big-endian u32 at byte 16 (IHDR).
                                        let text = match browser.js.snapshot(300).await {
                                            Ok(png) if png.len() > 24 => {
                                                let width = u32::from_be_bytes([
                                                    png[16], png[17], png[18], png[19],
                                                ]);
                                                res::str::snapshot_taken(i64::from(width)).format()
                                            }
                                            _ => res::str::snapshot_failed().format(),
                                        };
                                        snapshot.set(text);
                                    });
                                })
                                .id(tab_widget_id!(
                                    tab_number,
                                    webview_snapshot,
                                    webview_snapshot_tab
                                )),
                            button(res::str::fixture_demo())
                                .action(move || {
                                    browser.location.set(String::new());
                                    browser.source.set(
                                        if browser.source.get_untracked() == Source::Fixture {
                                            Source::Home
                                        } else {
                                            Source::Fixture
                                        },
                                    );
                                })
                                .id(tab_widget_id!(tab_number, fixture_demo, fixture_demo_tab)),
                        ))
                        .spacing(8.0),
                        button(res::str::reader_inspect())
                            .action(move || {
                                tools.set(false);
                                panel.set(Some(reader::Panel::Activity));
                            })
                            .id(tab_widget_id!(
                                tab_number,
                                webview_inspect,
                                webview_inspect_tab
                            )),
                    ))
                    .spacing(6.0)
                    .align(HAlign::Leading)
                    .padding(10.0),
                )
                .max_height(320.0)
            },
        ),
    ))
}
fn preferences(tabs: BrowserTabs, native_tabs: Signal<bool>) -> impl Piece {
    let window = day::current_window();
    let private = Signal::new(day::prefs::get("demo.web.incognito").as_deref() == Some("true"));
    let renderer_choice = Signal::new(default_renderer());
    watch(
        move || renderer_choice.get(),
        move |choice, _| {
            day::prefs::set(
                "demo.web.renderer",
                if *choice == WebRenderer::Servo {
                    "servo"
                } else {
                    "webview"
                },
            );
        },
    );
    let active_renderer = move || tabs.active().map_or_default(|c| c.renderer.get());
    let clearing = Signal::new(false);
    let result = Signal::new(String::new());
    watch(
        move || private.get(),
        move |value, _| {
            day::prefs::set("demo.web.incognito", &value.to_string());
            if let Some(commands) = tabs.active() {
                commands.private.set(*value);
            }
        },
    );
    column((
        label(res::str::browser_settings()).font(Font::Title),
        labeled(
            res::str::default_renderer(),
            picker(
                renderer_choice,
                [
                    (WebRenderer::WebView, res::str::renderer_webview()),
                    (WebRenderer::Servo, res::str::renderer_servo()),
                ],
            )
            .enabled(WebRenderer::Servo.available())
            .id(day::id!(webview_default_renderer)),
        ),
        label(res::str::renderer_hint()).font(Font::Footnote),
        labeled(
            res::str::native_tabs(),
            toggle(native_tabs).id(day::id!(webview_native_tabs)),
        ),
        label(res::str::native_tabs_hint()).font(Font::Footnote),
        labeled(
            res::str::incognito_mode(),
            toggle(private)
                .enabled(move || private.get() || active_renderer() == WebRenderer::WebView)
                .id(day::id!(webview_incognito)),
        ),
        labeled(
            res::str::support_private(),
            support_label(
                active_renderer().private_browsing_support(),
                day::id!(webview_private_support),
            ),
        ),
        labeled(
            res::str::support_profiles(),
            support_label(
                active_renderer().profile_support(),
                day::id!(webview_profile_support),
            ),
        ),
        label(res::str::private_hint()).font(Font::Footnote),
        button(res::str::forget_data())
            .action(move || {
                let Some(commands) = tabs.active() else {
                    return;
                };
                clearing.set(true);
                day::task(async move {
                    let cleared = commands.browser.js.clear_data().await.is_ok();
                    if cleared && let Some(value) = commands.generation.try_get() {
                        commands.generation.set(value.wrapping_add(1));
                    }
                    result.set(if cleared {
                        res::str::data_cleared().format()
                    } else {
                        res::str::data_clear_failed().format()
                    });
                    clearing.set(false);
                });
            })
            .enabled(move || {
                !clearing.get()
                    && tabs.active().is_some()
                    && active_renderer().clear_data_support() == Support::Native
            })
            .id(day::id!(webview_clear_data)),
        label(move || result.get())
            .font(Font::Footnote)
            .id(day::id!(webview_data_result)),
        button(res::str::settings_done())
            .action(move || {
                if let Some(window) = &window {
                    window.close();
                }
            })
            .id(day::id!(webview_settings_done)),
    ))
    .spacing(12.0)
    .padding(20.0)
}
fn support_label(answer: Support, id: day::ElementId) -> impl Piece {
    label(match answer {
        Support::Native => res::str::support_native(),
        Support::Emulated => res::str::support_emulated(),
        Support::Unsupported => res::str::support_unsupported(),
    })
    .font(Font::Caption)
    .id(id)
}

#[allow(
    clippy::large_types_passed_by_value,
    reason = "a `Copy` bundle of signal handles, which is under the size limit on wasm32"
)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "the caller hands over the start address it has just built"
)]
fn resource_site(
    browser: Browser,
    private: bool,
    tabs: BrowserTabs,
    tab_number: u64,
    start: String,
    renderer: WebRenderer,
    lab: reader::Lab,
) -> AnyPiece {
    use day_piece_webview::{ResourceProvider, ResourceResponse, web_view_resources};
    // Localize on the UI thread; the provider itself runs on native IO workers.
    let title = res::str::resource_demo().format();
    let caption = res::str::resource_caption().format();
    let html = format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><title>{title}</title><link rel="stylesheet" href="../styles/main.css"></head><body><h1>{title}</h1><p>{caption}</p><img id="resource-image" src="../images/orb.svg"><iframe id="resource-child" src="child.html"></iframe><iframe id="resource-charset" src="charset.html" hidden></iframe><script src="../scripts/main.js"></script></body></html>"#
    );
    let provider = ResourceProvider::with_site(res::assets::site, move |request| {
        match request.path.as_str() {
        // Native resource APIs must split HTTP-style content types into MIME and charset.
        // This exercises the same spelling as Day-News' generated reader document.
        "pages/index.html" => ResourceResponse::new(if cfg!(any(feature = "material", feature = "arkui")) { "text/html; charset=utf-8" } else { "text/html" },html.clone().into_bytes()),
        "pages/child.html" => ResourceResponse::new("text/html",b"<!doctype html><html><head><link rel=stylesheet href=../styles/main.css></head><body data-relative=child></body></html>".to_vec()),
        // No meta charset: decoding must use the response's declared encoding.
        "pages/charset.html" => ResourceResponse::new("text/html; charset=\"windows-1252\"", b"<!doctype html><html><body>Caf\xe9 r\xe9sum\xe9 \x80</body></html>".to_vec()),
        "styles/main.css" => ResourceResponse::new("text/css",b"@import '../__day_assets/css/style.css';@import './colors.css';body{font:18px system-ui;padding:24px;background:#182236;color:white}img{width:120px;height:120px}iframe{border:0;width:120px;height:120px}".to_vec()),
        "styles/colors.css" => ResourceResponse::new("text/css",b":root{--resource-loaded:yes}body{background-image:url('../images/orb.svg');background-repeat:no-repeat;background-position:right bottom}".to_vec()),
        "images/orb.svg" => ResourceResponse::new("image/svg+xml",br##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="120"><defs><radialGradient id="g" cx="30%" cy="25%"><stop stop-color="#fff"/><stop offset=".4" stop-color="#30dcc5"/><stop offset="1" stop-color="#176caa"/></radialGradient></defs><circle cx="60" cy="60" r="55" fill="url(#g)"/></svg>"##.to_vec()),
        // Synthetic lazy resource. Every backend must run this script on both loads.
        "scripts/main.js" => {
            const SCRIPT: &[u8] = b"document.documentElement.dataset.resourceScript='yes';";
            ResourceResponse::ranged("text/javascript", SCRIPT.len(), SCRIPT.len(), |range| {
                Ok(SCRIPT[range].to_vec())
            })
        }
        _=>ResourceResponse::not_found(),
    }
    });
    browser.resource_base.set(provider.base_url());
    // Rebuilding creates a new provider namespace. Seed the binding with that provider's
    // URL so renderer/profile changes cannot navigate back to a disposed provider.
    browser.location.set(provider.url(&start));
    let Ok(view) = web_view_resources(provider, &start).renderer(renderer) else {
        return label(res::str::renderer_unavailable()).any();
    };
    lab.observe(view)
        .on_new_tab(
            res::str::open_link_new_tab(),
            res::str::open_link_background_tab(),
            move |request| {
                tabs.open_profile(
                    canonical_tab_url(browser, &request.url),
                    !request.background,
                    private,
                );
            },
        )
        .profile(renderer_profile(renderer, private))
        .url_binding(browser.location)
        .js(browser.js)
        .page_state(browser.page)
        .go(browser.go)
        .back(browser.back)
        .forward(browser.forward)
        .stop(browser.stop)
        .reload(browser.reload)
        .force_reload(browser.force_reload)
        .id(tab_widget_id!(tab_number, webview, webview_tab))
        .any()
}

/// The name of the small text file the app writes into its temporary directory at launch, for
/// the upload page's file inputs: a walkthrough answers the picker with it, on a phone as on a
/// desktop.
const UPLOAD_SAMPLE: &str = "webview-demo-upload.txt";

/// Write [`UPLOAD_SAMPLE`]. A target with no filesystem (the web) has none, and its browser
/// shows its own chooser.
fn write_upload_sample() {
    let _ = std::fs::write(
        day::app_temp_dir().join(UPLOAD_SAMPLE),
        "Day web view upload sample",
    );
}

/// The upload page of the fixture site: two file inputs, one taking several files, and a script
/// that reads what was chosen. The page shows each file's name, size and first bytes, and keeps
/// the same line in `body[data-files]`. Nothing is sent anywhere.
fn upload_page(
    title: &str,
    caption: &str,
    many: &str,
    one: &str,
    none: &str,
    start: &str,
) -> String {
    const STYLE: &str = ":root{color-scheme:light dark}\
        body{font:17px system-ui;padding:20px;line-height:1.5}\
        label{display:block;margin:12px 0 4px;padding:28px 16px;border:2px dashed currentColor;\
        border-radius:12px;text-align:center}";
    const SCRIPT: &str = "const result=document.getElementById('result');\
        async function show(input){const parts=[];for(const file of input.files){\
        const text=(await file.slice(0,32).text()).replace(/[^\\x20-\\x7e]/g,'?');\
        parts.push(file.name+'='+file.size+':'+text);}\
        const line=input.id+' '+(parts.join(', ')||'none');\
        result.textContent=line;document.body.dataset.files=line;}\
        for(const id of ['many','one']){const input=document.getElementById(id);\
        input.addEventListener('change',()=>show(input));\
        input.addEventListener('cancel',()=>{const line=id+' canceled';\
        result.textContent=line;document.body.dataset.files=line;});}";
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>{title}</title><style>{STYLE}</style></head><body data-files=""><h1>{title}</h1><p>{caption}</p><label id="choose-many" for="many">{many}</label><input id="many" type="file" multiple accept="text/plain,.txt,image/*"><label id="choose-one" for="one">{one}</label><input id="one" type="file"><p id="result">{none}</p><p><a id="start" href="index.html">{start}</a></p><script>{SCRIPT}</script></body></html>"#
    )
}

/// The fixture namespace: a small site the app serves under `https/<host>/`, for any host, the
/// way a browser's test mode answers for the network. Its pages link to each other with queries,
/// open a new tab, submit a GET form and assign `location`, and each echoes the query it was
/// requested with (`ResourceRequest::query`) into `body[data-query]`. `upload.html` holds file
/// inputs ([`upload_page`]).
fn fixture_provider() -> ResourceProvider {
    // Localize on the UI thread; the provider itself runs on native IO workers.
    let texts = [
        res::str::fixture_start().format(),
        res::str::fixture_next().format(),
        res::str::fixture_search().format(),
        res::str::fixture_caption().format(),
        res::str::fixture_next_link().format(),
        res::str::fixture_tab_link().format(),
        res::str::fixture_search_button().format(),
        res::str::fixture_upload().format(),
        res::str::fixture_upload_link().format(),
        res::str::fixture_upload_caption().format(),
        res::str::fixture_choose_many().format(),
        res::str::fixture_choose_one().format(),
        res::str::fixture_upload_none().format(),
    ]
    .map(|text| escape_html(&text));
    ResourceProvider::new(move |request: ResourceRequest| {
        let [
            start,
            next,
            search,
            caption,
            next_link,
            tab_link,
            search_button,
            upload,
            upload_link,
            upload_caption,
            choose_many,
            choose_one,
            upload_none,
        ] = &texts;
        let mut parts = request.path.splitn(3, '/');
        let (Some("https" | "http"), Some(_host), Some(page)) =
            (parts.next(), parts.next(), parts.next())
        else {
            return ResourceResponse::not_found();
        };
        let title = match page {
            "" | "index.html" => start,
            "next.html" => next,
            "search.html" => search,
            "upload.html" => {
                let html = upload_page(
                    upload,
                    upload_caption,
                    choose_many,
                    choose_one,
                    upload_none,
                    start,
                );
                return ResourceResponse::new("text/html; charset=utf-8", html.into_bytes());
            }
            _ => return ResourceResponse::not_found(),
        };
        let query = escape_html(request.query.as_deref().unwrap_or_default());
        let html = format!(
            r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>{title}</title><style>:root{{color-scheme:light dark}}body{{font:17px system-ui;padding:20px;line-height:1.5}}</style></head><body data-query="{query}"><h1>{title}</h1><p>{caption}</p><p><a id="next" href="next.html?from=start">{next_link}</a></p><p><a id="blank" href="next.html?from=blank" target="_blank">{tab_link}</a></p><form id="search" action="search.html" method="get"><input name="q" value="day"> <button>{search_button}</button></form><p><a id="upload" href="upload.html">{upload_link}</a></p><p><a id="start" href="index.html">{start}</a></p><p id="details"></p></body></html>"#
        );
        ResourceResponse::new("text/html; charset=utf-8", html.into_bytes())
    })
}
fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn default_renderer() -> WebRenderer {
    if WebRenderer::Servo.available()
        && day::prefs::get("demo.web.renderer").as_deref() == Some("servo")
    {
        WebRenderer::Servo
    } else {
        WebRenderer::WebView
    }
}
fn renderer_label(renderer: WebRenderer) -> String {
    match renderer {
        WebRenderer::WebView => res::str::renderer_webview().format(),
        WebRenderer::Servo => res::str::renderer_servo().format(),
    }
}
fn renderer_profile(renderer: WebRenderer, private: bool) -> day_piece_webview::WebProfile {
    if renderer == WebRenderer::Servo {
        day_piece_webview::WebProfile::default()
    } else {
        demo_profile(private)
    }
}

fn demo_profile(private: bool) -> day_piece_webview::WebProfile {
    if private {
        day_piece_webview::WebProfile::private("demo")
    } else if day_piece_webview::profile_support() == Support::Native {
        day_piece_webview::WebProfile::persistent("demo")
    } else {
        day_piece_webview::WebProfile::default()
    }
}

#[cfg(test)]
mod browser_tests {
    use super::{normalize_address, resource_page_path};

    #[test]
    fn resource_tab_paths_decode_once_before_recreating_the_provider() {
        for path in [
            "pages/index.html",
            "pages/100% ready.html",
            "pages/雪.html",
            "pages/%2E.html",
        ] {
            let provider = day_piece_webview::ResourceProvider::new(|_| {
                day_piece_webview::ResourceResponse::not_found()
            });
            let canonical =
                provider
                    .url(path)
                    .replacen(&provider.base_url(), "day://resources/", 1);
            assert_eq!(resource_page_path(&canonical).as_deref(), Some(path));
        }
        assert_eq!(resource_page_path("https://example.test/page.html"), None);
    }

    #[test]
    fn addresses_accept_hosts_and_preserve_navigation_components() {
        assert_eq!(
            normalize_address(" example.test/news?q=one#story "),
            Ok("https://example.test/news?q=one#story".into())
        );
        assert_eq!(
            normalize_address("http://localhost:8123/next"),
            Ok("http://localhost:8123/next".into())
        );
        for builtin in ["day://home", "day://resources", "about:blank"] {
            assert_eq!(normalize_address(builtin), Ok(builtin.into()));
        }
    }

    #[test]
    fn addresses_reject_code_local_files_credentials_and_invalid_input() {
        for input in [
            "",
            "two words",
            "javascript:alert(1)",
            "data:text/html,hello",
            "file:///etc/passwd",
            "about:config",
            "https://user:password@example.test/",
            "ftp://example.test/",
        ] {
            assert!(normalize_address(input).is_err(), "accepted {input}");
        }
    }
}
