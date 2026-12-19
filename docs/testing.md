<!-- Copyright © The Daybrite Project; SPDX-License-Identifier: CC-BY-SA-4.0 -->
# Testing and CI

The [CI workflow](../.github/workflows/ci.yml) runs on pushes, pull requests, manual dispatch,
and a daily schedule. It tests the crate and a real Day app. The demo resolves current Day
sources through the shared `daybrite/actions` workflow; a framework change can therefore break
this repository's daily run without a new piece commit.

Linux builds need Day's SVG development libraries as well as the native web engine:
`librsvg2-dev` (librsvg 2.52+) for GTK, and `qt6-svg-dev` for Qt on Debian/Ubuntu.
Runtime SVG libraries alone do not supply the headers and pkg-config metadata.
`daybrite/actions/.github/actions/setup-day-deps@v1` owns installation of the toolkit and
web engine prerequisites (`extras: true`) for both Linux host checks and renderer comparisons;
the reusable demo workflow uses the same action. Servo-specific packages are passed through
the action's `packages` input. This repository keeps the Servo environment configuration and
early SVG library probes, without maintaining another copy of Day's toolkit package lists.

## Application channel validation

The demo workflow runs [channel.yaml](../demo/dayscript/channel.yaml) alongside
[webview.yaml](../demo/dayscript/webview.yaml). To repeat a target locally, run
`day launch -t macos-appkit --script dayscript/channel.yaml` in `demo/`, substituting
the desired target. The walkthrough uses synthetic packets. It reloads the document,
checks the generation, verifies 98,304 outgoing and 98,305 incoming bytes, issues 16
concurrent calls, and checks Unicode, cancellation, timeouts, invalid packets, error
replies, capability fields, menu focus, Escape, selection and coordinates.
The browser walkthrough checks that a provider page has no application channel and
runs a lazy script response on first load and reload.

The Rust suite checks dispatch, origin boundaries, stale replies, bounded queues,
malformed chunks, target validation and interval reads. `node --test tests/*.mjs`
executes the shipped page code in synthetic documents. Its tests include out-of-order
replies, replacement, abort, empty wake signals, UTF-8 limits, transfer backpressure,
and releasing browser ports.

### Local walkthroughs on 2026-12-19

| Environment | Channel | Browser |
|---|---|---|
| macOS AppKit, macOS Qt | 9/9 each | 66/66 each |
| macOS GTK, Linux GTK | 8/8 each | 66/66 each |
| Linux Qt, Windows WinUI, legacy Windows XAML | 9/9 each | 66/66 each |
| iOS UIKit 27.2 simulator | 9/9 | 59/59 |
| Android Material API 36 emulator | 8/8 | 60/60 |
| Android Material API 24 emulator | 8/8 | — |
| Harmony ArkUI, OpenHarmony 7.0.0.39 x86_64 emulator | 9/9 | 60/60 |
| web-dom in Chromium | 9/9 | 55/55 |
| web-dom in WebKit | 9/9 | — |

The channel and browser scripts contain 12 and 68 steps respectively. The table counts
applicable steps only. A dash indicates a run omitted from this matrix.
The [pixel verifier](../scripts/verify-webview-render.py) confirmed the browser paint
marker on all ten current targets and legacy XAML. On Windows the runner terminates
the app after the script. The VM helper logged exit code 1 for the terminated app and
a second cleanup attempt reported a missing process. The script runner exited successfully.

These runs exercise a real engine. The menu tests dispatch
DOM events programmatically. They do not exercise assistive technologies, native long
presses or physical touch hardware. They establish no throughput guarantee for
multi-gigabyte documents.

Version-specific checks live outside the default suite. Run them with the corresponding
simulator or emulator selected and the experiment path in place of the walkthrough.

* [iOS 18.2](../demo/experiments/ios-before-18-4.yaml) returned Unsupported for the file
  chooser hook. [iOS 18.4](../demo/experiments/ios-after-18-4.yaml) returned Native.
  Both passed 3/3 steps. The installed iOS 15.5 and 16.4 runtimes could not boot on this host.
* [Android API 24 with Chrome 69](../demo/experiments/android-legacy.yaml) passed 9/9.
  The channel operated with an unverified legacy sender, emulated document-start
  injection and no renderer-loss notification. API 36 used WebView 133.
* The OpenHarmony 6.1 emulator intermittently crashed in Mesa on RSRenderThread near
  reload. OpenHarmony 7.0 passed the walkthrough and three consecutive repeats.
  See [Harmony testing](harmony-emulator.md) before choosing a local image.

## Coverage by layer

| Layer | What it verifies | What it does not verify |
|---|---|---|
| Rust tests on Linux, macOS, Windows | Request validation, namespace/lifetime handling, shared bodies, HEAD/ranges, response filtering, concurrency/reentrancy, JS reply codec | Native browser request delivery or painting |
| Backend Clippy checks | GTK, Qt, AppKit, XAML; cross-checks for UIKit, Android, WASM | Cross-checks do not run or link a mobile app |
| Node tests | Shipped browser hook, service worker, Harmony controller lifecycle in host harnesses | Real browser SW registration, native ArkWeb requests, GPU rendering |
| Windows C++ tests | UTF-16/UTF-8 evaluation payload conversion | Entire WebView2 lifecycle |
| Qt C++ lifecycle test | Deferred Windows-host startup, latest URL, single initialization, closing before/during startup | Uses a fake WebView2 bridge; does not run COM or the Windows engine |
| Demo dayscript | Actual engine navigation/evaluation and relative resource loading | Exhaustive lifecycle, performance, and protocol conformance |
| Harmony screenshot verifier | Visible green marker painted by the bundled page | Provider-specific rendering or all other target screenshots |

At the audited commit there are 18 Rust unit tests, including six provider tests, and 16 Node tests. The
provider tests cover Unicode/encoded paths, forbidden traversal, method/namespace validation,
shared response bodies, headers, error statuses, provider drop, reentrant/concurrent callbacks,
HEAD, and byte ranges. Tests execute featureless Rust code on host platforms; backend-feature
Clippy checks and demo execution supply separate coverage of the adapters.

The Node service-worker harness executes the shipped worker with real Response/MessageChannel
objects and mocked client/fetch interfaces. It checks binary bytes, MIME/isolation headers,
bundled mount routing, HEAD/ranges, missing owners, and scope/path boundaries. It does not
replace an actual service-worker test in a browser. The Harmony host harness tests command
queueing and disposal, not the NDK scheme handler itself.

XAML reparenting still requires native execution; downstream Stanza reader tests cover that path
separately.

## End-to-end resource assertions

[demo/dayscript/webview.yaml](../demo/dayscript/webview.yaml) runs 62 applicable steps on desktop native
renderers, 55 on mobile native renderers and 51 on web-dom. The browser phase exercises native Back/Forward, address entry,
invalid address handling, Home and the collapsible testing drawer.
Its provider phase checks:

1. A relative JavaScript resource sets a document marker.
2. A relative CSS import sets a computed custom property.
3. An SVG image has the expected natural width.
4. A nested document loads and exposes its expected DOM marker.
5. CSS from a bundled directory mounted at `__day_assets/` loads.
6. Reload executes the resource script again.
7. Switching back to the regular bundled view still works.

Earlier steps check bundled JS/CSS, Unicode evaluation, the app-link callback, reload state,
and absence of unsupported placeholders. Screenshots are retained for inspection. Merely
producing a screenshot does not establish that its contents are correct.

The shared demo matrix includes macos-appkit, linux-gtk, linux-qt, windows-winui, ios-uikit,
android-material, harmony-arkui, and web-dom. Browser CI uses **Chromium**. There are no current
matrix rows for macos-gtk or macos-qt, and no Firefox/WebKit browser
rows. A shared renderer reduces duplication but does not eliminate host-integration differences.

## Observed results

Audit snapshot: **2026-09-30**, commit `eab52ce`,
[run 36671367605](https://github.com/daybrite/day-piece-webview/actions/runs/36671367605).
These are observed walkthrough results, not a promise about subsequent revisions.

| Demo target | Result |
|---|---|
| macos-appkit | 37/37 |
| ios-uikit, iPhone simulator | 37/37 |
| android-material, Pixel 7 / API 36 | 37/37 |
| linux-qt | 37/37 |
| windows-xaml | 37/37 |
| harmony-arkui, phone and tablet emulators | 37/37 on each |
| web-dom, Chromium | 37/37 |
| linux-gtk | **33/37; failed** |

All host and cross-check jobs passed. Linux GTK built successfully, then failed in the provider
phase: the script marker, provider CSS marker, and bundled CSS marker checks timed out; after
reload the script marker was `null`. The image and nested-document assertions passed, and the
regular bundled view worked again after switching back. The logs identify resource-loading
failures but do not establish their root cause. This run does not validate the Linux GTK
provider as working correctly.

The separate `harmony-rendering` job was **skipped**, because it depends on the combined `demo`
job and that matrix failed. Harmony's 37/37 script results establish page execution, but this
run did not independently pass the pixel verifier. Its green marker is painted before switching
to the provider page, so even a successful verifier would not prove provider-specific painting.

## Gaps and next tests

The suite gives useful coverage of the common path and has already caught a native integration
failure. It is not yet a complete resource-provider compatibility suite. Priorities are:

1. Diagnose the Linux GTK script/CSS failure and keep those assertions required.
2. Run screenshot verification whenever the relevant artifacts exist, even if another target
   fails, and add a marker/geometry check to the provider page itself.
3. Exercise native error responses, HEAD, ranges, MIME/header handling, and same-origin fetch.
   Host tests cover the dispatcher; Qt requires explicitly different expectations.
4. Test removal during in-flight work, rapid replacement/reload, multiple providers/views,
   session reuse, and repeated open/close for leaked request objects or providers.
5. Add realistic fonts and larger binary resources, resource-size/memory checks, and loading
   latency measurements. The small demo does not establish EPUB-scale performance.
6. Add browser WebKit/Firefox, subdirectory deployment and worker-restart tests, plus the
   macOS GTK/Qt and Windows GTK/Qt host combinations.

These are coverage recommendations, not tests already implemented. Tests in downstream apps
such as Stanza-Redux are additional evidence, not part of this repository's CI contract.

## Run locally

At the repository root:

```sh
cargo test
node --test tests/*.mjs
cargo fmt --all -- --check
```

In `demo/`, choose a target with the required tools installed:

```sh
day launch -p macos-appkit --script dayscript/webview.yaml
day launch -p ios-uikit --script dayscript/webview.yaml
day launch -p android-material --script dayscript/webview.yaml
day launch -p web-dom --script dayscript/webview.yaml
```

Screenshots are written beneath `demo/build/day/screenshots/<target>/`. To verify the browser
paint marker, install Pillow and run from the repository root:

```sh
python3 -m unittest discover -s scripts -p 'test_*.py' -v
python3 scripts/verify-webview-render.py demo/build/day/screenshots/harmony-arkui
```

See [Harmony setup](harmony-emulator.md) for its emulator requirements. For a new regression,
prefer a deterministic fixture and a `web_eval` assertion that checks the loaded resource's
observable effect. Add protocol edge cases to Rust/worker tests and retain native execution
for anything involving engine delivery, lifecycle, focus, or painting.

## macOS GTK native scrolling

`tests/macos-gtk/scroll.swift` posts real system wheel events to an active test window.
It accepts a process ID, screen x/y coordinates, delta (negative scrolls down), and
`pixel` or `line`. Use isolated demo data; the probe moves the system pointer and
activates that window. macOS must permit event posting by the terminal/test runner.

For example, after opening a long article in Day-News:

```sh
swift tests/macos-gtk/scroll.swift PID SCREEN_X SCREEN_Y -40 pixel
```

Use `JsHandle::eval` or dayscript `web_eval` to assert `window.scrollY > 0` after a
short pause. Repeat from the top with `-1 line`, and with positive deltas to check
upward scrolling. For a nested `overflow:auto` element, assert its `scrollTop`
changes while `window.scrollY` stays unchanged. Check a sibling GTK list stays
stationary, then hide/reopen the web view and repeat. GTK widget snapshots omit
Cocoa sibling views; inspect an actual macOS window capture for this host.

Local validation on 2026-10-03: Day-News/macOS GTK passed 201 applicable seed and
walkthrough steps (11 platform skips), with the keyboard-selected row inspected in
both GTK and native macOS captures. System pixel and line wheel probes changed the
article scroll position. An inner overflow fixture moved by 240 pixels while the
outer document remained at zero. The piece's 19 Rust tests and GTK Clippy passed.
These observations cover macOS GTK; they do not add Linux or Windows runtime coverage.

## Document readiness and same-URL reloads

`on_load` is a completed-document notification. Linux GTK now reports WebKitGTK's
`LoadEvent::Finished`; Qt reports successful `loadFinished`. This permits apps to start JavaScript
work after each reload of a stable application resource URL. URI-change/start events
are too early and may not occur on a same-URL reload. Day-News's
`dayscript/inline-reader.yaml` exercises automatic extraction across repeated resource
reloads, and checks that manual inline extraction retains the same document.


## Profile and privacy validation (2026-10-03)

The shared storage API adds profile-identity, cookie-origin, cookie-path and secure-transport
tests (22 Rust tests total). The ArkWeb controller harness checks that native cookie calls
select the persistent or incognito jar and that unavailable complete clearing never calls
global deletion (18 Node tests total). These are host tests, not ArkWeb execution.

The demo `dayscript/privacy.yaml` passed 21/21 checks on macOS AppKit, demonstrating private
localStorage isolation, restoration of persistent storage after switching back, and complete
data clearing followed by a fresh browser view. The
downstream Day-News synthetic login fixture passed 53/53 applicable checks on macOS AppKit,
GTK and Qt: browser login saved an HttpOnly cookie, native reader extraction used it, article
deselection and feed reselection opened dashboards, and forgetting cleared cookies,
localStorage and IndexedDB. AppKit also verified private mode does not use the persistent
login, and persistence across an application restart (15/15 restore checks).

AppKit, macOS GTK and Qt Clippy checks passed; UIKit and configured DOM cross-checks passed.
The Android demo APK built against the profile and deletion APIs. Windows adaptations were
reviewed against WebView2/Wry APIs but were not built or executed on this Mac. Harmony's Rust
component compiled, but hvigor's application build was blocked by the installed SDK's changed
management mode. No Harmony emulator was run, and its Web component remains unverified here.
Linux GTK's NetworkSession adapter was reviewed against the installed Rust bindings, including
explicit SQLite cookie persistence, but needs a Linux native build/run.

## Browser demo validation (2026-10-03)

The conventional browser layout passed its walkthrough on macOS AppKit, macOS GTK and
macOS Qt (55/55 each), and web-dom with the headless WebKit driver (47/47, native history
checks skipped). The iOS simulator walkthrough (55/55) and AppKit privacy walkthrough also passed.
Android built, but no connected device was available for runtime tests;
Harmony's Rust, ArkTS and signed HAP build passed against the installed API 18 SDK without
running an emulator. Windows and Linux adapters need their native CI runners.

Back/Forward now use Qt's native history object directly rather than its view actions; the
walkthrough reproduces the local-page navigation case where those actions remained disabled.

Browser menu/shortcut and sharing validation: the desktop walkthrough passed 62/62 on
AppKit, macOS GTK and macOS Qt; web-dom passed 51/51 and UIKit passed 55/55.
Real macOS key events exercised Command+[ / Command+] / Command+R / Shift+Command+R.
A loopback fixture confirmed force reload refetched a cached script. The native macOS share
picker was opened and cancelled, without choosing a target. The Harmony command harness
checks cache eviction precedes force reload and does not touch cookies. Day's shipped web
sharing ABI has separate availability, user-activation, payload and cancellation tests.

The physical Escape test waited for a slow page's loading indicator, pressed Escape while
the address editor retained focus, then verified loading ended and the previous document
remained visible. This exposed and validated Day AppKit's Escape accelerator routing fix.
The iOS activity sheet was also inspected in the simulator without choosing a target.

Windows CI compilation fixes: the XAML/WinUI shim explicitly includes the WinRT collections
projection used by `JsonObject::Insert`, and shields its cookie-expiry `std::max` call from
the Windows SDK macro, as it already does for `std::min`. Native Windows builds remain
required to validate the C++ shim; host Rust checks do not compile this platform arm.

## Android resource content types

The Android adapter splits an HTTP-style `ResourceResponse::mime` into Android's separate
MIME-type and character-encoding arguments. An explicit charset wins, textual resources
default to UTF-8, and binary responses carry no character encoding. Body bytes are preserved.
The plain-JVM fixtures in `tests/android/ContentTypeTest.java` cover parameters, quoting,
case, UTF-8 defaults, and binary responses; the Android cross-check job runs them.
The demo's resource HTML uses `text/html; charset=utf-8` on Android, and its existing
JavaScript, DOM, stylesheet, image and relative-resource assertions verify actual rendering.

A local API 36 ARM emulator reproduced Day-News displaying HTML source before this fix
(171/172 applicable walkthrough steps), then rendered the article correctly with all
172/172 steps passing.

## Browser CI regressions (2026-10-03)

Run `37169189612` exposed an outdated Qt startup fixture, a zero-width support label on
iPhone, and eight cascading history assertions on Android and both Harmony sizes.
The Qt fixture now supplies the current profile, directory and private-mode arguments.
The demo stacks its support rows so the value labels remain visible on narrow screens.

The history test used `element.click()` through JavaScript, which does not provide user
activation. [Chromium's history manipulation intervention](https://chromium.googlesource.com/chromium/src/+/HEAD/docs/history_manipulation_intervention.md)
can mark the starting entry skippable, leaving `canGoBack()` false despite a native history
index of 1. The testing drawer now has a localized second-page navigation button. It reads
the bundled link's resolved URL and loads it through the same native command as the address
bar. The walkthrough still verifies native Back/Forward, both page titles, app-link routing,
reloads, resource rendering and browser paint. The adapters retain their native history
semantics rather than bypassing the browser's intervention.

The corrected walkthrough passed 55/55 applicable steps on an API 36 ARM Android emulator
and an iPhone simulator. The native Qt startup test and 20 Node tests passed locally.
Harmony's Rust/ArkTS/signed HAP build passed with the installed API 18 SDK; its emulator
was not run locally, so the phone/tablet runtime assertions await CI.

DOM load notifications are checked by `tests/browser.mjs`: the resource worker's startup
blank document is ignored, requested loads and reloads notify `on_load`, cross-origin pages
use the assigned URL, and disposing a view removes its listener. Day-News's
`native-reader-interactions.yaml` checks that the notification arms visibility-triggered
reader extraction in Chromium, as well as the native toolkits.

## File input validation (2026-12-09)

The demo's upload fixture page holds two file inputs, and
[`dayscript/file-input.yaml`](../demo/dayscript/file-input.yaml) drives it. The script checks
the support label and the page on every target. It presses the inputs only on the WebKit
backends, where an evaluated script counts as the user's press. On the other engines the
inputs were pressed with real input inside an emulator or virtual machine, or with a trusted
click sent over the engine's debugging port, and the picker was answered with `day drive`.

| Target | Script | Handler set | Handler not set |
|---|---|---|---|
| macos-appkit | 24/24, light and dark | Chose a file, canceled a chooser | Same path: Day's picker |
| macos-gtk | 24/24 | Chose a file, canceled a chooser | Same path: Day's picker |
| ios-uikit, iPhone 17 simulator, iOS 26.5 | 24/24 | Chose a file, canceled a chooser | Safari's chooser appeared |
| android-material, Pixel / API 36 emulator | 13/13 | Tapped inputs: chose a file, canceled | Day's picker; a document picked in the system picker was read by the page |
| linux-gtk, WebKitGTK 2.52 | 24/24 | Chose a file, canceled a chooser | WebKitGTK's dialog: the page read the typed file |
| linux-qt, Qt WebEngine 6.9 | 13/13 | Trusted click: chose a file, canceled | Qt's dialog: the page read the typed file |
| macos-qt, Qt WebEngine 6.12 | Not run | Trusted click: chose a file, canceled | Not run |
| windows-winui, WebView2 158 | 13/13 | Mouse click: chose a file, canceled | WebView2's dialog: the page read the typed file |
| web-dom, Chromium | 13/13 | No handler on the web | The browser's chooser, through Playwright: both inputs read the file |
| harmony-arkui | Not run | Not run | Not run |

Not covered:

- **harmony-arkui.** The ArkTS and Rust sides compile and package (`day build`), and Clippy
  passes. `onShowFileSelector` was not run on a device or an emulator.
- **Day's real picker on iOS.** A driven session answers Day's document picker from the
  script and never shows the system one, so the iOS handler path ran with scripted answers.
- **WebView2 frames from another site.** The DevTools session the view uses covers the page's
  own process. A file input inside a cross-site frame was not tested.
- **The script in CI.** The workflow's `scripts` list names `dayscript/webview.yaml` only.

## Experimental Servo

The opt-in [Servo walkthrough](../demo/experiments/servo.yaml) checks a real Servo user agent,
bundled CSS, isolated JavaScript heaps, preservation of a native tab while a Servo tab changes,
repeated engine replacement, relative provider resources, iframe loading, reload, and close.
It lives outside the default walkthrough directory because native-only builds exclude Servo.
The dedicated `renderer-comparison` CI job runs it with the Servo flavor on every implemented host.

```sh
cd demo
day launch -t macos-appkit --flavor servo --script experiments/servo.yaml
```

Supply `DAY_BUILD_TOOL_PATH` as described in [Servo setup](servo.md). These assertions test
integration behavior; they do not establish browser conformance, sandboxing, or a performance
comparison. The comparison script also produces synthetic paint captures; CI checks their
pixels to reject blank native or Servo surfaces.

`experiments/servo-remote.yaml` additionally loads `https://daybrite.dev` in both engines,
checks the saved default-renderer preference, and moves the resident pages into native document
windows. It requires network access. The initial AppKit validation passed 36/36 local steps,
39/39 remote steps, and the ordinary native-only walkthrough's 62 applicable steps. Both
remote screenshots were inspected for painted page content. These debug runs are functional
checks, not performance benchmarks; portable hosts add CPU frame-copy overhead and are not equivalent performance baselines.
The two remote tabs were also detached through AppKit's window-tab action, arranged side by
side, and captured independently. Both retained their URL and engine, and the native page
retained its JavaScript marker after detachment and resizing.

The native dependency check (`python3 scripts/check-native-resolution.py`) creates a fresh
consumer manifest and lockfile outside either package workspace, forwards all native toolkit
features, and rejects Servo, SpiderMonkey, Surfman, or WebRender engine packages. Standalone
utilities such as `servo_arc`, also used by native dependencies, are allowed. Run adapter checks separately with
`cargo clippy --manifest-path servo/Cargo.toml --features appkit,servo --all-targets -- -D warnings`
and `cargo test --manifest-path servo/Cargo.toml --features appkit,servo --lib`, using the Python,
LLVM, and deployment-target environment described in [Servo setup](servo.md). Base package tests
cover registration idempotence and conflicts without initializing an engine; the demo scripts
exercise actual mixed-engine routing and lifetime.

## Renderer comparison in CI

The demo's `website/site.toml` explicitly includes `macos-gtk` and `macos-qt` in its gallery.
Day normally excludes those development targets when merging screenshot indexes; the matching
CLI update is required to publish their comparison pairs as well as upload their artifacts.

The native demo matrix continues to run `dayscript/webview.yaml` on all primary targets.
The `renderer-comparison` matrix covers AppKit, macOS/Linux GTK and Qt, Windows XAML and
WinUI (MSVC), and Android; OpenHarmony is [paused](servo.md#paused-openharmony) and its
workflow steps are inert. It installs Servo's additional build requirements,
builds the demo (both ARM64 and x86_64 on mobile), then runs `experiments/servo.yaml` and `experiments/renderer-comparison.yaml`
with the default-off `servo` flavor. Linux uses Xvfb and Mesa; mobile rows boot their emulator
and test both engines in the same application. The retained OpenHarmony steps use the shared
workflow's pinned 7.0 image and native ArkWeb setup, with the API 20 native SDK.

The comparison script checks user agents, script execution, stylesheets, and relative resource
loading in both engines. It captures the same bundled and provider pages at the same window size,
including a switch back to WebView. These pages avoid making publication depend on an external
site. The live comparison remains available through `experiments/servo-remote.yaml`.

`verify-renderer-comparison.py` requires complete pairs, matching dimensions/locale/theme, and
PNG bytes that match their indexed hashes. This checks artifact integrity, not pixel similarity;
rendering differences are the purpose of the comparison.
The paint checks require the synthetic marker in both engines, without requiring identical
page pixels. The host appearance is shared, but Servo does not yet receive AppKit appearance changes, so
the bundled page can appear light in Servo and dark in WKWebView; see [current limits](servo.md#current-limits).

The job uploads `flavor-servo-screenshots-renderer-comparison-<target>` with the usual
`<target>/<variant>/<shot>.png` layout and Day's `gallery.json`. The name follows the shared
workflow's convention for a flavor's captures, so its release and website jobs leave the artifact
out: the tree carries its own `<target>/gallery.json`, and a release bundle holds one file per
path. The comparison captures stay downloadable from the run. The native demo workflow waits for
this job, so a failed comparison holds back the demo, its release, and its website. Host lint and
cross-check jobs run independently. macOS GTK requires the matching Day native-window
capture fix: GTK widget snapshots omit Cocoa browser children. The native piece also prevents
a released GTK anchor from reattaching its old WKWebView over a replacement renderer. Script reports upload even on failure.

The demo website keeps a gallery override (`demo/website/components/GalleryPage.astro`) that
shows complete WebView/Servo pairs side by side when a channel's manifest holds both captures.
The website job does not collect the comparison artifact, so the site shows the ordinary gallery.
