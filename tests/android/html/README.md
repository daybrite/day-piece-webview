<!-- Copyright © The Daybrite Project
     SPDX-License-Identifier: CC-BY-SA-4.0 -->
# Android generated HTML smoke test

This synthetic activity compiles the library's Java sources directly. Its
`DayBridge` receives the same callback arguments as the Day host. It checks
the document URL, reload, native search, and publisher-relative links.
The fixture has no network permission.

From the repository root, use a test emulator with an installed WebView.
Set `ANDROID_SERIAL` to that emulator and use an Android SDK with API 36.

```sh
gradle -p tests/android/html assembleDebug
adb install tests/android/html/build/outputs/apk/debug/DayWebViewTest-debug.apk
adb shell am start -W -n dev.daybrite.fixture.html/dev.daybrite.day.bridge.DayBridge
adb logcat -d -s HtmlFixture:I
```

Check for a new `PASS` from this launch. The activity closes after the
expected publisher URL arrives. Remove the test package afterward with
`adb uninstall dev.daybrite.fixture.html`.
