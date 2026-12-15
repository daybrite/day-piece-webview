// Copyright © The Daybrite Project
// SPDX-License-Identifier: MPL-2.0

// day-piece-webview: the HarmonyOS half of the piece (docs/extending.md, docs/webview.md).
//
// The ArkUI C node API has no Web node kind (native_node.h stops at the container types), so the
// component is declared here in ArkTS, built into a BuilderNode, and handed to Day as a FrameNode
// the native tree mounts like any other node. `day build` stages this file into the app's hvigor
// project and generates the aggregator that registers `dayPiece` with the shim.
//
// Commands arrive as the piece's own vocabulary ('load' | 'back' | 'forward' | 'stop' | 'reload')
// and are applied through the ArkTS WebviewController; the settings ('zoom' | 'javascript' |
// 'desktop') through the component's attributes or the controller's user agent. Navigation
// reports the current URL back through `pieceEvent`, which reaches the piece's Rust front-end as
// an `Event::Custom`, so a bound text field follows along exactly as it does on the other
// backends.

import { BuilderNode, FrameNode, UIContext } from '@kit.ArkUI';
import { promptAction } from '@kit.ArkUI';
import { webview } from '@kit.ArkWeb';
import { print } from '@kit.BasicServicesKit';
import { fileIo as fs, fileUri, picker } from '@kit.CoreFileKit';
import { common } from '@kit.AbilityKit';
import nativeEntry from 'libentry.so';
import { DayPieceModule } from '../DayPiece';
import { Controller, evalError, messageReport } from './Controller';

// One live web view: its BuilderNode (which owns the component) and the controller commands go
// through. Held until Day disposes the node; a Web engine instance is expensive and does not go
// away with its FrameNode.
class DayWebViewInstance {
  node: BuilderNode<[DayWebViewParams]>;
  controller: Controller;
  // What the builder was built from: a setting held in it changes by updating the node with it.
  params: DayWebViewParams;

  constructor(node: BuilderNode<[DayWebViewParams]>, controller: Controller, params: DayWebViewParams) {
    this.node = node;
    this.controller = controller;
    this.params = params;
  }
}

// The page side of WebView::on_script_message: the dayMessage shim posts its envelope here, and
// the report reaches the Rust front-end on num -8.
class DayMessageHost {
  id: number = 0;
  disposed: () => boolean = () => false;
  post(envelope: string): void {
    const report: string = messageReport(envelope);
    if (report !== '' && !this.disposed()) {
      nativeEntry.pieceEvent(this.id, report, -8);
    }
  }
}

class ContentProps {
  filter: boolean = false;
  messages: boolean = false;
  scripts: string = '';
}

interface WebMenuEntry {
  id: string;
  label: string;
  target: string;
}
interface MenuChoice {
  label: string;
  run: () => void;
}

// ArkWeb writes the response using the originating controller. Export the completed
// file through DocumentsUI so the user can reach it outside the app sandbox.
class ImageDownloads {
  delegate: webview.WebDownloadDelegate = new webview.WebDownloadDelegate();
  pending: Set<string> = new Set<string>();
  files: Map<string,string> = new Map<string,string>();
  private ctx: common.UIAbilityContext;
  private controller: webview.WebviewController;
  constructor(ctx:common.UIAbilityContext, controller:webview.WebviewController) {
    this.ctx=ctx;
    this.controller=controller;
    this.delegate.onBeforeDownload((item: webview.WebDownloadItem) => {
      if (!this.pending.delete(item.getUrl())) { item.cancel(); return; }
      const path=this.ctx.cacheDir + '/day-image-' + encodeURIComponent(item.getGuid());
      this.files.set(item.getGuid(),path);
      item.start(path);
    });
    this.delegate.onDownloadFinish((item: webview.WebDownloadItem) => { this.exportFile(item); });
    this.delegate.onDownloadFailed((item: webview.WebDownloadItem) => { this.cleanup(item.getGuid()); });
    this.controller.setDownloadDelegate(this.delegate);
  }
  start(url:string):void {
    if (this.pending.has(url)) return;
    this.pending.add(url);
    try { this.controller.startDownload(url); }
    catch (err) { this.pending.delete(url);throw new Error(String(err)); }
  }
  cleanup(id:string):void {
    const path=this.files.get(id);
    this.files.delete(id);
    if (path) { try { fs.unlinkSync(path); } catch (_) {} }
  }
  async exportFile(item:webview.WebDownloadItem):Promise<void> {
    const id=item.getGuid();
    const path=this.files.get(id);
    if (!path) return;
    try {
      const options=new picker.DocumentSaveOptions();
      options.newFileNames=[item.getSuggestedFileName().split(/[\\/]/).pop() || 'image'];
      const uris=await new picker.DocumentViewPicker(this.ctx).save(options);
      if (uris.length) {
        const file=fs.openSync(uris[0],fs.OpenMode.READ_WRITE | fs.OpenMode.TRUNC);
        try { fs.copyFileSync(path,file.fd); } finally { fs.closeSync(file); }
      }
    } finally { this.cleanup(id); }
  }
}

class DayWebViewParams {
  id: number = 0;
  menu: WebMenuEntry[] = [];
  downloads: ImageDownloads | undefined = undefined;
  tabs: boolean = false;
  foregroundLabel: string = '';
  backgroundLabel: string = '';
  ui: UIContext | undefined = undefined;
  html: string = '';
  url: string = '';
  // Inline mode (docs/webview.md): the URL prefix of the bundled site under rawfile ('' =
  // remote mode). A main-document navigation outside it is blocked in onLoadIntercept and
  // reported with num -1; the piece's Rust front-end runs the app's LinkPolicy.
  inlinePrefix: string = '';
  // WebView::transparent: the component draws no background of its own, so a page whose own
  // background is transparent shows the app behind it.
  transparent: boolean = false;
  resources: boolean = false;
  // The first page waits for the controller (src stays about:blank): a desktop agent can only
  // be set through it, and the first load must already carry it.
  deferLoad: boolean = false;
  // WebView::zoom (as ArkWeb's text zoom percentage) and WebView::javascript.
  textZoom: number = 100;
  scripts: boolean = true;
  privateMode: boolean = false;
  // Content blocking and page scripts (docs/webview.md): a request filter waits for the native
  // scheme handler before the first page, like a provider; `startScripts` is one document-start
  // script (the app's, in order); `messages` names the page message handlers, reached through
  // the `__dayMessageHost` proxy.
  filter: boolean = false;
  startScripts: string = '';
  messages: boolean = false;
  // WebView::on_file_chooser: the app answers this view's file inputs.
  files: boolean = false;
  messageHost: DayMessageHost = new DayMessageHost();
  controller: webview.WebviewController;
  state: Controller;
  constructor(controller: webview.WebviewController, state: Controller) {
    this.controller = controller;
    this.state = state;
  }
}

// A file input the app answers itself (WebView::on_file_chooser). It waits here, under the id
// its report carried, until the 'files' command brings the answer or its view goes away.
class FileQuestion {
  view: number;
  result: FileSelectorResult;
  constructor(view: number, result: FileSelectorResult) {
    this.view = view;
    this.result = result;
  }
}
interface FileAnswer {
  ok?: boolean;
  paths?: string[];
}
const fileQuestions: Map<number, FileQuestion> = new Map();
let nextFileQuestion: number = 1;

// `answer` is the front-end's JSON `{ok, paths}`. ArkWeb reads file URIs, so a path in the app's
// sandbox (where Day's picker copies a picked document) becomes one. No path gives the input
// nothing, as a closed chooser does.
function answerFiles(question: number, answer: string): void {
  const waiting: FileQuestion | undefined = fileQuestions.get(question);
  if (waiting === undefined) {
    return;
  }
  fileQuestions.delete(question);
  let files: string[] = [];
  try {
    const parsed: FileAnswer = JSON.parse(answer) as FileAnswer;
    if (parsed.ok === true && parsed.paths !== undefined) {
      files = parsed.paths.map((path: string): string =>
        path.startsWith('/') ? fileUri.getUriFromPath(path) : path);
    }
  } catch (err) {
    files = [];
  }
  try {
    waiting.result.handleFileList(files);
  } catch (err) {
    console.error(`day-piece-webview: file answer refused: ${err}`);
  }
}

const TAB_MODIFIER_SCRIPT: string = "(()=>{const click=e=>{const a=e.composedPath().find(n=>n?.tagName==='A'&&n.href);if(!a||!(e.metaKey||e.ctrlKey||e.button===1))return;e.preventDefault();e.stopImmediatePropagation();location.href='day-tab://open/'+(e.shiftKey?'0':'1')+'/'+encodeURIComponent(a.href);};addEventListener('click',click,true);addEventListener('auxclick',click,true);})();";

// The document-start scripts: the tab modifier hook, then the app's page scripts as one script
// (the Rust front-end joins them in order, so ArkWeb's ordering of script items cannot reorder
// them).
function startScripts(params: DayWebViewParams): ScriptItem[] {
  const scripts: ScriptItem[] = [];
  if (params.tabs) {
    scripts.push({ script: TAB_MODIFIER_SCRIPT, scriptRules: ['*'] });
  }
  if (params.startScripts !== '') {
    scripts.push({ script: params.startScripts, scriptRules: ['*'] });
  }
  return scripts;
}

// The component. `onPageEnd` fires for every committed navigation, including in-page link taps,
// which is what keeps the URL bar current. `onLoadIntercept` sees each main-document request
// before it loads, which is where an inline site's link policy runs (subresources go through a
// different callback and are never policed).
@Builder
function dayWebViewBuilder(params: DayWebViewParams) {
  // No percentage sizing: a BuilderNode is built detached, so '100%' resolves against the whole
  // window and the Web would cover the page. Day owns layout and sets this node's position + size
  // through the ArkUI C API like every other leaf, which is what the piece's `fill_measure` asks
  // for on every other backend too.
  Web({ src: params.resources || params.filter || params.deferLoad ? 'about:blank' : params.url, controller: params.controller, incognitoMode: params.privateMode })
    .backgroundColor(params.transparent ? Color.Transparent : Color.White)
    // Page scripts only: `runJavaScript` still runs the app's evaluation with them off.
    .javaScriptAccess(params.scripts)
    // Text zoom, like Android WebView's: it persists across navigations and reflows the text.
    .textZoomRatio(params.textZoom)
    .domStorageAccess(true)
    .multiWindowAccess(params.tabs)
    // The page message host (WebView::on_script_message); no methods without handlers.
    .javaScriptProxy({object: params.messageHost, name: '__dayMessageHost',
      methodList: params.messages ? ['post'] : [], controller: params.controller})
    .javaScriptOnDocumentStart(startScripts(params))
    // An `<input type=file>`. ArkWeb shows its own chooser unless this returns true, which it
    // does only for an app that answers file inputs itself (WebView::on_file_chooser). The
    // report is the front-end's prompt (num -11); the 'files' command brings the answer.
    .onShowFileSelector((event) => {
      if (!params.files || event === undefined) {
        return false;
      }
      const mode: FileSelectorMode = event.fileSelector.getMode();
      if (mode !== FileSelectorMode.FileOpenMode && mode !== FileSelectorMode.FileOpenMultipleMode) {
        return false;
      }
      const question: number = nextFileQuestion++;
      fileQuestions.set(question, new FileQuestion(params.id, event.result));
      nativeEntry.pieceEvent(params.id, JSON.stringify({kind:'files',id:question,
        accept:event.fileSelector.getAcceptType(),
        multiple:mode === FileSelectorMode.FileOpenMultipleMode}), -11);
      return true;
    })
    .onWindowNew((event) => {
      if (params.tabs && event.isUserTrigger && event.targetUrl !== '') {
        nativeEntry.pieceEvent(params.id,JSON.stringify({url:event.targetUrl,background:false}),-4);
      }
    })
    .onContextMenuShow((event) => {
      if (!event || !params.ui) return false;
      const link=event.param.getLinkUrl();
      const image=event.param.getMediaType()===ContextMenuMediaType.Image ? event.param.getSourceUrl() : '';
      const document=params.controller.getUrl();
      const choices: MenuChoice[]=[];
      for (const entry of params.menu) {
        const url=entry.target==='link' ? link : image;
        if (!/^https?:\/\//i.test(url)) continue;
        if (entry.target==='download-image') {
          choices.push({label:entry.label, run:()=>{
            const ctx=params.ui?.getHostContext() as common.UIAbilityContext;
            if (!params.downloads) params.downloads=new ImageDownloads(ctx,params.controller);
            params.downloads.start(url);
          }});
        } else {
          choices.push({label:entry.label,run:()=>{
            nativeEntry.pieceEvent(params.id,JSON.stringify({id:entry.id,url:url,document:document}),-13);
          }});
        }
      }
      if (params.tabs && link) {
        choices.push({label:params.foregroundLabel,run:()=>nativeEntry.pieceEvent(params.id,JSON.stringify({url:link,background:false}),-4)});
        choices.push({label:params.backgroundLabel,run:()=>nativeEntry.pieceEvent(params.id,JSON.stringify({url:link,background:true}),-4)});
      }
      if (!choices.length) return false;
      const buttons:[promptAction.Button,promptAction.Button?,promptAction.Button?,promptAction.Button?,promptAction.Button?,promptAction.Button?]=[
        {text:choices[0].label,color:'#007DFF'}
      ];
      choices.slice(1,6).forEach((choice:MenuChoice)=>{ buttons.push({text:choice.label,color:'#007DFF'}); });
      params.ui.getPromptAction().showActionMenu({buttons:buttons}).then((result)=>{
        if (!params.state.isDisposed() && params.controller.getUrl()===document) choices[result.index]?.run();
      }).catch(()=>{});
      return true;
    })
    .onControllerAttached(() => {
      console.info(`day-piece-webview: controller attached for ${params.id}`);
      setTimeout(() => {params.state.attach();if(params.resources||params.filter)nativeEntry.pieceEvent(params.id,'day-web-'+params.id,-3);}, 0);
    })
    .onSearchResultReceive((event) => {
      if (event) params.state.searchResult(event.numberOfMatches, event.isDoneCounting);
    })
    .onPageBegin(() => { params.state.setLoading(true); })
    // Live page state (WebView::page_state): the controller re-reads and reports on each change.
    .onTitleReceive(() => { params.state.report(); })
    .onProgressChange((event) => {
      if (event !== undefined) {
        params.state.setProgress(event.newProgress);
      }
    })
    .onRefreshAccessedHistory(() => { params.state.report(); })
    .onPageEnd((event) => {
      params.state.setLoading(false);
      if (event !== undefined && !params.state.isDisposed()) {
        if (event.url === 'about:blank' && params.html !== '') return;
        console.info(`day-piece-webview: page loaded: ${event.url}`);
        nativeEntry.pieceEvent(params.id, event.url);
      }
    })
    .onLoadIntercept((event) => {
      if (event !== undefined && params.tabs && !params.state.isDisposed()) {
        const request: string = event.data.getRequestUrl();
        if (request.startsWith('day-tab://open/')) {
          const parts: string[] = request.substring('day-tab://open/'.length).split('/');
          nativeEntry.pieceEvent(params.id,JSON.stringify({url:decodeURIComponent(parts.slice(1).join('/')),background:parts[0]==='1'}),-4);
          return true;
        }
      }
      if (event === undefined || params.state.isDisposed() ||
        (params.inlinePrefix === '' && params.state.localBase() === '') || !event.data.isMainFrame()) {
        return false; // remote mode and subframes do not dispatch app navigation
      }
      const url: string = event.data.getRequestUrl();
      const base = params.state.localBase();
      if ((base !== '' ? (url.split('#')[0] === base.split('#')[0] || url.startsWith('data:')) :
        url.startsWith(params.inlinePrefix)) || url === 'about:blank') {
        return false; // in-site: let the engine navigate
      }
      // Leaving the site: block and report (num -1 = the link report); the Rust side runs the
      // app's LinkPolicy, system browser by default.
      nativeEntry.pieceEvent(params.id, url, -1);
      return true;
    })
    .onErrorReceive((event) => {
      params.state.setLoading(false);
      if (event !== undefined) {
        console.error(`day-piece-webview: load failed: ${event.request.getRequestUrl()}: ` +
          `${event.error.getErrorCode()} ${event.error.getErrorInfo()}`);
      }
    })
    .onRenderExited((event) => {
      const reason: string = `renderer exited: ${event?.renderExitReason}`;
      console.error(`day-piece-webview: ${reason}`);
      params.state.fail(reason);
    })
}

const instances: Map<number, DayWebViewInstance> = new Map();

function make(ui: UIContext, id: number, props: string): FrameNode | undefined {
  // Decline where the system has no web engine rather than mount a component that cannot render.
  // A `Web` whose engine fails to load still creates its RosenWeb surface, and that surface wedges
  // the window's compositor for the rest of the process: every later frame goes stale, which is
  // far worse than Day's placeholder leaf. Declining reports the placeholder instead, exactly as
  // the GTK arm does where WebKitGTK is absent.
  if (!canIUse('SystemCapability.Web.Webview.Core')) {
    console.warn('day-piece-webview: no SystemCapability.Web.Webview.Core — rendering a placeholder');
    return undefined;
  }
  // The capability bit alone does not prove the engine's native libraries can load.
  // Initialize before constructing a Web surface and preserve loader diagnostics in hilog.
  if (!initializeEngine()) {
    return undefined;
  }
  const controller: webview.WebviewController = new webview.WebviewController('day-web-'+id);
  const state: Controller = new Controller(controller, (request: number, payload: string) => {
    nativeEntry.pieceEvent(id, payload, request);
  });
  const params: DayWebViewParams = new DayWebViewParams(controller, state);
  params.id = id;
  params.ui = ui;
  if (canIUse('SystemCapability.Print.PrintFramework')) {
    state.printPage = async (): Promise<void> => {
      const title = controller.getTitle() || controller.getUrl();
      const adapter = controller.createWebPrintDocumentAdapter(title);
      await print.print(title, adapter, {}, ui.getHostContext() as common.UIAbilityContext);
    };
  }
  // Inline mode arrives as `day-inline<US><root>[<US><start>]` (0x1F-separated, the piece's own
  // props encoding): the site lives under rawfile `day/<root>/` (resources/arkui.rs staging),
  // which ArkWeb browses through `resource://rawfile/` URLs, so relative references resolve
  // within it natively.
  const SEP: string = '\u001F';
  // A transparent view leads with its own marker (lib-arkui.rs), ahead of everything below.
  let rest: string = props;
  // Settings other than the defaults lead with theirs, outermost:
  // `day-settings<US><text zoom percent><US><desktop 0/1><US><scripts 0/1><US>`.
  // Content blocking and page scripts lead with theirs, outermost of all:
  // `day-content<US><JSON {filter, messages, scripts}><US>`. JSON escapes control characters,
  // so the separator cannot occur inside it.
  if (rest.startsWith('day-content' + SEP)) {
    const from: number = ('day-content' + SEP).length;
    const to: number = rest.indexOf(SEP, from);
    try {
      const content: ContentProps = JSON.parse(rest.substring(from, to)) as ContentProps;
      params.filter = content.filter === true;
      params.messages = content.messages === true;
      params.startScripts = typeof content.scripts === 'string' ? content.scripts : '';
    } catch (err) {
      console.error(`day-piece-webview: content props: ${err}`);
    }
    rest = rest.substring(to + 1);
  }
  params.messageHost.id = id;
  params.messageHost.disposed = () => state.isDisposed();
  let desktop: boolean = false;
  if (rest.startsWith('day-settings' + SEP)) {
    const settings: string[] = rest.split(SEP);
    params.textZoom = Number(settings[1]);
    desktop = settings[2] === '1';
    params.scripts = settings[3] !== '0';
    rest = settings.slice(4).join(SEP);
  }
  if (rest.startsWith('day-menu'+SEP)) {
    const parts=rest.split(SEP);
    params.menu=JSON.parse(parts[1]) as WebMenuEntry[];
    rest=parts.slice(2).join(SEP);
  }
  if (rest.startsWith('day-tabs'+SEP)) {
    const labels: string[] = rest.split(SEP);
    params.tabs=true;params.foregroundLabel=labels[1];params.backgroundLabel=labels[2];
    rest=labels.slice(3).join(SEP);
  }
  if (rest.startsWith('day-files'+SEP)) {params.files=true;rest=rest.substring(('day-files'+SEP).length);}
  if (rest.startsWith('day-private'+SEP)) {params.privateMode=true;state.setPrivate(true);rest=rest.substring(('day-private'+SEP).length);}
  // `day-resource-site` is a provider's own site, policed by its base below; `day-resource` is a
  // provider attached to an ordinary view, which browses anywhere.
  let resourceSite: boolean = false;
  if (rest.startsWith('day-resource-site'+SEP)) {params.resources=true;resourceSite=true;rest=rest.substring(('day-resource-site'+SEP).length);}
  else if (rest.startsWith('day-resource'+SEP)) {params.resources=true;rest=rest.substring(('day-resource'+SEP).length);}
  if (rest.startsWith('day-transparent' + SEP)) {
    params.transparent = true;
    rest = rest.substring(('day-transparent' + SEP).length);
  }
  if (rest.startsWith('day-html' + SEP)) {
    params.html = rest.substring(('day-html' + SEP).length);
    params.url = 'about:blank';
  } else if (rest.startsWith('day-inline' + SEP)) {
    const parts: string[] = rest.split(SEP);
    const root: string = parts.length > 1 ? parts[1] : '';
    const start: string = parts.length > 2 && parts[2] !== '' ? parts[2] : 'index.html';
    params.inlinePrefix = 'resource://rawfile/day/' + root + '/';
    params.url = params.inlinePrefix + start;
  } else {
    params.url = rest;
    if(resourceSite)params.inlinePrefix=rest.substring(0,rest.indexOf('/','https://day-resource.invalid/'.length)+1);
  }
  if (desktop) {
    // Queued until the controller attaches, then run in order: the agent, then the first page
    // (a provider's view loads its first page itself, once its scheme is installed).
    state.command('desktop', '1');
    if (!params.resources && !params.filter && !params.html) {
      params.deferLoad = true;
      state.command('load', params.url);
    }
  }
  if (params.html && !params.resources && !params.filter) {
    state.command('html', params.html);
  }
  const node: BuilderNode<[DayWebViewParams]> = new BuilderNode(ui);
  try {
    node.build(wrapBuilder<[DayWebViewParams]>(dayWebViewBuilder), params);
    const frame: FrameNode | null = node.getFrameNode();
    if (frame !== null) {
      instances.set(id, new DayWebViewInstance(node, state, params));
      return frame;
    }
  } catch (err) {
    console.error(`day-piece-webview: component creation failed: ${err}`);
  }
  state.dispose();
  node.dispose();
  return undefined;
}

let engineInitialized: boolean = false;
function initializeEngine(): boolean {
  if (engineInitialized) {
    return true;
  }
  try {
    webview.WebviewController.initializeWebEngine();
    console.info('day-piece-webview: engine initialization requested');
    engineInitialized = true;
    return true;
  } catch (err) {
    console.error(`day-piece-webview: engine initialization failed: ${err}`);
    return false;
  }
}

function update(id: number, cmd: string, arg: string): void {
  const live: DayWebViewInstance | undefined = instances.get(id);
  if (cmd === 'eval') {
    const separator: number = arg.indexOf('\u001F');
    const request: number = Number(arg.substring(0, separator));
    if (live === undefined) {
      // A declined/failed builder must answer too; otherwise the Rust future never resolves.
      nativeEntry.pieceEvent(id, evalError('no live web view'), request);
    } else {
      live.controller.evaluate(request, arg.substring(separator + 1));
    }
    return;
  }
  // The app's answer to a file input: `<question><US><JSON {ok, paths}>`.
  if (cmd === 'files') {
    const separator: number = arg.indexOf('\u001F');
    answerFiles(Number(arg.substring(0, separator)), arg.substring(separator + 1));
    return;
  }
  if (live === undefined) {
    return;
  }
  // Settings (WebView::zoom, WebView::javascript): Web attributes, applied by updating the
  // builder with the changed parameters. A page cannot gain or lose its scripts while it runs.
  if (cmd === 'zoom' || cmd === 'javascript') {
    if (cmd === 'zoom') {
      live.params.textZoom = Number(arg);
    } else {
      live.params.scripts = arg === '1';
    }
    live.node.update(live.params);
    if (cmd === 'javascript') {
      live.controller.command('reload', '');
    }
    return;
  }
  // A filtered view's first page, once its scheme handler is installed: the Rust side asks
  // for it with an empty URL, since an inline site's address is composed here.
  if (cmd === 'load' && live.params.html && (arg === '' || arg === 'about:blank')) {
    live.controller.command('html', live.params.html);
  } else {
    if (cmd === 'html') live.params.html = arg;
    if (cmd === 'load') live.params.html = '';
    live.controller.command(cmd, cmd === 'load' && arg === '' ? live.params.url : arg);
  }
  // WebView::desktop_mode: a new agent, then the page again so the site answers it.
  if (cmd === 'desktop') {
    live.controller.command('reload', '');
  }
}

function dispose(id: number): void {
  const live: DayWebViewInstance | undefined = instances.get(id);
  // An unanswered file input goes with its view: ArkWeb waits on every one it asked about.
  fileQuestions.forEach((waiting: FileQuestion, question: number) => {
    if (waiting.view === id) {
      answerFiles(question, '');
    }
  });
  if (live !== undefined) {
    instances.delete(id);
    live.controller.dispose();
    live.node.dispose();
  }
}

// A dayscript screenshot waits for every live view's renderer frame (Controller.settle),
// all views at once.
function settle(): Promise<void> {
  const waits: Promise<void>[] = [];
  instances.forEach((live: DayWebViewInstance) => { waits.push(live.controller.settle()); });
  return Promise.all(waits).then((): void => {});
}

export const dayPiece: DayPieceModule = {
  kind: 'day.piece.webview',
  make: make,
  update: update,
  dispose: dispose,
  settle: settle
};
