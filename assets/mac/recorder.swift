// Captures and records right on the Mac, using macOS's built-in web view.
//   recorder inspect <web/> <out/> <seconds> <t,t,...>   captures the marks + the middle of each scene (450 wide), writes check.json {scenes, text, problems}
//   recorder video   <web/> <out/> <seconds>             records 30 frames/second to p0.mp4... and l.txt
//   recorder layers  <web/> <out/> <seconds> <k,k,...>   like video but hides the captions (.cap), sets keyframes at frames k so cutting scenes needs no re-compression, writes cap.json
import AppKit
import WebKit
let A = CommandLine.arguments
guard A.count >= 5, let dur = Double(A[4]) else { print("recorder inspect|video|layers <web> <out> <seconds> [marks]"); exit(64) }
let size = (ProcessInfo.processInfo.environment["TAKEWORKS_FRAME_SIZE"] ?? "").split(separator: "x").compactMap { Int($0) }, frameWidth = size.count == 2 ? size[0] : 1080, frameHeight = size.count == 2 ? size[1] : 1920  // frame size
let web = URL(fileURLWithPath: A[2], isDirectory: true), output = URL(fileURLWithPath: A[3], isDirectory: true)
// The page check is shared with takeworks-frames, so both judge a page the same way
guard let check = ProcessInfo.processInfo.environment["TAKEWORKS_PAGE_CHECK"], let code = try? String(contentsOfFile: check, encoding: .utf8), let start = code.range(of: "\n() =>") else { print("TAKEWORKS_PAGE_CHECK does not name the page check"); exit(64) }
let DOC = String(code[code.index(after: start.lowerBound)...]).trimmingCharacters(in: .whitespacesAndNewlines)
// The same for the watch over footage
guard let watch = try? String(contentsOf: URL(fileURLWithPath: check).deletingLastPathComponent().appendingPathComponent("page-footage.js"), encoding: .utf8) else { print("page-footage.js is not next to the page check"); exit(64) }
let FOOTAGE = watch
struct Failure: Error, CustomStringConvertible { let description: String }
/// Now and then a page never answers again. Without a limit the program would wait forever.
struct Stuck: Error, CustomStringConvertible { let description = "the page stopped answering" }
@MainActor func within<T>(_ seconds: Double, _ step: @escaping @MainActor () async throws -> T) async throws -> T {
  try await withCheckedThrowingContinuation { (waiting: CheckedContinuation<T, Error>) in
    var isOver = false
    func finish(_ result: Result<T, Error>) { if !isOver { isOver = true; waiting.resume(with: result) } }
    Task { @MainActor in do { finish(.success(try await step())) } catch { finish(.failure(error)) } }
    Task { @MainActor in try? await Task.sleep(nanoseconds: UInt64(seconds * 1e9)); finish(.failure(Stuck())) }
  }
}
/// The footage of a moment did not come, so a picture would show another moment or nothing.
struct Late: Error, CustomStringConvertible { let description = "the footage did not come in time" }
/// Does a step on the page, and once more on a new page when it is stuck or its footage does not come.
@MainActor func onPage<T>(_ page: inout WebPage, new: () async throws -> WebPage, _ step: (WebPage) async throws -> T) async throws -> T {
  do { return try await step(page) } catch where error is Stuck || error is Late { page = try await new(); return try await step(page) }
}

@MainActor final class WebPage: NSObject, WKNavigationDelegate {
  let v: WKWebView, w: NSWindow; var opening: CheckedContinuation<Void, Error>?; var attempt = 0, tile = 1.0
  init(_ blocked: WKContentRuleList) {
    let c = WKWebViewConfiguration(); c.websiteDataStore = .nonPersistent();
    // WebKit decodes large images on another thread and snapshots do not wait for it, so photos came out missing at random
    for n in ["_setLargeImageAsyncDecodingEnabled:", "_setAnimatedImageAsyncDecodingEnabled:"] { let s = NSSelectorFromString(n); if c.preferences.responds(to: s), let m = class_getInstanceMethod(WKPreferences.self, s) { typealias F = @convention(c) (AnyObject, Selector, Bool) -> Void; unsafeBitCast(method_getImplementation(m), to: F.self)(c.preferences, s, false) } else { FileHandle.standardError.write(Data("no \(n)\n".utf8)) } }
    c.userContentController.add(blocked)
    c.userContentController.addUserScript(WKUserScript(source: "window.__problems=[];addEventListener('error',e=>{const u=e.target&&(e.target.src||e.target.href);__problems.push(u?'missing file: '+String(u).split('/').slice(-2).join('/'):'code error: '+String(e.message).slice(0,200)+(e.lineno?' (line '+e.lineno+')':''))},true);addEventListener('unhandledrejection',e=>__problems.push('code error: '+String(e.reason&&e.reason.message||e.reason).slice(0,200)))", injectionTime: .atDocumentStart, forMainFrameOnly: true))
    // Clips are drawn only when a frame is asked for. In the preview a page also paints a clip as soon as it was sought, and while several pages load, WebKit can wait forever in that drawImage for its graphics process.
    c.userContentController.addUserScript(WKUserScript(source: "window.__twRecord=1", injectionTime: .atDocumentStart, forMainFrameOnly: true))
    c.userContentController.addUserScript(WKUserScript(source: FOOTAGE, injectionTime: .atDocumentStart, forMainFrameOnly: true))
    if A[1] != "inspect" && A[1] != "photos" { c.userContentController.addUserScript(WKUserScript(source: "window.__twExport=1", injectionTime: .atDocumentStart, forMainFrameOnly: true)) }
    let r = NSRect(x: 0, y: 0, width: frameWidth, height: frameHeight); v = WKWebView(frame: r, configuration: c)
    w = NSWindow(contentRect: r.offsetBy(dx: -30000, dy: 0), styleMask: .borderless, backing: .buffered, defer: false); w.isReleasedWhenClosed = false; w.contentView = v; super.init(); v.navigationDelegate = self
    // WebKit slows down a page nobody can see: timers tick once a second, and new frames of footage may never be drawn. So the window counts as shown, far outside every screen, where it takes neither clicks nor the keyboard.
    let o = NSSelectorFromString("_setWindowOcclusionDetectionEnabled:"); if v.responds(to: o), let m = class_getInstanceMethod(WKWebView.self, o) { typealias F = @convention(c) (AnyObject, Selector, Bool) -> Void; unsafeBitCast(method_getImplementation(m), to: F.self)(v, o, false) }
    w.ignoresMouseEvents = true; w.hasShadow = false; w.animationBehavior = .none; w.sharingType = .none; w.collectionBehavior = [.stationary, .ignoresCycle, .fullScreenNone]; w.orderBack(nil)
    // A Retina screen makes the page draw twice as large in each dimension: four times the memory, and pages with many shadows get dropped or come out white in WebKit. Force drawing at exactly the frame size.
    let s = NSSelectorFromString("_setOverrideDeviceScaleFactor:"); if v.responds(to: s), let m = class_getInstanceMethod(WKWebView.self, s) { typealias F = @convention(c) (AnyObject, Selector, CGFloat) -> Void; unsafeBitCast(method_getImplementation(m), to: F.self)(v, s, 1) } else { tile = Double(w.backingScaleFactor) } }
  func webView(_ v: WKWebView, didFinish n: WKNavigation!) { opening?.resume(); opening = nil }
  func webView(_ v: WKWebView, didFail n: WKNavigation!, withError e: Error) { opening?.resume(throwing: e); opening = nil }
  func webView(_ v: WKWebView, didFailProvisionalNavigation n: WKNavigation!, withError e: Error) { opening?.resume(throwing: e); opening = nil }
  func js(_ s: String, _ a: [String: Any] = [:]) async throws -> Any? { try await within(45) { try await self.v.callAsyncJavaScript(s, arguments: a, in: nil, contentWorld: .page) } }
  func openPage() async throws -> Bool {
    for round in 1...3 {  // sometimes a page hangs on opening: after 15 seconds it counts as stuck. Loading again in the same page often hangs too
      do { try await withCheckedThrowingContinuation { (c: CheckedContinuation<Void, Error>) in opening = c; attempt += 1; let n = attempt
        DispatchQueue.main.asyncAfter(deadline: .now() + 15) { MainActor.assumeIsolated { if self.attempt == n, let c = self.opening { self.opening = nil; self.v.stopLoading(); c.resume(throwing: Stuck()) } } }
        v.loadFileURL(web.appendingPathComponent("index.html"), allowingReadAccessTo: web) }; break } catch { if round == 3 || error is Stuck { throw error } } }
    return try await js("""
      const t0=Date.now(),co=()=>window.__timelines&&Object.keys(window.__timelines).length;while(!co()&&Date.now()-t0<20000&&!(__problems.some(x=>x.startsWith('code error'))&&Date.now()-t0>1500))await new Promise(r=>setTimeout(r,50));
      if(!window.__timelines||!Object.keys(window.__timelines).length)return false; await document.fonts.ready;
      // WebKit decodes large images on another thread and snapshots do not wait for it: decode up front, and keep repaints synchronous
      await Promise.race([Promise.all([...document.images].map(i=>{i.decoding='sync';return i.decode().catch(()=>{})})),new Promise(r=>setTimeout(r,8000))]);
      const C=[...document.querySelectorAll('.clip')].map(e=>[e,+e.dataset.start,+e.dataset.start+ +e.dataset.duration]),L=Object.values(window.__timelines);
      window.__twShow=t=>{window.__twTime=t;for(const[e,a,b]of C)e.style.visibility=t>=a&&t<b?'visible':'hidden';for(const l of L)l.pause().time(t,false)};
      const s=document.createElement('style');s.textContent='*{pointer-events:auto!important}html{overflow:hidden!important}';document.head.append(s);return true
    """) as? Bool ?? false }
  /// Shows second `t` and waits until its footage is really drawn.
  func show(_ t: Double, footage: String = "") async throws {
    let isThere = try await js("window.__twFrame=footage;__twShow(t);if(window.__twWait)await window.__twWait();return !window.__twFootage||await window.__twFootage()", ["t": t, "footage": footage])
    if isThere as? Bool == false { throw Late() } }
  func snapshot(_ wide: Double, _ q: Double) async throws -> Data {
    let c = WKSnapshotConfiguration(); c.rect = CGRect(x: 0, y: 0, width: frameWidth, height: frameHeight); c.snapshotWidth = NSNumber(value: wide / tile); c.afterScreenUpdates = true
    guard let g = try await within(20, { try await self.v.takeSnapshot(configuration: c) }).cgImage(forProposedRect: nil, context: nil, hints: nil), let d = NSBitmapImageRep(cgImage: g).representation(using: .jpeg, properties: [.compressionFactor: q]) else { throw Failure(description: "the photo could not be taken") }
    return d }
}

/// A new page, opened. One that is stuck while it opens is left behind for another one, twice.
@MainActor func openedPage(_ blocked: WKContentRuleList) async throws -> (WebPage, Bool) {
  for _ in 1...3 { let p = WebPage(blocked); do { return (p, try await p.openPage()) } catch is Stuck { p.w.orderOut(nil) } }
  throw Failure(description: "the page took too long to open")
}

@MainActor func work() async throws {
  let activity = ProcessInfo.processInfo.beginActivity(options: [.userInitiated, .latencyCritical], reason: "recording a video"); defer { ProcessInfo.processInfo.endActivity(activity) }
  let blocked = try await WKContentRuleListStore.default().compileContentRuleList(forIdentifier: "sk", encodedContentRuleList: #"[{"trigger":{"url-filter":".*"},"action":{"type":"block"}},{"trigger":{"url-filter":"^file:"},"action":{"type":"ignore-previous-rules"}},{"trigger":{"url-filter":"^data:"},"action":{"type":"ignore-previous-rules"}},{"trigger":{"url-filter":"^blob:"},"action":{"type":"ignore-previous-rules"}}]"#)!
  try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true); let (p0, ok) = try await openedPage(blocked)
  let isLayers = A[1] == "layers", keyframes = isLayers && A.count > 5 ? A[5].split(separator: ",").compactMap { Int($0) } : []
  if A[1] == "video" || isLayers {
    if !ok { throw Failure(description: "window.__timelines is missing") }
    if isLayers { let C = try await p0.js("const said=e=>{const c=e.cloneNode(true);c.querySelectorAll('br').forEach(b=>b.replaceWith(' '));return c.textContent};return [...document.querySelectorAll('.clip.cap')].map(e=>({a:+e.dataset.start,b:+e.dataset.start+ +e.dataset.duration,s:said(e).replace(/\\s+/g,' ').trim()})).filter(c=>c.s).sort((x,y)=>x.a-y.a)") as? [[String: Any]] ?? []
      try JSONSerialization.data(withJSONObject: C).write(to: output.appendingPathComponent("cap.json")) }
    let hasFootage = FileManager.default.fileExists(atPath: web.appendingPathComponent("frames/00001.jpg").path)
    let N = Int((dur * 30).rounded()), n = 5, chunk = (N + n - 1) / n
    try await withThrowingTaskGroup(of: Void.self) { g in
      for k in 0..<n { g.addTask { @MainActor in
        let ready = { @MainActor (p: WebPage) async throws -> WebPage in if isLayers { _ = try await p.js("const s=document.createElement('style');s.textContent='.cap{display:none!important}';document.head.append(s)") }; return p }
        let new = { @MainActor () async throws -> WebPage in try await ready(openedPage(blocked).0) }
        var p = k == 0 ? try await ready(p0) : try await new()
        let K = keyframes.filter { $0 > k * chunk && $0 < (k + 1) * chunk }.map { String(format: "%.4f", Double($0 - k * chunk) / 30 - 0.005) }
        let f = Process(), i = Pipe(); f.executableURL = URL(fileURLWithPath: "/usr/bin/env"); let usual: [String] = "ffmpeg -v error -y -f image2pipe -c:v mjpeg -r 30 -i - -vf scale=\(frameWidth):\(frameHeight):out_color_matrix=bt709:out_range=tv -c:v libx264 -preset fast -threads 2 -crf 20 -pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709".split(separator: " ").map(String.init); let forced: [String] = K.isEmpty ? [] : ["-force_key_frames", K.joined(separator: ",")]; f.arguments = usual + forced + [output.appendingPathComponent("p\(k).mp4").path]; f.standardInput = i; try f.run()
        for j in (k * chunk)..<min(N, (k + 1) * chunk) { let footage = hasFootage ? (try? Data(contentsOf: web.appendingPathComponent(String(format: "frames/%05d.jpg", j + 1))))?.base64EncodedString() ?? "" : ""  // read the images here: a hidden page gets its disk reads deprioritized by macOS
          let d = try await onPage(&p, new: new) { p in try await p.show(Double(j) / 30, footage: footage); return try await p.snapshot(Double(frameWidth), 0.92) }, h = i.fileHandleForWriting; try await Task.detached { try h.write(contentsOf: d) }.value }
        try i.fileHandleForWriting.close(); await Task.detached { f.waitUntilExit() }.value; if f.terminationStatus != 0 { throw Failure(description: "ffmpeg failed") } } }
      try await g.waitForAll() }
    try (0..<n).map { "file 'p\($0).mp4'" }.joined(separator: "\n").write(to: output.appendingPathComponent("l.txt"), atomically: true, encoding: .utf8); return }
  if A[1] == "photos" {  // only the photos at these moments, nothing is judged
    if !ok { throw Failure(description: "window.__timelines is missing") }
    var p = p0
    for (i, t) in (A.count > 5 ? A[5] : "").split(separator: ",").compactMap({ Double($0) }).enumerated() {
      let photo = try await onPage(&p, new: { try await openedPage(blocked).0 }) { p in try await p.show(t); return try await p.snapshot((450.0 * Double(frameWidth) / 1080).rounded(), 0.85) }
      try photo.write(to: output.appendingPathComponent(String(format: "s-m%02d.jpg", i))) }
    return }
  var problems: [String] = [], text: [[String: Any]] = [], scenes: [[String: Any]] = []; func report(_ s: String) { if !problems.contains(s) { problems.append(s) } }
  func save() throws { try JSONSerialization.data(withJSONObject: ["scenes": scenes, "text": text, "problems": problems]).write(to: output.appendingPathComponent("check.json")) }
  // macOS hides the error details of a page opened from a file ("Script error."): rerun the code inside a function to get the exact error message and line
  let FIND_ERROR = """
    const S=[...document.scripts].filter(s=>!s.src&&s.textContent.trim()),output=[],html=document.documentElement.outerHTML;
    for(const s of S){const T=s.textContent,t0=html.slice(0,Math.max(0,html.indexOf(T))).split('\\n').length-1;
      for(const m of T.matchAll(/^(?:const|let|class)\\s+(.+)$/gm))for(const n of m[1].matchAll(/(?:^|,)\\s*([A-Za-z_$][\\w$]*)\\s*(?==|,|;|$|\\{)/g)){const d=Object.getOwnPropertyDescriptor(window,n[1]);if(d&&!d.configurable)output.push('code error: the variable name "'+n[1]+'" already belongs to the browser, so the whole script does not run; use another name (line '+(t0+T.slice(0,m.index).split('\\n').length)+')')}}
    if(!output.length)try{(0,eval)(S.map(s=>s.textContent).join('\\n;'))}catch(e){output.push('code error: '+e.name+': '+String(e.message).slice(0,200)+(e.line?' (line '+e.line+' of the script)':''))}
    return output
  """
  if !ok { let L = try await p0.js("return __problems") as? [String] ?? []; L.filter { !$0.contains("Script error") }.forEach(report); if L.contains(where: { $0.contains("Script error") }) { (try await p0.js(FIND_ERROR) as? [String] ?? []).forEach(report) }; report("window.__timelines is missing"); return try save() }
  scenes = try await p0.js("return [...document.querySelectorAll('.clip[data-label]')].map(e=>({name:e.dataset.label,a:+e.dataset.start,b:+e.dataset.start+ +e.dataset.duration})).sort((x,y)=>x.a-y.a)") as? [[String: Any]] ?? []
  func number(_ c: [String: Any], _ k: String) -> Double { (c[k] as? NSNumber)?.doubleValue ?? 0 }; func short(_ x: Double) -> String { String(format: "%.1f", x) }
  if scenes.isEmpty { report("no scene has a data-label") }; var end = 0.0
  for c in scenes { if number(c, "a") > end + 0.05 { report("nothing on screen from second \(short(end)) to \(short(number(c, "a")))") }; end = max(end, number(c, "b")) }; if end < dur - 0.1 { report("the last scene ends at second \(short(end)), the video is \(short(dur)) long") }
  let M = (A.count > 5 ? A[5] : "").split(separator: ",").compactMap { Double($0) }
  let T = M + scenes.indices.map { i in let a = number(scenes[i], "a"), b = i + 1 < scenes.count ? number(scenes[i + 1], "a") : number(scenes[i], "b"); return min(dur - 0.05, a + (b - a) * 0.6) }
  var broken: [String: [Int]] = [:], late: [Double] = []
  let W = min(4, T.count); var seen: [Int: [[String: Any]]] = [:]
  try await withThrowingTaskGroup(of: Void.self) { g in
    for k in 0..<W { g.addTask { @MainActor in
      let new = { @MainActor () async throws -> WebPage in try await openedPage(blocked).0 }
      var p = k == 0 ? p0 : try await new()
      for i in stride(from: k, to: T.count, by: W) {
        let take = { @MainActor (p: WebPage) async throws -> ([[String: Any]], Data) in let words = try await p.js("return (\(DOC))()") as? [[String: Any]] ?? []; return (words, try await p.snapshot((450.0 * Double(frameWidth) / 1080).rounded(), 0.85)) }
        let seenNow: ([[String: Any]], Data)
        do { if late.count < 2 { seenNow = try await onPage(&p, new: new) { p in try await p.show(T[i]); return try await take(p) } } else { try await p.show(T[i]); seenNow = try await take(p) } } catch is Late { late.append(T[i]); seenNow = try await take(p) }  // the words can still be judged
        let (words, photo) = seenNow
        seen[i] = words; try photo.write(to: output.appendingPathComponent(String(format: i < M.count ? "s-m%02d.jpg" : "s-c%02d.jpg", i < M.count ? i : i - M.count))) }
      // trial-run every frame (no capture): an error that happens in only a few frames still shows up here instead of at export time
      let N = Int((dur * 30).rounded()), chunk = (N + W - 1) / W
      for d in stride(from: k * chunk, to: min(N, (k + 1) * chunk), by: 30) {
        for e in try await p.js("const r=[];for(let j=a;j<b;j++)try{__twShow(j/30)}catch(e){r.push([j,String(e&&e.message||e).slice(0,200)])}return r", ["a": d, "b": min(d + 30, min(N, (k + 1) * chunk))]) as? [[Any]] ?? [] {
          if let j = (e[0] as? NSNumber)?.intValue, let m = e[1] as? String { broken[m, default: []].append(j) } } }
      (try await p.js("return __problems") as? [String] ?? []).forEach(report) } }
    try await g.waitForAll() }
  for (m, J) in broken.sorted(by: { ($0.value.min() ?? 0) < ($1.value.min() ?? 0) }) { let j = J.sorted(); report("code error while drawing, from second \(String(format: "%.2f", Double(j[0]) / 30)) to \(String(format: "%.2f", Double(j[j.count - 1]) / 30)) (\(j.count) frames): \(m)") }
  if !late.isEmpty { report("\(Late()) for the photo at second \(late.sorted().map(short).joined(separator: ", ")): it may be black or show another moment, the page itself is fine") }
  var order: [String] = [], found: [String: (String, String, [String])] = [:]
  for i in T.indices { for c in seen[i] ?? [] { let s = c["s"] as? String ?? ""; text.append(["t": (T[i] * 100).rounded() / 100, "s": s]); for (k, l) in [("cut", "is cut off at the edge of the frame"), ("covered", "is covered by another shape"), ("small", "is too small to read on a phone"), ("area", ProcessInfo.processInfo.environment["TAKEWORKS_KEEP_CLEAR"] == "1" ? c["area"] as? String ?? "" : "")] where (c[k] as? Bool) == true || (k == "area" && !l.isEmpty) { let z = l + "|" + s; if found[z] == nil { order.append(z); found[z] = (l, s, []) }; found[z]!.2.append(short(T[i])) } } }
  for z in order { let d = found[z]!; report("the text \"\(d.1.prefix(40))\" \(d.0) (second \(d.2.prefix(3).joined(separator: ", ")))") }
  try save() }

NSApplication.shared.setActivationPolicy(.prohibited)
Task { @MainActor in do { try await work(); exit(0) } catch { FileHandle.standardError.write("\(error)\n".data(using: .utf8)!); exit(2) } }
NSApplication.shared.run()
