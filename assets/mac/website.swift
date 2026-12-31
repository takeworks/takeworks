// Photographs a public web page the user named, for a video about it:  website <url> <out folder>  -> 1.jpg.. (first screen and further down), logo.png if any, and JSON on stdout
import AppKit
import WebKit
let A = CommandLine.arguments
guard A.count > 2, let url = URL(string: A[1]), ["https", "http"].contains(url.scheme ?? "") else { print("website <url> <out>"); exit(64) }
let out = URL(fileURLWithPath: A[2], isDirectory: true), W = 1280.0, H = 800.0
struct Problem: Error, CustomStringConvertible { let description: String }

@MainActor final class Page: NSObject, WKNavigationDelegate {
  let v: WKWebView, w: NSWindow; var failed: String?; var done = false
  override init() {
    let c = WKWebViewConfiguration(); c.websiteDataStore = .nonPersistent(); let r = NSRect(x: 0, y: 0, width: W, height: H)
    v = WKWebView(frame: r, configuration: c); w = NSWindow(contentRect: r.offsetBy(dx: -30000, dy: 0), styleMask: .borderless, backing: .buffered, defer: false)
    w.isReleasedWhenClosed = false; w.contentView = v; super.init(); v.navigationDelegate = self }
  func webView(_ v: WKWebView, didFinish n: WKNavigation!) { done = true }
  func webView(_ v: WKWebView, didFail n: WKNavigation!, withError e: Error) { failed = e.localizedDescription }
  func webView(_ v: WKWebView, didFailProvisionalNavigation n: WKNavigation!, withError e: Error) { failed = e.localizedDescription }
  func js(_ s: String, _ a: [String: Any] = [:]) async throws -> Any? { try await v.callAsyncJavaScript(s, arguments: a, in: nil, contentWorld: .page) }
  func shot(_ name: String) async throws {
    let k = WKSnapshotConfiguration(); k.afterScreenUpdates = true
    guard let g = try await v.takeSnapshot(configuration: k).cgImage(forProposedRect: nil, context: nil, hints: nil), let d = NSBitmapImageRep(cgImage: g).representation(using: .jpeg, properties: [.compressionFactor: 0.9]) else { throw Problem(description: "no picture") }
    try d.write(to: out.appendingPathComponent(name)) }
}

let READ = """
const tidy=s=>(s||'').replace(/\\s+/g,' ').trim(),seen=e=>{const r=e.getBoundingClientRect();return r.width>1&&r.height>1},C={},F={};
const add=(m,k,n)=>{if(k)m[k]=(m[k]||0)+n},hex=c=>{const m=c.match(/[\\d.]+/g);if(!m||m.length>3&&+m[3]<.5)return'';return'#'+m.slice(0,3).map(x=>(+x|0).toString(16).padStart(2,'0')).join('')};
const flat=e=>{for(;e;e=e.parentElement){const h=hex(getComputedStyle(e).backgroundColor);if(h)return h}return'#ffffff'};
for(const e of [...document.querySelectorAll('body *')].slice(0,4000)){if(!seen(e))continue;const s=getComputedStyle(e),r=e.getBoundingClientRect();if(s.backgroundColor)add(C,hex(s.backgroundColor),Math.min(r.width*r.height,1e6)/1e3);if(e.childNodes.length&&[...e.childNodes].some(n=>n.nodeType==3&&n.data.trim())){add(C,hex(s.color),tidy(e.textContent).length/4);add(F,s.fontFamily.split(',')[0].replace(/["']/g,''),1)}}
const top=(m,n)=>Object.entries(m).sort((a,b)=>b[1]-a[1]).slice(0,n).map(x=>x[0]),b=[...document.querySelectorAll('a,button')].filter(seen).map(e=>({t:tidy(e.textContent),c:hex(getComputedStyle(e).backgroundColor)})).filter(x=>x.t&&x.t.length<40&&x.c&&x.c!=flat(document.body));
const lg=[...document.querySelectorAll('header img,nav img,header svg,nav svg,a[href="/"] img,a[href="/"] svg')].filter(seen)[0];let logo=null;if(lg){const r=lg.getBoundingClientRect();logo=[r.x,r.y,r.width,r.height]}
return JSON.stringify({title:document.title,description:(document.querySelector('meta[name=description]')||{}).content||'',background:flat(document.body),colors:top(C,8),fonts:top(F,3),headings:[...document.querySelectorAll('h1,h2,h3')].filter(seen).map(e=>tidy(e.innerText)).filter(Boolean).slice(0,14),buttons:b.slice(0,5).map(x=>x.t+' '+x.c),logo,height:document.documentElement.scrollHeight})
"""

@MainActor func go() async throws {
  try FileManager.default.createDirectory(at: out, withIntermediateDirectories: true); let p = Page(); p.v.load(URLRequest(url: url, timeoutInterval: 20)); let t = Date()
  while !p.done && p.failed == nil && Date().timeIntervalSince(t) < 22 { try await Task.sleep(nanoseconds: 100_000_000) }
  if let f = p.failed, !p.done { throw Problem(description: f) }
  try await Task.sleep(nanoseconds: 1_800_000_000)
  guard let s = try await p.js(READ) as? String, var j = try JSONSerialization.jsonObject(with: Data(s.utf8)) as? [String: Any] else { throw Problem(description: "page could not be read") }
  let tall = (j["height"] as? NSNumber)?.doubleValue ?? H; var shots: [String] = []; let n = max(1, min(5, Int((tall / H).rounded(.up))))
  for i in 0..<n {
    _ = try await p.js("scrollTo({top:y,behavior:'instant'})", ["y": n == 1 ? 0 : (tall - H) * Double(i) / Double(n - 1)]); try await Task.sleep(nanoseconds: i == 0 ? 300_000_000 : 1_100_000_000)  // sections often fade in on scroll
    try await p.shot("\(i + 1).jpg"); shots.append("\(i + 1).jpg") }
  j["shots"] = shots
  print(String(data: try JSONSerialization.data(withJSONObject: j), encoding: .utf8)!) }

NSApplication.shared.setActivationPolicy(.prohibited)
Task { @MainActor in do { try await go(); exit(0) } catch { FileHandle.standardError.write(Data("\(error)\n".utf8)); exit(2) } }
NSApplication.shared.run()
