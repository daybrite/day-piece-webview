// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0

// The web-view piece's own Qt shim behind a flat C ABI. When Qt6WebEngineWidgets is available
// (build.rs probes pkg-config and defines DAY_WEBVIEW_QT_ENGINE) this wraps a real QWebEngineView
// and forwards `loadFinished` to a C callback so a bound text field follows navigation. When it is
// not, it degrades to a QLabel showing the URL, so the app still builds, launches and
// screenshots (mirrors day-piece-webview's xaml EdgeHTML degrade). The C ABI is identical either
// way, so lib-qt.rs is unchanged. The callback's `const char*` is only valid for the call (Rust
// copies it).

#include <QUrl>
#include <QVBoxLayout>
#include <QWidget>

#include <cstdint>
#include <algorithm>
#include <map>
#include <string>
#include <memory>

// A JavaScript-evaluation reply, in the 0x1F-separated form the Rust front-end decodes
// (docs/webview-eval.md). Only used for engine failures; a script that merely throws is caught by
// the front-end's JS wrapper and arrives as an ordinary result string.
static std::string day_webview_eval_error(const char *msg) {
    std::string s = "0";
    s.push_back('\x1f');
    s += "QtWebEngine";
    s.push_back('\x1f');
    s += msg;
    return s;
}

// Set once from Rust. Qt has no error channel on runJavaScript (a throw, a syntax error and a
// null result all arrive as the same invalid QVariant), which is why the front-end wraps every
// script in try/catch before it gets here.
static void (*g_eval_cb)(uint64_t, uint64_t, const char *) = nullptr;
// Set once from Rust: one page-state report (`WebView::page_state`), in the front-end's
// `<loading><back><forward>␟<progress>␟<url>␟<title>` text.
static void (*g_state_cb)(uint64_t, const char *) = nullptr;
// Set once from Rust: WebView::request_filter. Answers whether to block (true) a request, given
// the view's hooks token, the URL, the page that issued it, Chromium's resource type and the
// method. Called on the UI thread, where QtWebEngine intercepts.
static bool (*g_filter_cb)(uint64_t, const char *, const char *, int, bool, const char *) = nullptr;
// Set once from Rust: one page message (WebView::on_script_message), the shim's JSON envelope.
static void (*g_message_cb)(uint64_t, const char *) = nullptr;
// Set once from Rust: a page's file input asking for files (WebView::on_file_chooser). It gets
// the view's node, the question's id, the input's accept list joined by 0x1F, and whether the
// input takes several files. The answer comes back through day_webview_files_answer.
static void (*g_files_cb)(uint64_t, uint64_t, const char *, bool) = nullptr;

#ifdef DAY_WEBVIEW_QT_ENGINE

#include <QWebEnginePage>
#include <QWebEngineNewWindowRequest>
#include <QWebEngineContextMenuRequest>
#include <QContextMenuEvent>
#include <QMenu>
#include <QWebEngineDownloadRequest>
#include <QFileDialog>
#include <QFileInfo>
#include <QWebEngineHistory>
#include <QWebEngineSettings>
#include <QWebEngineFullScreenRequest>
#include <QWebEngineView>
#include <QWebEngineScript>
#include <QWebEngineProfile>
#include <QWebEngineCookieStore>
#include <QNetworkCookie>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonArray>
#include <QDir>
#include <QStandardPaths>
#include <QDateTime>
#include <QTimer>
#include <QSet>
#include <QWebEngineUrlScheme>
#include <QWebEngineUrlSchemeHandler>
#include <QWebEngineUrlRequestJob>
#include <QBuffer>
#include <QPointer>
#include <QCoreApplication>
#include <QImage>
#include <QPixmap>
#include <QWebEngineUrlRequestInterceptor>
#include <QWebEngineScriptCollection>
#include <QEventLoop>
#include <cstdio>
#include "resources.h"
static const bool resourceSchemeRegistered = [] {
    QWebEngineUrlScheme scheme("day-resource");
    scheme.setSyntax(QWebEngineUrlScheme::Syntax::Host);
    auto flags = QWebEngineUrlScheme::SecureScheme | QWebEngineUrlScheme::CorsEnabled;
#if QT_VERSION >= QT_VERSION_CHECK(6, 6, 0)
    flags |= QWebEngineUrlScheme::FetchApiAllowed;
#endif
    scheme.setFlags(flags);
    QWebEngineUrlScheme::registerScheme(scheme);
    return true;
}();
class ResourceHandler : public QWebEngineUrlSchemeHandler {
public:
    uint64_t provider;
    ResourceHandler(uint64_t p, QObject *parent): QWebEngineUrlSchemeHandler(parent), provider(p) {}
    void requestStarted(QWebEngineUrlRequestJob *job) override {
        auto pending = new QPointer<QWebEngineUrlRequestJob>(job);
        day_web_resource_start(job->requestUrl().host().mid(1).toULongLong(), job->requestUrl().toEncoded().constData(), job->requestMethod().constData(),
            job->requestHeaders().value("Range").constData(), pending,
            [](void *context, DayResourceResponse *response) {
                QMetaObject::invokeMethod(QCoreApplication::instance(), [context,response] {
                    auto pending=static_cast<QPointer<QWebEngineUrlRequestJob> *>(context);
                    auto job=pending->data(); delete pending;
                    if (job) {
                        auto status=day_web_resource_status(response);
                        if (status >= 400) job->fail(status==404 ? QWebEngineUrlRequestJob::UrlNotFound : QWebEngineUrlRequestJob::RequestDenied);
                        else {
                            auto buffer=new QBuffer(job);
                            buffer->setData(reinterpret_cast<const char *>(day_web_resource_data(response)), day_web_resource_len(response));
                            buffer->open(QIODevice::ReadOnly);
#if QT_VERSION >= QT_VERSION_CHECK(6, 6, 0)
                            QMultiMap<QByteArray,QByteArray> headers;
                            for (const auto &line : QByteArray(day_web_resource_headers(response)).split('\n')) {
                                auto colon=line.indexOf(':'); if (colon>0) headers.insert(line.left(colon),line.mid(colon+1).trimmed());
                            }
                            job->setAdditionalResponseHeaders(headers);
#endif
                            job->reply(QByteArray(day_web_resource_mime(response)),buffer);
                        }
                    }
                    day_web_resource_free(response);
                }, Qt::QueuedConnection);
            });
    }
};


struct ProfileState {
    QString key, directory; bool privateMode;
    QWebEngineProfile *profile;
    QList<QNetworkCookie> cookies;
    QSet<QWebEngineView *> views;
};
static std::map<QString, ProfileState *> profiles;
static QWebEngineProfile *makeProfile(ProfileState *state) {
    auto profile = state->privateMode ? new QWebEngineProfile(QCoreApplication::instance())
        : new QWebEngineProfile(state->key, QCoreApplication::instance());
    if (!state->privateMode) {
        const auto root = state->directory.isEmpty() ? QStandardPaths::writableLocation(QStandardPaths::AppDataLocation) + "/day-web-profiles" : state->directory;
        profile->setPersistentStoragePath(root + "/" + state->key + "/data");
        profile->setCachePath(root + "/" + state->key + "/cache");
        profile->setPersistentCookiesPolicy(QWebEngineProfile::ForcePersistentCookies);
    }
    profile->installUrlSchemeHandler("day-resource",new ResourceHandler(0,profile));
    QObject::connect(profile->cookieStore(), &QWebEngineCookieStore::cookieAdded, profile, [state](const QNetworkCookie &cookie) {
        for (auto it=state->cookies.begin();it!=state->cookies.end();) { if(it->hasSameIdentifier(cookie))it=state->cookies.erase(it);else ++it; }
        state->cookies.append(cookie);
    });
    QObject::connect(profile->cookieStore(), &QWebEngineCookieStore::cookieRemoved, profile, [state](const QNetworkCookie &cookie) {
        for (auto it=state->cookies.begin();it!=state->cookies.end();) { if(it->hasSameIdentifier(cookie))it=state->cookies.erase(it);else ++it; }
    });
    profile->cookieStore()->loadAllCookies();
    return profile;
}
static ProfileState *profileState(const QString &key, const QString &directory, bool privateMode) {
    auto known=profiles.find(key);if(known!=profiles.end())return known->second;
    auto state=new ProfileState{key,directory,privateMode,nullptr,{}, {}};
    state->profile=makeProfile(state);profiles[key]=state;
    return state;
}
static ProfileState *profileState(QWebEngineProfile *profile) {
    for (auto &entry:profiles) if(entry.second->profile==profile)return entry.second;
    return nullptr;
}
// Session id -> the retained engine view. Qt is the one backend whose `release` DELETES the handle
// (day_qt_delete -> deleteLater), so a second pointer to the container would dangle. What is
// retained instead is the QWebEngineView inside it: ~DayWebView re-parents it out before ~QWidget
// deletes its children, and the next container adopts it. The page, history and JS context live in
// the QWebEnginePage the view owns, so re-parenting is lossless.
static std::map<uint64_t, QWebEngineView *> g_sessions;

// A file input waiting for its files. QWebEnginePage::chooseFiles returns the files, as the
// QFileDialog it runs by default does, so the page waits in an event loop of its own until the
// app answers. Two views asking at once nest: the first hears its answer when the second has
// been answered.
struct FileQuestion {
    QEventLoop *loop;
    QWebEnginePage *page;
    QStringList files;
    bool answered;
};
static std::map<uint64_t, FileQuestion *> g_file_questions;
static uint64_t g_next_file_question = 1;

// Inline mode's link policy (docs/webview.md): a page that polices main-frame navigations
// against the bundled site's (scheme, path-prefix). Anything leaving the site is canceled and
// reported through `link_cb`; the Rust side runs the app's LinkPolicy (events are enqueue-only,
// so the decision cannot come back through this override). Remote views keep the default page.
#include <QWebEngineFindTextResult>
#include <QPrinter>
#include <QPrintDialog>
#include <memory>
class DayWebPage : public QWebEnginePage {
public:
    uint64_t id = 0;
    bool takesFiles = false; // WebView::on_file_chooser: the app answers file inputs
    bool settingHtml=false;
    QUrl localBase;
    QString localHtml;
    bool restoreHtml() {
        if (localBase.isEmpty()) return false;
        settingHtml=true;
        setHtml(localHtml,localBase);
        return true;
    }
    QString pathPrefix; // "/day/assets/<root>/"
    void (*linkCb)(uint64_t, const char *) = nullptr;

    using QWebEnginePage::QWebEnginePage;

protected:
    // The page message bridge (WebView::on_script_message): the dayMessage shim logs
    // `\x02dayMessage<envelope>` on the console. QWebChannel would need moc-generated QObject
    // metadata (this shim compiles without moc) and an asynchronous handshake before the first
    // message; a console line needs neither. Any script in the page could log the same line, but
    // it could equally call dayMessage itself: handlers treat every payload as untrusted.
    void javaScriptConsoleMessage(JavaScriptConsoleMessageLevel level, const QString &message,
                                  int line, const QString &source) override {
        static const QString prefix = QString(QChar(2)) + QStringLiteral("dayMessage");
        if (message.startsWith(prefix)) {
            if (g_message_cb) {
                const QByteArray envelope = message.mid(prefix.size()).toUtf8();
                g_message_cb(id, envelope.constData());
            }
            return;
        }
        QWebEnginePage::javaScriptConsoleMessage(level, message, line, source);
    }
    // input type=file. The default implementation runs a QFileDialog. A view whose app answers
    // file inputs (WebView::on_file_chooser) asks the app here. A deleteLater on the view is
    // held back until this loop has returned, as Qt does for any nested loop, so the page
    // outlives the wait.
    QStringList chooseFiles(FileSelectionMode mode, const QStringList &oldFiles,
                            const QStringList &acceptedMimeTypes) override {
        if (!takesFiles || !g_files_cb || (mode != FileSelectOpen && mode != FileSelectOpenMultiple))
            return QWebEnginePage::chooseFiles(mode, oldFiles, acceptedMimeTypes);
        QEventLoop loop;
        FileQuestion question{&loop, this, QStringList(), false};
        const uint64_t prompt = g_next_file_question++;
        g_file_questions[prompt] = &question;
        const QByteArray accept = acceptedMimeTypes.join(QChar(0x1f)).toUtf8();
        g_files_cb(id, prompt, accept.constData(), mode == FileSelectOpenMultiple);
        if (!question.answered)
            loop.exec();
        g_file_questions.erase(prompt);
        return question.files;
    }
    bool acceptNavigationRequest(const QUrl &url, NavigationType type, bool isMainFrame) override {
        (void)type;
        if (isMainFrame && !localBase.isEmpty()) {
            if (settingHtml && url.scheme()=="data") {
                settingHtml=false;
                return true;
            }
            if (url.matches(localBase,QUrl::RemoveFragment) || url == QUrl("about:blank")) return true;
            if (linkCb) linkCb(id,url.toEncoded().constData());
            return false;
        }
        if (pathPrefix.isEmpty() || !isMainFrame)
            return true;
        const bool inside = (pathPrefix.startsWith("day-resource:") && url.toString().startsWith(pathPrefix)) || (url.scheme() == QStringLiteral("qrc") &&
                             url.path().startsWith(pathPrefix)) ||
                            url.toString() == QStringLiteral("about:blank");
        if (inside)
            return true;
        if (linkCb) {
            const QByteArray bytes = url.toString().toUtf8();
            linkCb(id, bytes.constData());
        }
        return false;
    }
};

// WebView::request_filter: the page's own interceptor, asking Rust about each request. A
// blocked request fails as the page asked for it (`info.block(true)`).
class DayInterceptor : public QWebEngineUrlRequestInterceptor {
public:
    uint64_t hooks = 0;
    using QWebEngineUrlRequestInterceptor::QWebEngineUrlRequestInterceptor;
    void interceptRequest(QWebEngineUrlRequestInfo &info) override {
        if (!hooks || !g_filter_cb)
            return;
        const QByteArray url = info.requestUrl().toEncoded();
        const QByteArray top = info.firstPartyUrl().toEncoded();
        const QByteArray method = info.requestMethod();
        const int type = static_cast<int>(info.resourceType());
        if (g_filter_cb(hooks, url.constData(), top.constData(), type,
                        info.resourceType() == QWebEngineUrlRequestInfo::ResourceTypeMainFrame,
                        method.constData()))
            info.block(true);
    }
};

class TabWebEngineView : public QWebEngineView {
public:
    void (*tabCb)(uint64_t, const char *, bool) = nullptr;
    uint64_t tabId = 0;
    QString foregroundLabel, backgroundLabel;
    QJsonArray contextItems;
    void (*contextCallback)(uint64_t,const char *,const char *,const char *) = nullptr;
    QUrl requestedImage;
    QMetaObject::Connection downloadConnection;
    void configureImageDownloads() {
        QObject::disconnect(downloadConnection);
        downloadConnection = connect(page()->profile(), &QWebEngineProfile::downloadRequested, this,
            [this](QWebEngineDownloadRequest *request) {
                if (requestedImage.isEmpty() || request->page() != page() || request->url() != requestedImage) return;
                requestedImage.clear();
                auto name = QFileDialog::getSaveFileName(this, {}, QDir(request->downloadDirectory()).filePath(request->downloadFileName()));
                if (name.isEmpty()) { request->cancel(); return; }
                QFileInfo file(name);
                request->setDownloadDirectory(file.absolutePath());
                request->setDownloadFileName(file.fileName());
                request->accept();
            });
    }
    // WebView::zoom and WebView::javascript. Both are per page in QtWebEngine, so they are kept
    // here and applied again to a page the view is given later (profile clearing swaps pages).
    double zoom = 1.0;
    bool scripts = true;
    // WebView::request_filter (the hooks token, 0 for none) and the page scripts
    // (WebView::user_script, ::user_style, the dayMessage shim). Kept here and given to every
    // page the view shows, like the settings above.
    DayInterceptor *interceptor = nullptr;
    QList<QWebEngineScript> userScripts;
    QPointer<QWebEnginePage> contentPage;
    void applyContent() {
        if (contentPage == page())
            return;
        contentPage = page();
        if (interceptor)
            page()->setUrlRequestInterceptor(interceptor);
        for (const auto &script : userScripts)
            page()->scripts().insert(script);
    }
    void applySettings() {
        applyContent();
        // Only the main world: with page scripts off, the app's own evaluation runs in the
        // application world instead (day_webview_eval).
        page()->settings()->setAttribute(QWebEngineSettings::JavascriptEnabled, scripts);
        if (!qFuzzyCompare(zoomFactor(), zoom))
            setZoomFactor(zoom);
    }
    void connectTabs() {
        QObject::disconnect(page(), &QWebEnginePage::newWindowRequested, this, nullptr);
        QObject::connect(page(), &QWebEnginePage::newWindowRequested, this,
            [this](QWebEngineNewWindowRequest &request) {
                if (!tabCb || !request.isUserInitiated() || request.requestedUrl().isEmpty()) return;
                auto url=request.requestedUrl().toEncoded();
                tabCb(tabId,url.constData(),request.destination()==QWebEngineNewWindowRequest::InNewBackgroundTab);
            });
    }
protected:
    void contextMenuEvent(QContextMenuEvent *event) override {
        if (!tabCb && contextItems.isEmpty()) { QWebEngineView::contextMenuEvent(event); return; }
        auto request = lastContextMenuRequest();
        auto menu = createStandardContextMenu();
        if (request && !contextItems.isEmpty()) {
            const auto document = url();
            for (const auto value : contextItems) {
                auto entry = value.toObject();
                auto target = entry.value("target").toString();
                bool link = target == "link", save = target == "download-image";
                auto address = link ? request->linkUrl() : request->mediaUrl();
                auto stock = link ? QWebEnginePage::OpenLinkInNewWindow :
                    QWebEnginePage::DownloadImageToDisk;
                if (link || save) menu->removeAction(pageAction(stock));
                if (link) {
                    menu->removeAction(pageAction(QWebEnginePage::OpenLinkInNewTab));
                    menu->removeAction(pageAction(QWebEnginePage::OpenLinkInNewBackgroundTab));
                }
                if ((!link && request->mediaType() != QWebEngineContextMenuRequest::MediaTypeImage) ||
                    (address.scheme() != "http" && address.scheme() != "https") || !address.userInfo().isEmpty() ||
                    address.host()=="day-resource.invalid" || address.host()=="day-assets.example") continue;
                auto action = menu->addAction(entry.value("label").toString());
                auto command = entry.value("id").toString();
                connect(action,&QAction::triggered,this,[this,address,document,command,save] {
                    if (url()!=document) return;
                    if (save) {
                        configureImageDownloads();
                        requestedImage=address;
                        page()->download(address);
                    } else {
                        contextCallback(tabId,command.toUtf8().constData(),address.toEncoded().constData(),document.toEncoded().constData());
                    }
                });
            }
        }
        if (tabCb && request && !request->linkUrl().isEmpty()) {
            const auto url = request->linkUrl().toEncoded();
            auto first = menu->actions().isEmpty() ? nullptr : menu->actions().first();
            auto foreground = new QAction(foregroundLabel, menu);
            auto background = new QAction(backgroundLabel, menu);
            QObject::connect(foreground, &QAction::triggered, this, [this,url] { tabCb(tabId,url.constData(),false); });
            QObject::connect(background, &QAction::triggered, this, [this,url] { tabCb(tabId,url.constData(),true); });
            menu->insertAction(first,foreground); menu->insertAction(first,background);
        }
        menu->exec(event->globalPos()); delete menu;
    }
};

class DayWebView : public QWidget {
public:
    QWebEngineView *view = nullptr;
    uint64_t id = 0;
    uint64_t session = 0;
    ~DayWebView() override {
        // Runs before ~QWidget deletes children, the only window in which the engine view can be
        // rescued from the container's destruction.
        if (session != 0 && view)
            view->setParent(nullptr);
    }
    void load(const QString &url) {
        if (view && !url.isEmpty()) {
            if (auto *page=dynamic_cast<DayWebPage *>(view->page())) {
                page->localBase.clear();
                page->localHtml.clear();
            }
            view->load(QUrl::fromUserInput(url));
        }
    }
};

// (Re)point a view's navigation reports at the node currently showing it. A retained view outlives
// the node that first realized it, so the old connection would report to a torn-down node.
static void day_webview_connect_url(QWebEngineView *v, uint64_t id,
                                    void (*cb)(uint64_t, const char *)) {
    QObject::disconnect(v, &QWebEngineView::loadFinished, nullptr, nullptr);
    QObject::connect(v, &QWebEngineView::loadFinished, [v, id, cb](bool ok) {
        if (!ok)
            return;
        // Same-URL reloads must also report ready; urlChanged fires too early
        // and does not run again when the document's URL is unchanged.
        QByteArray bytes = v->url().toString().toUtf8();
        cb(id, bytes.constData());
    });
}

// One view's page-state reporting: a context object owning the connections, so re-pointing a
// retained view at a new node drops the old ones with it, plus the last progress estimate and
// report (QtWebEngine signals progress but keeps no readable value of it).
class StateReporter : public QObject {
public:
    using QObject::QObject;
    uint64_t id = 0;
    int progress = 100;
    std::string last;
};
static std::map<QWebEngineView *, StateReporter *> g_reporters;

static void day_webview_report_state(QWebEngineView *v, StateReporter *r) {
    if (!g_state_cb)
        return;
    auto *history = v->page()->history();
    const bool loading = v->page()->isLoading();
    std::string text;
    text.push_back(loading ? '1' : '0');
    text.push_back(history->canGoBack() ? '1' : '0');
    text.push_back(history->canGoForward() ? '1' : '0');
    text.push_back('\x1f');
    // Built from integers, never `%f`: printf follows the C locale's decimal separator, and a
    // French or German locale wrote `0,50`, which the Rust decoder rejects along with the
    // whole report (title and history included).
    const int percent = loading ? std::clamp(r->progress, 0, 100) : 100;
    text += std::to_string(percent / 100);
    text.push_back('.');
    text.push_back(static_cast<char>('0' + (percent % 100) / 10));
    text.push_back(static_cast<char>('0' + percent % 10));
    text.push_back('\x1f');
    text += v->url().toString().toUtf8().constData();
    text.push_back('\x1f');
    text += v->title().toUtf8().constData();
    if (text == r->last)
        return;
    r->last = text;
    g_state_cb(r->id, text.c_str());
}

// (Re)point a view's page-state reports at `id`. Where things stand is reported on request
// (`day_webview_report_state_now`), once the node's handler exists: a report from inside
// `day_webview_new` reaches a node that cannot hear it yet.
static void day_webview_connect_state(QWebEngineView *v, uint64_t id) {
    auto known = g_reporters.find(v);
    if (known != g_reporters.end())
        delete known->second; // its `destroyed` handler erases the entry
    auto *r = new StateReporter(v);
    r->id = id;
    g_reporters[v] = r;
    QObject::connect(r, &QObject::destroyed, [v] { g_reporters.erase(v); });
    auto report = [v, r] { day_webview_report_state(v, r); };
    QObject::connect(v, &QWebEngineView::urlChanged, r, report);
    QObject::connect(v, &QWebEngineView::titleChanged, r, report);
    QObject::connect(v, &QWebEngineView::loadStarted, r, [r, report] { r->progress = 0; report(); });
    QObject::connect(v, &QWebEngineView::loadProgress, r, [r, report](int p) { r->progress = p; report(); });
    QObject::connect(v, &QWebEngineView::loadFinished, r, [r, report](bool) { r->progress = 100; report(); });
}

extern "C" {

void day_webview_set_state_cb(void (*cb)(uint64_t, const char *)) { g_state_cb = cb; }
void day_webview_set_content_cbs(bool (*filter)(uint64_t, const char *, const char *, int, bool, const char *),
                                 void (*message)(uint64_t, const char *)) {
    g_filter_cb = filter;
    g_message_cb = message;
}
void day_webview_set_files_cb(void (*cb)(uint64_t, uint64_t, const char *, bool)) { g_files_cb = cb; }

// Whether the node now showing this view answers file inputs itself (WebView::on_file_chooser).
// Set after day_webview_new, for a retained view as for a new one.
void day_webview_set_files(void *w, bool takes) {
    QWebEngineView *v = static_cast<DayWebView *>(w)->view;
    if (DayWebPage *page = v ? dynamic_cast<DayWebPage *>(v->page()) : nullptr)
        page->takesFiles = takes;
}

// The answer to a file input's question: the chosen paths joined by 0x1F, or nothing for no file.
void day_webview_files_answer(uint64_t prompt, const char *files) {
    auto known = g_file_questions.find(prompt);
    if (known == g_file_questions.end() || known->second->answered)
        return;
    FileQuestion *question = known->second;
    const QString joined = QString::fromUtf8(files ? files : "");
    if (!joined.isEmpty())
        question->files = joined.split(QChar(0x1f), Qt::SkipEmptyParts);
    question->answered = true;
    question->loop->quit();
}

// A view's node is going away: nothing will answer what its page still asks.
void day_webview_files_dismiss(void *w) {
    QWebEngineView *v = static_cast<DayWebView *>(w)->view;
    if (!v)
        return;
    for (auto &entry : g_file_questions) {
        FileQuestion *question = entry.second;
        if (question->page == v->page() && !question->answered) {
            question->answered = true;
            question->loop->quit();
        }
    }
}

// WebView::request_filter and the page scripts, before the first load (`day_webview_new` takes
// no page yet when `defer_load` is set). `scripts` is the Rust front-end's JSON array of
// {"source", "end", "main"}. A retained view keeps the scripts it was built with and only takes
// the new node's hooks.
void day_webview_content(void *w, uint64_t hooks, const char *scripts) {
    auto *tabs = dynamic_cast<TabWebEngineView *>(static_cast<DayWebView *>(w)->view);
    if (!tabs)
        return;
    if (hooks) {
        if (!tabs->interceptor)
            tabs->interceptor = new DayInterceptor(tabs);
        tabs->interceptor->hooks = hooks;
        tabs->page()->setUrlRequestInterceptor(tabs->interceptor);
    } else if (tabs->interceptor) {
        tabs->interceptor->hooks = 0;
    }
    if (!tabs->userScripts.isEmpty() || !scripts || !*scripts)
        return;
    int n = 0;
    for (const auto &value : QJsonDocument::fromJson(QByteArray(scripts)).array()) {
        const auto object = value.toObject();
        QWebEngineScript script;
        script.setName(QStringLiteral("day-user-script-%1").arg(n++));
        script.setSourceCode(object["source"].toString());
        script.setInjectionPoint(object["end"].toBool() ? QWebEngineScript::DocumentReady
                                                        : QWebEngineScript::DocumentCreation);
        script.setRunsOnSubFrames(!object["main"].toBool());
        script.setWorldId(QWebEngineScript::MainWorld);
        tabs->userScripts.append(script);
        tabs->page()->scripts().insert(script);
    }
    tabs->contentPage = tabs->page();
}

// Run `script` in the page's main world, answering nothing: a page message's reply.
void day_webview_run(void *w, const char *script) {
    if (QWebEngineView *v = static_cast<DayWebView *>(w)->view)
        v->page()->runJavaScript(QString::fromUtf8(script), QWebEngineScript::MainWorld);
}

void day_webview_html(void *w,const char *base,const char *html) {
    auto *view=static_cast<DayWebView *>(w)->view;
    if (!view) return;
    auto *page=dynamic_cast<DayWebPage *>(view->page());
    if (!page) return;
    page->localBase=QUrl(QString::fromUtf8(base));
    page->localHtml=QString::fromUtf8(html);
    page->restoreHtml();
}
static bool restore_html(void *w) {
    auto *view=static_cast<DayWebView *>(w)->view;
    auto *page=view ? dynamic_cast<DayWebPage *>(view->page()) : nullptr;
    return page && page->restoreHtml();
}
void day_webview_load_initial(void *w, const char *url) {
    static_cast<DayWebView *>(w)->load(QString::fromUtf8(url));
}

void *day_webview_new(const char *url, uint64_t id, void (*cb)(uint64_t, const char *),
                      uint64_t session, const char *profile_key, const char *profile_directory, bool private_mode, const char *inline_path_prefix,
                      void (*link_cb)(uint64_t, const char *), double zoom, bool javascript, bool defer_load) {
    DayWebView *w = new DayWebView();
    w->id = id;
    w->session = session;
    QVBoxLayout *lay = new QVBoxLayout(w);
    lay->setContentsMargins(0, 0, 0, 0);

    auto known = session != 0 ? g_sessions.find(session) : g_sessions.end();
    if (known != g_sessions.end()) {
        // Re-attach the retained engine: addWidget re-parents it. No load() here, so the page
        // comes back as it was left. An inline page's link reports must follow the node now
        // showing it, like the url reports below.
        QWebEngineView *v = known->second;
        // dynamic_cast, not qobject_cast: the shim compiles without moc, so DayWebPage carries
        // no Q_OBJECT metadata; plain RTTI is what identifies an inline page here.
        if (DayWebPage *p = dynamic_cast<DayWebPage *>(v->page()))
            p->id = id;
        day_webview_connect_url(v, id, cb);
        day_webview_connect_state(v, id);
        // The new node's settings: zoom at once, scripts from the next navigation on.
        if (auto *tabs = dynamic_cast<TabWebEngineView *>(v)) {
            tabs->zoom = zoom;
            tabs->scripts = javascript;
            tabs->applySettings();
        }
        lay->addWidget(v);
        w->view = v;
        return w;
    }

    auto *tabs = new TabWebEngineView();
    QWebEngineView *v = tabs;
    const QString prefix = QString::fromUtf8(inline_path_prefix ? inline_path_prefix : "");
    auto state=profileState(QString::fromUtf8(profile_key),QString::fromUtf8(profile_directory),private_mode);
    state->views.insert(v);
    QObject::connect(v,&QObject::destroyed,[state,v]{state->views.remove(v);});
    auto page=new DayWebPage(state->profile,v);
    page->id=id;page->pathPrefix=prefix;page->linkCb=link_cb;
    page->settings()->setUnknownUrlSchemePolicy(QWebEngineSettings::AllowAllUnknownUrlSchemes);
    v->setPage(page);
    v->settings()->setAttribute(QWebEngineSettings::FullScreenSupportEnabled, true);
    QObject::connect(v->page(), &QWebEnginePage::fullScreenRequested, v,
        [v, previous = Qt::WindowStates()](QWebEngineFullScreenRequest request) mutable {
            auto window = v->window();
            if (request.toggleOn()) {
                previous = window->windowState();
                window->showFullScreen();
            } else {
                window->setWindowState(previous);
            }
            request.accept();
        });
    day_webview_connect_url(v, id, cb);
    day_webview_connect_state(v, id);
    // WebView::zoom and WebView::javascript, before the first load. Chromium can drop a page's
    // zoom when a navigation moves it to another renderer, so a finished load restores it.
    tabs->zoom = zoom;
    tabs->scripts = javascript;
    tabs->applySettings();
    QObject::connect(v, &QWebEngineView::loadFinished, v, [tabs](bool) {
        if (!qFuzzyCompare(tabs->zoomFactor(), tabs->zoom))
            tabs->setZoomFactor(tabs->zoom);
    });
    lay->addWidget(v);
    w->view = v;
    if (session != 0)
        g_sessions[session] = v;
    // A view with request hooks or page scripts takes them first (day_webview_content), then its
    // first page (day_webview_load_initial).
    if (!defer_load)
        w->load(QString::fromUtf8(url));
    return w;
}

void day_webview_context_menu(void *w, const char *items, void (*callback)(uint64_t,const char *,const char *,const char *)) {
    auto self = static_cast<DayWebView *>(w);
    if (auto view = dynamic_cast<TabWebEngineView *>(self->view)) {
        view->tabId = self->id;
        view->contextCallback = callback;
        view->contextItems = QJsonDocument::fromJson(items).array();
    }
}

void day_webview_tabs(void *w, const char *foreground, const char *background,
                      void (*callback)(uint64_t,const char *,bool)) {
    auto self=static_cast<DayWebView *>(w);
    auto view=dynamic_cast<TabWebEngineView *>(self->view);
    if (!view) return;
    view->tabCb=callback; view->tabId=self->id;
    view->foregroundLabel=QString::fromUtf8(foreground);
    view->backgroundLabel=QString::fromUtf8(background);
    view->connectTabs();
}

void day_webview_set_eval_cb(void (*cb)(uint64_t, uint64_t, const char *)) { g_eval_cb = cb; }

void day_webview_eval(void *w, uint64_t req, const char *script) {
    DayWebView *self = static_cast<DayWebView *>(w);
    const uint64_t id = self->id;
    if (!self->view) {
        if (g_eval_cb) {
            const std::string e = day_webview_eval_error("no engine");
            g_eval_cb(id, req, e.c_str());
        }
        return;
    }
    const QByteArray request(script);
    if (request.startsWith("day-web-data:")) {
        auto data=QJsonDocument::fromJson(request.mid(13)).object();
        auto state=profileState(self->view->page()->profile());
        auto reply=[id,req](const QByteArray &json) {if(g_eval_cb){const auto payload=QByteArray("1\x1f")+json;g_eval_cb(id,req,payload.constData());}};
        if (!state) {if(g_eval_cb)g_eval_cb(id,req,day_webview_eval_error("profile unavailable").c_str());return;}
        const auto operation=data["operation"].toString();
        if(operation=="find") {
            QWebEnginePage::FindFlags flags;
            if(data["backwards"].toBool()) flags |= QWebEnginePage::FindBackward;
            self->view->page()->findText(data["text"].toString(),flags,[reply](const QWebEngineFindTextResult &result) {
                reply(result.numberOfMatches()>0 ? "true" : "false");
            });
            return;
        }
        if (operation == "print") {
            auto view = self->view;
            auto printer = std::make_shared<QPrinter>();
            auto dialog = new QPrintDialog(printer.get(), view);
            dialog->setAttribute(Qt::WA_DeleteOnClose);
            QObject::connect(dialog, &QDialog::accepted, view, [view, printer]() {
                // The printer must live until WebEngine completes the asynchronous job.
                QObject::connect(view, &QWebEngineView::printFinished, view,
                                 [printer](bool) {}, Qt::SingleShotConnection);
                view->print(printer.get());
            });
            dialog->open();
            reply("true");
            return;
        }
        if(operation=="pdf") {
            self->view->page()->printToPdf([reply](const QByteArray &pdf) {
                reply(QByteArray("\"")+pdf.toBase64()+"\"");
            });
            return;
        }
        if(operation=="navigation") {
            QJsonObject info{{"url",self->view->url().toString()},{"title",self->view->title()},{"can_go_back",self->view->page()->history()->canGoBack()},{"can_go_forward",self->view->page()->history()->canGoForward()},{"loading",self->view->page()->isLoading()}};
            reply(QJsonDocument(info).toJson(QJsonDocument::Compact));return;
        }
        if (operation=="snapshot") {
            // The view's own rendering of what it shows; grab() includes the engine's GPU child.
            QImage image=self->view->grab().toImage();
            if (image.isNull()) {if(g_eval_cb)g_eval_cb(id,req,day_webview_eval_error("snapshot failed").c_str());return;}
            const int width=data["width"].toInt();
            if (width>0 && image.width()>width) image=image.scaledToWidth(width,Qt::SmoothTransformation);
            QByteArray png;QBuffer buffer(&png);buffer.open(QIODevice::WriteOnly);
            if (!image.save(&buffer,"PNG")) {if(g_eval_cb)g_eval_cb(id,req,day_webview_eval_error("PNG encoding failed").c_str());return;}
            reply(QByteArray("\"")+png.toBase64()+"\"");return;
        }
        if (operation=="cookies") {
            const QUrl url(data["url"].toString());QStringList header;
            for (const auto &cookie:state->cookies) {
                const auto domain=cookie.domain().toLower();const auto bare=domain.startsWith('.')?domain.mid(1):domain;
                const auto path=cookie.path().isEmpty()?QString("/"):cookie.path();
                if ((url.host().toLower()==bare || (domain.startsWith('.') && url.host().toLower().endsWith("."+bare)))
                    && (!cookie.isSecure() || url.scheme()=="https")
                    && (url.path()==path || (url.path().startsWith(path) && (path.endsWith('/') || url.path().mid(path.size(),1)=="/")))
                    && (cookie.isSessionCookie() || cookie.expirationDate()>QDateTime::currentDateTimeUtc()))
                    header.append(QString::fromUtf8(cookie.name())+"="+QString::fromUtf8(cookie.value()));
            }
            auto json=QJsonDocument(QJsonArray{header.join("; ")}).toJson(QJsonDocument::Compact);reply(json.mid(1,json.size()-2));return;
        }
        if(operation=="set-cookie") {
            const auto cookies=QNetworkCookie::parseCookies(data["cookie"].toString().toUtf8());
            if(cookies.size()!=1){if(g_eval_cb)g_eval_cb(id,req,day_webview_eval_error("invalid Set-Cookie header").c_str());return;}
            const auto cookie=cookies.first();const QUrl origin(data["url"].toString());
            auto jar=state->profile->cookieStore();auto completed=std::make_shared<bool>(false);
            auto connections=std::make_shared<QList<QMetaObject::Connection>>();
            auto finish=[completed,connections,reply,id,req](bool accepted) {
                if(*completed)return;*completed=true;
                for(const auto &connection:*connections)QObject::disconnect(connection);
                if(accepted)reply("true");else if(g_eval_cb)g_eval_cb(id,req,day_webview_eval_error("cookie was not accepted").c_str());
            };
            connections->append(QObject::connect(jar,&QWebEngineCookieStore::cookieAdded,jar,[cookie,finish](const QNetworkCookie &added) {if(added.name()==cookie.name() && added.value()==cookie.value())finish(true);}));
            connections->append(QObject::connect(jar,&QWebEngineCookieStore::cookieRemoved,jar,[cookie,finish](const QNetworkCookie &removed) {if(removed.name()==cookie.name())finish(true);}));
            jar->setCookie(cookie,origin);
            QTimer::singleShot(3000,jar,[finish]{finish(false);});return;
        }
        if(operation=="clear") {
            // Qt has no public clear-all-site-storage API. Release EVERY page in this profile,
            // then its engine profile, before deleting its owned data/cache directories.
            struct PageInfo {QPointer<QWebEngineView> view;uint64_t id;QString prefix;void (*link)(uint64_t,const char *);bool files;};
            QList<PageInfo> pages;
            QList<QPointer<QWebEnginePage>> oldPages;
            for(auto v:state->views) {
                auto old=v->page();auto day=dynamic_cast<DayWebPage *>(old);
                pages.append({v,day?day->id:0,day?day->pathPrefix:QString(),day?day->linkCb:nullptr,day&&day->takesFiles});
                oldPages.append(old);
            }
            const auto directory=state->profile->persistentStoragePath();const auto cache=state->profile->cachePath();
            auto finish=[state,pages,directory,cache,reply,id,req] {
                auto profile=state->profile;
                QObject::connect(profile,&QObject::destroyed,QCoreApplication::instance(),[state,pages,directory,cache,reply,id,req] {
                    // Let Chromium's profile destruction unwind before touching its disk files.
                    auto cleanup=new QTimer(QCoreApplication::instance());
                    auto attempts=std::make_shared<int>(0);
                    QObject::connect(cleanup,&QTimer::timeout,QCoreApplication::instance(),[state,pages,directory,cache,reply,id,req,cleanup,attempts] {
                        state->cookies.clear();bool removed=true;
                        if(!state->privateMode){removed=(!QDir(directory).exists() || QDir(directory).removeRecursively());removed=(!QDir(cache).exists() || QDir(cache).removeRecursively()) && removed; }
                        if(!removed && ++*attempts < 50)return;
                        cleanup->stop();cleanup->deleteLater();
                        state->profile=makeProfile(state);
                        for(const auto &info:pages)if(info.view){QPointer<QWebEnginePage> old=info.view->page();auto page=new DayWebPage(state->profile,info.view);page->id=info.id;page->pathPrefix=info.prefix;page->linkCb=info.link;page->takesFiles=info.files;page->settings()->setUnknownUrlSchemePolicy(QWebEngineSettings::AllowAllUnknownUrlSchemes);info.view->setPage(page);if(auto tabs=dynamic_cast<TabWebEngineView *>(info.view.data())){tabs->connectTabs();tabs->applySettings();}if(old)old->deleteLater();}
                        if(removed)reply("true");else if(g_eval_cb)g_eval_cb(id,req,day_webview_eval_error("could not remove profile data").c_str());
                    });
                    cleanup->start(100);
                });
                profile->deleteLater();
            };
            // setPage schedules owned pages for deletion. Wait for the last one instead of
            // deleting them twice or destroying their profile while a page still references it.
            auto pending=std::make_shared<int>(oldPages.size());
            for(auto old:oldPages)if(old)QObject::connect(old,&QObject::destroyed,QCoreApplication::instance(),[pending,finish] {if(--*pending==0)finish();});
            auto temporary=new QWebEngineProfile(QCoreApplication::instance());
            auto temporaryPages=std::make_shared<int>(pages.size());
            for(const auto &info:pages)if(info.view) {
                auto page=new QWebEnginePage(temporary,info.view);
                QObject::connect(page,&QObject::destroyed,QCoreApplication::instance(),[temporary,temporaryPages] {if(--*temporaryPages==0)temporary->deleteLater();});
                info.view->setPage(page);
            }
            for(auto old:oldPages)if(old)old->deleteLater();
            if(oldPages.isEmpty())finish();
            return;
        }
        if(g_eval_cb)g_eval_cb(id,req,day_webview_eval_error("unknown storage operation").c_str());return;
    }
    // The main world (the default), matching WKWebView's `evaluateJavaScript`, so a script sees the
    // page's own globals on every backend alike.
    //
    // With page scripts off (WebView::javascript), JavascriptEnabled stops the main world only:
    // the script runs in the application world instead, which shares the page's DOM but not its
    // globals. A page without scripts has no globals of its own to see.
    //
    // Capture PODs only. Qt guarantees this callback runs even while the page is being destroyed,
    // and touching the page or view from there is undefined behavior; the guarantee is what keeps
    // the Rust future from leaking, and the constraint is the price of it.
    auto *tabs = dynamic_cast<TabWebEngineView *>(self->view);
    const quint32 world = tabs && !tabs->scripts ? QWebEngineScript::ApplicationWorld : QWebEngineScript::MainWorld;
    self->view->page()->runJavaScript(QString::fromUtf8(script), world, [id, req](const QVariant &v) {
        if (!g_eval_cb)
            return;
        if (!v.isValid()) {
            const std::string e = day_webview_eval_error("no result (page discarded)");
            g_eval_cb(id, req, e.c_str());
            return;
        }
        const QByteArray bytes = v.toString().toUtf8();
        g_eval_cb(id, req, bytes.constData());
    });
}

void day_webview_load(void *w, const char *url) {
    static_cast<DayWebView *>(w)->load(QString::fromUtf8(url));
}
void day_webview_back(void *w) {
    if (QWebEngineView *v = static_cast<DayWebView *>(w)->view)
        // Use history directly: the view action can remain disabled after local navigation.
        v->history()->back();
}
void day_webview_forward(void *w) {
    if (QWebEngineView *v = static_cast<DayWebView *>(w)->view)
        v->history()->forward();
}
void day_webview_stop(void *w) {
    if (QWebEngineView *v = static_cast<DayWebView *>(w)->view)
        v->stop();
}
void day_webview_force_reload(void *w) {
    if (restore_html(w)) return;
    if (auto *v = static_cast<DayWebView *>(w)->view)
        v->page()->triggerAction(QWebEnginePage::ReloadAndBypassCache);
}
void day_webview_report_state_now(void *w) {
    QWebEngineView *v = static_cast<DayWebView *>(w)->view;
    if (!v)
        return;
    auto known = g_reporters.find(v);
    if (known == g_reporters.end())
        return;
    known->second->last.clear();
    day_webview_report_state(v, known->second);
}
void day_webview_reload(void *w) {
    if (restore_html(w)) return;
    if (QWebEngineView *v = static_cast<DayWebView *>(w)->view)
        v->reload();
}
// Draw no background of the view's own (WebView::transparent): the page composites over what is
// behind the widget. The container QWidget paints nothing by default, so the page is the only
// layer that needed telling.
void day_webview_set_transparent(void *w) {
    if (QWebEngineView *v = static_cast<DayWebView *>(w)->view)
        v->page()->setBackgroundColor(Qt::transparent);
}
// WebView::zoom: QWebEnginePage's zoom factor, which applies at once.
void day_webview_set_zoom(void *w, double zoom) {
    if (auto *tabs = dynamic_cast<TabWebEngineView *>(static_cast<DayWebView *>(w)->view)) {
        tabs->zoom = zoom;
        tabs->applySettings();
    }
}
// WebView::javascript: the page's own setting, then a reload, since a running page cannot gain
// or lose its scripts.
void day_webview_set_javascript(void *w, bool enabled) {
    auto *tabs = dynamic_cast<TabWebEngineView *>(static_cast<DayWebView *>(w)->view);
    if (!tabs || tabs->scripts == enabled)
        return;
    tabs->scripts = enabled;
    tabs->applySettings();
    if (!restore_html(w)) tabs->reload();
}

} // extern "C"

#else // no Qt6WebEngineWidgets: degrade to a URL label (QtWidgets only, already linked by day-toolkit-qt-sys)

#include <QLabel>

class DayWebView : public QWidget {
public:
    QLabel *label = nullptr;
    uint64_t id = 0;
    void load(const QString &url) {
        if (label)
            label->setText(url);
    }
};

extern "C" {

void *day_webview_new(const char *url, uint64_t id, void (*cb)(uint64_t, const char *),
                      uint64_t session, const char *profile_key, const char *profile_directory, bool private_mode, const char *inline_path_prefix,
                      void (*link_cb)(uint64_t, const char *), double zoom, bool javascript, bool defer_load) {
    (void)cb;                 // no navigation to report without a real engine
    (void)defer_load;
    (void)zoom; (void)javascript; // nor a page to zoom or script
    (void)profile_key; (void)profile_directory; (void)private_mode;
    (void)session;            // nothing to retain either
    (void)inline_path_prefix; // and no engine to police; the label shows the qrc URL
    (void)link_cb;
    DayWebView *w = new DayWebView();
    w->id = id;
    QVBoxLayout *lay = new QVBoxLayout(w);
    lay->setContentsMargins(0, 0, 0, 0);
    QLabel *l = new QLabel();
    l->setText(QString::fromUtf8(url));
    l->setAlignment(Qt::AlignTop | Qt::AlignLeft);
    l->setTextInteractionFlags(Qt::TextSelectableByMouse);
    lay->addWidget(l);
    w->label = l;
    return w;
}
void day_webview_set_transparent(void *w) {
    (void)w; // a label paints no background of its own already
}
void day_webview_set_zoom(void *, double) {}
void day_webview_set_javascript(void *, bool) {}
void day_webview_set_content_cbs(bool (*filter)(uint64_t, const char *, const char *, int, bool, const char *),
                                 void (*message)(uint64_t, const char *)) {
    g_filter_cb = filter;
    g_message_cb = message;
}
void day_webview_set_files_cb(void (*cb)(uint64_t, uint64_t, const char *, bool)) { g_files_cb = cb; }
void day_webview_set_files(void *, bool) {}
void day_webview_files_answer(uint64_t, const char *) {}
void day_webview_files_dismiss(void *) {}
void day_webview_content(void *, uint64_t, const char *) {}
void day_webview_run(void *, const char *) {}
void day_webview_html(void *,const char *,const char *) {}
void day_webview_load_initial(void *w, const char *url) {
    static_cast<DayWebView *>(w)->load(QString::fromUtf8(url));
}

void day_webview_load(void *w, const char *url) {
    static_cast<DayWebView *>(w)->load(QString::fromUtf8(url));
}
void day_webview_back(void *) {}
void day_webview_forward(void *) {}
void day_webview_stop(void *) {}
void day_webview_reload(void *) {}
void day_webview_force_reload(void *) {}
void day_webview_report_state_now(void *) {}

void day_webview_context_menu(void *,const char *,void (*)(uint64_t,const char *,const char *,const char *)) {}
void day_webview_tabs(void *, const char *, const char *, void (*)(uint64_t,const char *,bool)) {}
void day_webview_set_state_cb(void (*cb)(uint64_t, const char *)) { g_state_cb = cb; }
void day_webview_set_eval_cb(void (*cb)(uint64_t, uint64_t, const char *)) { g_eval_cb = cb; }

// No engine to evaluate in, but the reply is still mandatory: the Rust future is only resolved by a
// callback, so staying silent here would hang the caller forever.
void day_webview_eval(void *w, uint64_t req, const char *script) {
    (void)script;
    if (g_eval_cb) {
        const std::string e = day_webview_eval_error("no Qt6 WebEngine in this build");
        g_eval_cb(static_cast<DayWebView *>(w)->id, req, e.c_str());
    }
}

} // extern "C"

#endif
