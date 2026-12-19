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

## Interactive reader and inspector
## Copyright © The Daybrite Project. SPDX-License-Identifier: CC-BY-SA-4.0
reader_open = Reader
reader_inspect = Inspect page
reader_close = Close inspector
reader_article = Articles
reader_media = Playback
reader_find = Find & export
reader_page = Page
reader_policy = Rules
reader_storage = Cookies
reader_activity = Activity
reader_next = Next article
reader_swap = Replace article
reader_fresh = Fresh view
reader_manual = Manual load
reader_apply = Load
reader_active = Document { $id } · { $duration } ms
reader_loading = Loading document { $id }…
reader_auto_help = Next article updates the HTML in this view. Reload restores the displayed article.
reader_fresh_help = Each article opens in a fresh view with an empty history.
reader_manual_help = Next article queues a change. Choose Load to display it.
reader_queued = Queued “{ $title }”. Choose Load to display it.
reader_query = Find on this page
reader_previous_match = Previous
reader_next_match = Next
reader_clear = Clear
reader_found = Match selected.
reader_missing = No match found.
reader_pdf = Save PDF…
reader_print = Print…
reader_png = Save image…
reader_pdf_type = PDF document
reader_png_type = PNG image
reader_saved = Saved { $bytes } bytes.
reader_cancelled = No file saved.
reader_print_requested = Print dialog requested.
reader_busy = Working…
reader_failed = The current page or engine could not complete this action.
reader_unsupported = Unavailable on this engine.
reader_media_help = Start the audio in the article, then suspend or resume playback here.
reader_suspend = Suspend
reader_resume = Resume
reader_hold = Keep suspended on reload
reader_suspended = Playback suspended.
reader_resumed = Suspension lifted. The player may require a tap to resume.
reader_video_hint = YouTube video URL or ID
reader_embed = Embed
reader_remove = Remove
reader_video_invalid = Enter a YouTube video link or an 11-character video ID.
reader_video_note = Embed connects to YouTube. Some videos or engines restrict playback.
reader_blocked_video = External frames are blocked. Allow YouTube under Rules to load the player.
reader_video_title = Embedded YouTube player
reader_zoom_out = Zoom out
reader_zoom_in = Zoom in
reader_zoom = { $value }%
reader_desktop = Desktop site
reader_script = Page scripts
reader_warm = Paper style
reader_hide = Hide the sample notice
reader_allow = Allow YouTube frames
reader_main = Main frame only
reader_all = Same-origin frames
reader_none = Deny all messages
reader_policy_help = Try the two message buttons below the article. Only verified senders from the reader origin can reach the app.
reader_message = Message received from { $sender }.
reader_rejected = No verified reply
reader_accepted = Received by the app
reader_no_bridge = Messaging unavailable
reader_top = Main page
reader_child = Embedded frame
reader_cookie_set = Set cookie
reader_cookie_read = Check
reader_cookie_remove = Remove
reader_cookie_yes = The sample cookie is present.
reader_cookie_no = The sample cookie is absent.
reader_cookie_help = Test a single session cookie on the reader origin. Switch profiles in Settings and check again.
reader_report = Inspect timing
reader_history = Check history
reader_reset = Clear log
reader_started = Started
reader_finished = Loaded
reader_moved = Address changed
reader_error = Load failed ({ $code })
reader_gone = Renderer exited
reader_blocked = Blocked requests · { $count }
reader_log = { $id } · { $kind } · { $duration } ms
reader_load = Load { $duration } · HTTP { $status } · Redirects { $redirects }
reader_counts = Resources { $resources } · Media playing { $playing } of { $media }
reader_resource = { $name } · { $duration } ms · { $size }
reader_size = { $bytes } bytes
reader_time = { $value } ms
reader_unknown = —
reader_scroll = Scrolled { $offset } of { $total } pt
reader_context = Inspect link
reader_dialog = Page requested a dialog.
reader_type = HTML { $html } · Media { $media } · Find { $find } · Print { $print } · PDF { $pdf }
reader_rule_error = The engine could not apply the content rule.
reader_snapshot_help = Save the visible area as an image or export the document as a PDF.
reader_source = Source link
reader_journal = Field notes
reader_edition = { $journal }   /   { $number }
reader_sound = Listen to a short loop
reader_promo = Sample notice · Hide me under Page.
reader_bridge = Who can send a message?
reader_prompt = Try a page dialog
reader_question = What would you name this place?
reader_injected = User script active
reader_search_term = light
reader_title_one = The last ferry
reader_intro_one = At dusk, the little blue boat becomes a moving patch of light between the island and the mainland.
reader_body_one = The first sound is a chain dragging over the deck. A deckhand draws the gate shut and gives the wheelhouse a nod. For a moment the boat stays perfectly still. Then a strip of dark water opens between us and the pier.
reader_end_one = From the far side of the channel, the light at the end of the breakwater looks small enough to hold in one hand. I watch it until the ferry turns and the whole town comes into view.
reader_title_two = Above the tree line
reader_intro_two = We climbed the last ridge before the sun reached it, following a thin seam of light along the snow.
reader_body_two = The map showed the path as a single clean stroke. On the ground it split around every boulder, crossed a stream twice and disappeared for a hundred paces under a shelf of old snow.
reader_end_two = At the pass we ate pears with cold fingers. The valley was still in shadow, but a shaft of light picked out the pale trunks of three birches by the river.
reader_title_three = A garden after rain
reader_intro_three = In the first light of morning, the kitchen garden is full of tiny mirrors.
reader_body_three = Each cabbage leaf holds a bead of water in its center. When the wind lifts a leaf, the bead runs to the edge, drops onto the next plant and starts down another row.
reader_end_three = By noon the paths are dry. Only the spiders’ webs under the low branches still catch the light, each thread strung with a line of silver drops.
reader_download = Download audio
reader_download_confirm = Save the four-second audio sample to Downloads?
reader_download_done = Audio saved to Downloads.
reader_download_failed = The audio could not be saved.
reader_js_note = Turn on page scripts under Page to use audio and message examples.

select_status = Select status text
