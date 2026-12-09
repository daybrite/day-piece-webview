# Web View Demo: UI strings (https://daybrite.dev/docs/how-to/localization). Add a locale by dropping a
# sibling folder (for example locales/fr/app.ftl) and translating.

app_title = Web View Demo
caption = A small site ships inside this app and loads in the platform's own web view. The console runs JavaScript in that page, and the page can send links back to the app.

support_section = Support on this platform
support_remote = Remote pages
support_inline = Bundled site
support_eval = JavaScript
support_file_chooser = File chooser hook
file_hook = Answer file inputs in the app
support_native = Native
support_emulated = Emulated (partial)
support_unsupported = Unsupported

js_hint = JavaScript to run in the page
js_run = Run
reload = Reload
link_none = No link from the page yet.
link_received = The page sent the app a link to "{ $route }".
site_unsupported = This build has no web engine to show the site in.

resource_demo = Resource provider
resource_caption = This page, its styles, script, image, and nested frame are served on demand by the application.
fixture_demo = Fixture pages
snapshot = Snapshot
snapshot_taken = Captured a PNG { $width } pixels wide.
snapshot_failed = The page could not be captured.
fixture_caption = The application serves these pages from its own resource namespace, while the view browses as it would on the web.
fixture_start = Fixture start page
fixture_next = Fixture second page
fixture_search = Fixture search results
fixture_next_link = Next page
fixture_tab_link = Next page in a new tab
fixture_search_button = Search
fixture_upload = Fixture upload page
fixture_upload_link = File upload
fixture_upload_caption = Each box opens a file input. The page reads the files you choose and sends them nowhere.
fixture_choose_many = Choose files
fixture_choose_one = Choose one file
fixture_upload_none = No file chosen yet.
file_requests = { $count ->
        [0] No file input has asked the app for files yet.
        [one] The app answered { $count } file input.
       *[other] The app answered { $count } file inputs.
    }
page_summary = { $progress }% loaded, { $back ->
        [yes] can go back
       *[no] cannot go back
    }, { $forward ->
        [yes] can go forward
       *[no] cannot go forward
    }

browser_settings = Browser Settings
incognito_mode = Incognito Mode
support_private = Private browsing
support_profiles = Shared profiles
private_hint = Private views use memory-only storage. Platforms without private browsing block the view instead of saving data.
forget_data = Forget Browser Data
data_cleared = Browser data forgotten.
data_clear_failed = Browser data could not be cleared.
settings_done = Done

back = Back
forward = Forward
stop = Stop loading
home = Home
go = Go
open_external = Open in default browser
test_tools = Show or hide testing tools
private_badge = Private
address_hint = Enter a website address
address_invalid = Enter an HTTP or HTTPS website address.
js_failed = JavaScript could not be evaluated in this page.
home_title = Bundled site
home_heading = Browse with your platform’s WebView
home_intro = Enter a website address above, or explore these offline examples. Browser Settings lets you try private browsing and shared storage.
home_loaded = The bundled script ran.
home_app_link = Send a link to the application
home_web_link = Browse daybrite.dev
home_next = Open a second local page
second_title = A second local page
second_text = Use Back and Forward to explore native browser history. Reload starts a fresh document.

menu_file = File
menu_go = Go
menu_browser = Browser
open_location = Open Location…
force_reload = Reload from Server
share = Share
copy_link = Copy Link
link_copied = Link copied.
share_failed = The sharing action could not be opened.

copy_failed = Link could not be copied.

new_tab = New Tab
close_tab = Close Tab
reopen_tab = Reopen Closed Tab
next_tab = Next Tab
previous_tab = Previous Tab
move_tab_before = Move Tab Earlier
move_tab_after = Move Tab Later
duplicate_tab = Duplicate Tab
menu_tabs = Tabs
show_tab_controls = Show Tab Controls
open_link_new_tab = Open Link in New Tab
open_link_background_tab = Open Link in Background Tab

native_tabs = Use native tabs
native_tabs_hint = Use system window tabs or toolkit tab controls where available. Turn off to use app-drawn tabs. Existing pages stay open when switching.

renderer_webview = WebView
renderer_servo = Servo
default_renderer = Default renderer
renderer_hint = Applies to new tabs. Click the renderer button in a tab to switch engines and reload its current page. Servo is experimental and requires the Servo build flavor.
renderer_unavailable = This renderer is unavailable in this build.
