// Record a screen or a window, with the clicks in it:
//   record-screen <file.mov> --kind window|screen [--sound] [--voice] [--vietnamese] [--only <number>] [--made <w> <h> [--picked <window> <w> <h>] [--made-sound silent|missing|nothing]]
// The system's own window asks what to record. A bar with the time and Stop stays as long as anything is recorded: it
// belongs to this program, so neither lives without the other. "stop" or the end of stdin ends the recording and keeps
// the file, "cancel" throws it away. What happens is told on stdout, one JSON object in a line. The clicks go to
// <file.mov>.clicks.json: time and place only, and only inside of what is recorded. No keys are ever watched.
// --kind is what may be picked, a window or a whole screen; anything else ends it.
// No file is made before the first picture was compared with what was picked. --only <number> allows nothing but the
// window, or the screen, of this number.
// --made draws a picture of its own instead of asking for the screen, for tests: "click <x> <y>" clicks in it.
// --picked says what was picked then: a window of this number and size. Without it, it was the whole screen, number 1.
// --made-sound: a program plays and the sound is silent, or never comes, or nothing plays.
import AVFoundation
import AppKit
import CoreAudio
import ScreenCaptureKit

let args = Array(CommandLine.arguments.dropFirst())
guard let path = args.first, !path.hasPrefix("--") else { exit(2) }
let file = URL(fileURLWithPath: path)
let wantsSound = args.contains("--sound"), wantsVoice = args.contains("--voice"), vietnamese = args.contains("--vietnamese")
let made: CGSize? = args.firstIndex(of: "--made").flatMap { i in
  guard args.count > i + 2, let w = Double(args[i + 1]), let h = Double(args[i + 2]) else { return nil }
  return CGSize(width: w, height: h)
}
/// What may be picked. Without it nothing is recorded.
let wanted: Picked.Kind = {
  guard let i = args.firstIndex(of: "--kind"), args.count > i + 1, let kind = Picked.Kind(rawValue: args[i + 1]), kind != .other else { exit(2) }
  return kind
}()
/// The one window or screen that may be recorded. When it was asked for and cannot be read, nothing is recorded at all.
let only: CGWindowID? = args.firstIndex(of: "--only").map { i in
  guard args.count > i + 1, let id = CGWindowID(args[i + 1]), id > 0 else { exit(2) }
  return id
}
/// The file, the pictures and the sounds are only touched here.
let work = DispatchQueue(label: "film")

/// What somebody picked in the window of the system.
struct Picked {
  enum Kind: String { case screen, window, other }
  var kind = Kind.other, id: CGWindowID?, name = "", size = CGSize.zero

  /// In the bar.
  var words: String {
    if kind == .screen { return vietnamese ? "Cả màn hình" : "Whole screen" }
    return name.isEmpty ? (vietnamese ? "Một cửa sổ" : "One window") : name
  }
  var isAllowed: Bool { kind == wanted && (only == nil || id == only) }

  /// Whether a picture shows what was picked: `part` is the part of the screen that is in it. The window may have got
  /// another size since, so the system is asked how large it is now. Where one window alone is allowed it must fit
  /// exactly; else a window may bring its own dialogs, but never a whole screen.
  func fits(_ part: CGSize?, screens: [CGSize]) -> Bool {
    guard isAllowed else { return false }
    if kind == .screen && only == nil { return true }
    guard let part, part.width > 0 else { return false }
    let near = { (a: CGSize, b: CGSize) in abs(a.width - b.width) <= 2 && abs(a.height - b.height) <= 2 }
    if kind == .screen { return near(part, size) }
    if near(part, sizeNow ?? size) { return true }
    return only == nil && !screens.contains { near(part, $0) }
  }
  private var sizeNow: CGSize? {
    guard made == nil, let id, let about = (CGWindowListCopyWindowInfo([.optionIncludingWindow], id) as? [[String: Any]])?.first,
      let bounds = about[kCGWindowBounds as String] as? NSDictionary
    else { return nil }
    return CGRect(dictionaryRepresentation: bounds)?.size
  }
}

/// What becomes of the sound of a picture we draw ourselves.
let madeSound = args.firstIndex(of: "--made-sound").flatMap { args.count > $0 + 1 ? args[$0 + 1] : nil } ?? "tone"

/// Whether the sound of the computer reached the file. It only complains when something was there to be heard.
final class Heard {
  /// Only touched on `work`.
  private(set) var samples = 0, isLoud = false
  /// Only touched on the main thread: how often it looked, and how often a program played.
  private var looks = 0, plays = 0
  /// The program whose window is recorded, because only its sound is taken then. Empty for a whole screen.
  var program = ""

  func take(_ sample: CMSampleBuffer) {
    samples += CMSampleBufferGetNumSamples(sample)
    guard !isLoud, let format = CMSampleBufferGetFormatDescription(sample), let about = CMAudioFormatDescriptionGetStreamBasicDescription(format)?.pointee else { return }
    let isFloat = about.mFormatFlags & kAudioFormatFlagIsFloat != 0
    try? sample.withAudioBufferList { list, _ in
      for part in list {
        guard let data = part.mData else { continue }
        let bytes = UnsafeRawBufferPointer(start: data, count: Int(part.mDataByteSize))
        if isFloat && about.mBitsPerChannel == 32 { isLoud = isLoud || bytes.bindMemory(to: Float.self).contains { abs($0) > 0.00001 } }
        else { isLoud = isLoud || bytes.contains { $0 != 0 } }
      }
    }
  }
  /// Four times a second.
  func look() {
    looks += 1
    if made != nil ? madeSound != "nothing" : isPlaying() { plays += 1 }
  }
  /// Whether another program plays now. Nil programs and an older system count as no.
  private func isPlaying() -> Bool {
    guard #available(macOS 14.2, *) else { return false }
    var list = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyProcessObjectList, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var size = UInt32(0)
    guard AudioObjectGetPropertyDataSize(AudioObjectID(kAudioObjectSystemObject), &list, 0, nil, &size) == noErr, size > 0 else { return false }
    var all = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
    guard AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &list, 0, nil, &size, &all) == noErr else { return false }
    func number(_ id: AudioObjectID, _ what: AudioObjectPropertySelector) -> UInt32 {
      var address = AudioObjectPropertyAddress(mSelector: what, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
      var value = UInt32(0), size = UInt32(4)
      return AudioObjectGetPropertyData(id, &address, 0, nil, &size, &value) == noErr ? value : 0
    }
    func name(_ id: AudioObjectID) -> String {
      var address = AudioObjectPropertyAddress(mSelector: kAudioProcessPropertyBundleID, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
      var value: Unmanaged<CFString>?, size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
      return AudioObjectGetPropertyData(id, &address, 0, nil, &size, &value) == noErr ? value?.takeRetainedValue() as String? ?? "" : ""
    }
    return all.contains { id in
      guard number(id, kAudioProcessPropertyIsRunningOutput) != 0, number(id, kAudioProcessPropertyPID) != UInt32(getpid()) else { return false }
      if program.isEmpty { return true }
      // a browser plays through helpers, named after it
      let name = name(id)
      return name == program || name.hasPrefix(program + ".")
    }
  }
  /// Only touched on `work` or when nothing comes any more.
  var problem: String? {
    guard wantsSound, looks >= 8 else { return nil }
    if samples == 0 { return "missing" }
    return !isLoud && plays >= 4 ? "silent" : nil
  }
}

/// Longest side of the picture. H.264 ends a little above this.
let LONGEST: CGFloat = 3840
/// A file on the timeline is at most half an hour long.
let LONGEST_TIME = 1795
/// Below this much free space it stops, so that the file can still be finished.
let LEAST_FREE: Int64 = 1_000_000_000

func tell(_ what: [String: Any]) {
  guard var line = try? JSONSerialization.data(withJSONObject: what) else { return }
  line.append(10)
  // the app may be gone already: then nobody listens, and the file is finished all the same
  try? FileHandle.standardOutput.write(contentsOf: line)
}
func now() -> CMTime { CMClockGetTime(CMClockGetHostTimeClock()) }

/// Writes the file. It is written in pieces, so what was recorded stays even when the computer stops.
final class Film {
  let writer: AVAssetWriter, picture: AVAssetWriterInput, frames: AVAssetWriterInputPixelBufferAdaptor
  let sound: AVAssetWriterInput?, voice: AVAssetWriterInput?
  private(set) var start: CMTime?
  private var last: CVPixelBuffer?, lastTime = CMTime.zero, isOver = false

  init(_ file: URL, _ size: CGSize) throws {
    let writer = try AVAssetWriter(outputURL: file, fileType: .mov)
    writer.movieFragmentInterval = CMTime(seconds: 2, preferredTimescale: 600)
    let rate = min(30_000_000, max(6_000_000, Int(size.width * size.height * 5)))
    picture = AVAssetWriterInput(mediaType: .video, outputSettings: [
      AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: Int(size.width), AVVideoHeightKey: Int(size.height),
      AVVideoColorPropertiesKey: [
        AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_709_2, AVVideoTransferFunctionKey: AVVideoTransferFunction_ITU_R_709_2,
        AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2,
      ],
      AVVideoCompressionPropertiesKey: [AVVideoAverageBitRateKey: rate, AVVideoMaxKeyFrameIntervalDurationKey: 2],
    ])
    picture.expectsMediaDataInRealTime = true
    frames = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: picture, sourcePixelBufferAttributes: nil)
    writer.add(picture)
    self.writer = writer
    func track(_ channels: Int) -> AVAssetWriterInput {
      let input = AVAssetWriterInput(mediaType: .audio, outputSettings: [
        AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 48000, AVNumberOfChannelsKey: channels, AVEncoderBitRateKey: 96_000 * channels,
      ])
      input.expectsMediaDataInRealTime = true
      writer.add(input)
      return input
    }
    sound = wantsSound ? track(2) : nil
    voice = wantsVoice ? track(1) : nil
    guard writer.startWriting() else { throw writer.error ?? CocoaError(.fileWriteUnknown) }
  }

  func add(_ buffer: CVPixelBuffer, at time: CMTime) {
    guard !isOver else { return }
    if start == nil { start = time; writer.startSession(atSourceTime: time) }
    guard picture.isReadyForMoreMediaData, last == nil || time > lastTime else { return }
    if frames.append(buffer, withPresentationTime: time) { (last, lastTime) = (buffer, time) }
  }

  func hear(_ sample: CMSampleBuffer, _ input: AVAssetWriterInput?) {
    guard !isOver, let input, let start, CMSampleBufferGetPresentationTimeStamp(sample) >= start, input.isReadyForMoreMediaData else { return }
    input.append(sample)
  }

  /// A picture that does not change is sent once. Its end is only known here.
  func finish(_ done: @escaping (Error?) -> Void) {
    work.async { [self] in
      guard !isOver else { return }
      guard start != nil else { isOver = true; writer.cancelWriting(); return done(CocoaError(.fileNoSuchFile)) }
      let end = now()
      if let last, (end - lastTime).seconds > 1.0 / 30, picture.isReadyForMoreMediaData { frames.append(last, withPresentationTime: end) }
      isOver = true
      for input in [picture, sound, voice] { input?.markAsFinished() }
      if end > lastTime { writer.endSession(atSourceTime: end) }
      writer.finishWriting { [self] in done(writer.status == .completed ? nil : writer.error ?? CocoaError(.fileWriteUnknown)) }
    }
  }
}

/// Where the clicks are. Only the main thread touches it.
final class Clicks {
  private var all: [[String: Double]] = [], watcher: Any?
  /// The place of a point of the screen in the picture, from 0 to 1. The point counts from the top left of the main screen.
  var place: (CGPoint) -> CGPoint? = { _ in nil }
  var start: () -> CMTime? = { nil }

  /// The mouse only. It needs no permission, and sees nothing that happens in the bar.
  func watch() {
    watcher = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [self] event in
      let at = NSEvent.mouseLocation, height = NSScreen.screens.first?.frame.maxY ?? 0
      if let p = place(CGPoint(x: at.x, y: height - at.y)) { add(p, event.timestamp) }
    }
  }
  func add(_ p: CGPoint, _ time: TimeInterval) {
    guard let start = start(), (0...1).contains(p.x), (0...1).contains(p.y) else { return }
    let since = time - start.seconds
    guard since >= 0 else { return }
    all.append(["time": since, "x": p.x, "y": p.y])
    // at once, so that they stay when the computer stops
    if let text = try? JSONSerialization.data(withJSONObject: all) { try? text.write(to: list, options: .atomic) }
  }
  let list = URL(fileURLWithPath: file.path + ".clicks.json")
  func finish() {
    if let watcher { NSEvent.removeMonitor(watcher) }
    watcher = nil
  }
  var count: Int { all.count }
}

/// The bar. It cannot be closed or hidden, only stopped.
final class Bar {
  let panel: NSPanel, dot = NSView(), what = NSTextField(labelWithString: ""), time = NSTextField(labelWithString: ""), stop: NSButton
  init(_ target: AnyObject, _ action: Selector) {
    let size = NSSize(width: 148, height: 44)
    panel = NSPanel(contentRect: NSRect(origin: .zero, size: size), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
    // above every window a program usually opens, so that nothing hides it
    panel.level = .screenSaver
    panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
    panel.hidesOnDeactivate = false
    panel.canHide = false
    panel.isMovableByWindowBackground = true
    panel.isOpaque = false
    panel.backgroundColor = .clear
    panel.hasShadow = true
    // for the programs that still ask for it; for our own recording the system's picker is told to leave the bar out
    panel.sharingType = .none
    let ground = NSView(frame: NSRect(origin: .zero, size: size))
    ground.wantsLayer = true
    ground.layer?.cornerRadius = 22
    ground.layer?.backgroundColor = NSColor(white: 0.09, alpha: 1).cgColor
    ground.layer?.borderWidth = 1
    ground.layer?.borderColor = NSColor(white: 1, alpha: 0.14).cgColor
    dot.frame = NSRect(x: 18, y: 18, width: 8, height: 8)
    dot.wantsLayer = true
    dot.layer?.cornerRadius = 4
    dot.layer?.backgroundColor = NSColor(red: 0.93, green: 0.27, blue: 0.22, alpha: 1).cgColor
    what.font = .systemFont(ofSize: 13)
    what.textColor = NSColor(white: 0.72, alpha: 1)
    what.lineBreakMode = .byTruncatingTail
    time.font = .monospacedDigitSystemFont(ofSize: 14, weight: .medium)
    time.textColor = NSColor(white: 0.96, alpha: 1)
    let name = vietnamese ? "Dừng quay" : "Stop recording"
    stop = NSButton(image: NSImage(systemSymbolName: "stop.fill", accessibilityDescription: name) ?? NSImage(), target: target, action: action)
    stop.isBordered = false
    stop.contentTintColor = NSColor(white: 0.96, alpha: 1)
    stop.toolTip = name
    stop.wantsLayer = true
    stop.layer?.cornerRadius = 16
    stop.layer?.backgroundColor = NSColor(white: 1, alpha: 0.12).cgColor
    for view in [dot, what, time, stop] { ground.addSubview(view) }
    panel.contentView = ground
  }
  /// It says in words what is recorded.
  func show(_ words: String, on screen: NSScreen?) {
    what.stringValue = words
    let wide = min(240, what.intrinsicContentSize.width.rounded(.up) + 10)
    what.frame = NSRect(x: 36, y: 13, width: wide, height: 18)
    time.frame = NSRect(x: 40 + wide, y: 12, width: 62, height: 20)
    stop.frame = NSRect(x: 108 + wide, y: 6, width: 32, height: 32)
    let size = NSSize(width: 152 + wide, height: 44)
    panel.setContentSize(size)
    panel.contentView?.frame = NSRect(origin: .zero, size: size)
    let room = (screen ?? NSScreen.main ?? NSScreen.screens[0]).visibleFrame
    panel.setFrameOrigin(NSPoint(x: room.midX - panel.frame.width / 2, y: room.minY + 24))
    panel.orderFrontRegardless()
  }
  var isSeen: Bool { panel.isVisible }
  func say(_ text: String, isRecording: Bool) { time.stringValue = text; dot.isHidden = !isRecording }
}

@available(macOS 14.0, *)
final class Recorder: NSObject, NSApplicationDelegate, SCStreamOutput, SCStreamDelegate, SCContentSharingPickerObserver {
  let clicks = Clicks(), heard = Heard()
  lazy var bar = Bar(self, #selector(stopPressed))
  /// Made with the first picture that fits what was picked. Only touched on `work`.
  var film: Film?
  var picked = Picked(), isWrong = false
  var stream: SCStream?, listener: AVCaptureSession?, ticker: Timer?
  /// Whether the window of the app that started this is what somebody wants to show. Then it must not step aside.
  var showsUs = false
  var isEnding = false, isOver = false, keeps = true, isChosen = false
  /// Where the recorded thing is on the screen, and where it lies in the picture. Written with every new picture.
  var onScreen = CGRect.zero, inPicture = CGRect(x: 0, y: 0, width: 1, height: 1)

  func applicationDidFinishLaunching(_: Notification) {
    listen()
    for name in [SIGTERM, SIGINT] {
      signal(name, SIG_IGN)
      let source = DispatchSource.makeSignalSource(signal: name, queue: .main)
      source.setEventHandler { self.end() }
      source.resume()
      signals.append(source)
    }
    if wantsVoice && made == nil { askForVoice() } else { choose() }
  }
  var signals: [DispatchSourceSignal] = []

  /// The app that started this one speaks through stdin. When it is gone, the recording ends too.
  func listen() {
    Thread.detachNewThread {
      while let line = readLine() {
        let words = line.split(separator: " ")
        DispatchQueue.main.async {
          switch words.first {
          case "stop": self.end()
          case "cancel": self.keeps = false; self.end()
          case "click" where made != nil && words.count == 3:
            self.clicks.add(CGPoint(x: Double(words[1]) ?? -1, y: Double(words[2]) ?? -1), ProcessInfo.processInfo.systemUptime)
          default: break
          }
        }
      }
      DispatchQueue.main.async { self.end() }
    }
  }

  // MARK: what is recorded

  func askForVoice() {
    AVCaptureDevice.requestAccess(for: .audio) { isAllowed in
      DispatchQueue.main.async { isAllowed ? self.choose() : self.fail("voice", nil) }
    }
  }

  func choose() {
    if let made {
      var picked = Picked(kind: .screen, id: 1, size: made)
      if let i = args.firstIndex(of: "--picked"), args.count > i + 3, let w = Double(args[i + 2]), let h = Double(args[i + 3]) {
        picked = Picked(kind: .window, id: CGWindowID(args[i + 1]), name: "Window " + args[i + 1], size: CGSize(width: w, height: h))
      }
      return prepare(picked) { self.draw(made) }
    }
    tell(["state": "choosing"])
    let picker = SCContentSharingPicker.shared
    var choices = SCContentSharingPickerConfiguration()
    choices.allowedPickerModes = wanted == .screen ? .singleDisplay : .singleWindow
    choices.excludedWindowIDs = [bar.panel.windowNumber]
    choices.allowsChangingSelectedContent = false
    picker.defaultConfiguration = choices
    picker.maximumStreamCount = 1
    picker.add(self)
    picker.isActive = true
    picker.present()
  }
  func contentSharingPicker(_: SCContentSharingPicker, didCancelFor _: SCStream?) {
    DispatchQueue.main.async { if !self.isChosen { self.keeps = false; self.end() } }
  }
  func contentSharingPickerStartDidFailWithError(_ error: Error) { DispatchQueue.main.async { self.fail("screen", error) } }
  func contentSharingPicker(_: SCContentSharingPicker, didUpdateWith filter: SCContentFilter, for _: SCStream?) {
    DispatchQueue.main.async {
      guard !self.isChosen, !self.isEnding else { return }
      self.isChosen = true
      var picked = Picked(kind: filter.style == .window ? .window : filter.style == .display ? .screen : .other, size: filter.contentRect.size)
      // an older system does not say whose window it is: then nothing is said about its sound either
      if picked.kind == .window { self.heard.program = "?" }
      if #available(macOS 15.2, *), picked.kind == .window, filter.includedWindows.count == 1, let window = filter.includedWindows.first {
        (picked.id, picked.name) = (window.windowID, window.title ?? "")
        self.heard.program = window.owningApplication?.bundleIdentifier ?? "?"
        if picked.name.isEmpty { picked.name = window.owningApplication?.applicationName ?? "" }
      }
      if #available(macOS 15.2, *), picked.kind == .screen, filter.includedDisplays.count == 1 { picked.id = filter.includedDisplays.first?.displayID }
      let scale = CGFloat(filter.pointPixelScale), whole = filter.contentRect.size
      let part = min(1, LONGEST / max(whole.width * scale, whole.height * scale, 1))
      let even = { (length: CGFloat) in max(2, (length * scale * part / 2).rounded(.down) * 2) }
      let size = CGSize(width: even(whole.width), height: even(whole.height))
      self.onScreen = filter.contentRect
      if #available(macOS 15.2, *), filter.style == .window, let own = NSRunningApplication(processIdentifier: getppid())?.bundleIdentifier {
        self.showsUs = filter.includedWindows.contains { $0.owningApplication?.bundleIdentifier == own }
      }
      // the system allows exactly what was picked: a filter made anew would need the permission for everything
      self.prepare(picked) { self.record(filter, size) }
    }
  }

  /// 3, 2, 1. The bar is there before the first picture is taken.
  func prepare(_ picked: Picked, _ go: @escaping () -> Void) {
    self.picked = picked
    guard picked.isAllowed else { return fail("wrong", nil) }
    clicks.start = { work.sync { self.film?.start } }
    bar.show(picked.words, on: NSScreen.screens.first { $0.frame.intersects(flipped(onScreen)) })
    tell(["state": "counting", "shows_us": showsUs, "kind": picked.kind.rawValue, "name": picked.words])
    var left = 3
    bar.say("\(left)", isRecording: false)
    ticker = Timer.scheduledTimer(withTimeInterval: made == nil ? 1 : 0.05, repeats: true) { timer in
      left -= 1
      if left > 0 { return self.bar.say("\(left)", isRecording: false) }
      timer.invalidate()
      if self.isEnding { return }
      self.bar.say("0:00", isRecording: true)
      go()
    }
  }
  func flipped(_ rect: CGRect) -> CGRect {
    CGRect(x: rect.minX, y: (NSScreen.screens.first?.frame.maxY ?? 0) - rect.maxY, width: rect.width, height: rect.height)
  }

  func record(_ filter: SCContentFilter, _ size: CGSize) {
    guard !isEnding else { return }
    let wishes = SCStreamConfiguration()
    (wishes.width, wishes.height) = (Int(size.width), Int(size.height))
    wishes.minimumFrameInterval = CMTime(value: 1, timescale: 30)
    wishes.pixelFormat = kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
    wishes.colorMatrix = CGDisplayStream.yCbCrMatrix_ITU_R_709_2
    wishes.colorSpaceName = CGColorSpace.itur_709
    wishes.captureResolution = .best
    wishes.showsCursor = true
    wishes.queueDepth = 6
    wishes.capturesAudio = wantsSound
    wishes.sampleRate = 48000
    wishes.channelCount = 2
    let stream = SCStream(filter: filter, configuration: wishes, delegate: self)
    self.stream = stream
    do {
      try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: work)
      if wantsSound { try stream.addStreamOutput(self, type: .audio, sampleHandlerQueue: work) }
    } catch { return fail("screen", error) }
    _ = screens
    clicks.place = { self.placed($0) }
    clicks.watch()
    stream.startCapture { error in
      DispatchQueue.main.async { if let error { self.fail("screen", error) } }
    }
    // the system sends the first picture at once, also when nothing moves
    DispatchQueue.main.asyncAfter(deadline: .now() + 10) { if work.sync(execute: { self.film == nil }) { self.fail("screen", nil) } }
  }

  /// The file for the pictures. It is made with the first one, and only when that one shows what was picked.
  func film(for size: CGSize, _ part: CGSize?) -> Film? {
    if film != nil || isWrong { return film }
    guard picked.fits(part, screens: screens) else {
      isWrong = true
      DispatchQueue.main.async { self.fail("wrong", nil) }
      return nil
    }
    do { film = try Film(file, size) } catch {
      isWrong = true
      DispatchQueue.main.async { self.fail("file", error) }
      return nil
    }
    DispatchQueue.main.async {
      if wantsVoice && made == nil { do { try self.hearVoice() } catch { return self.fail("voice", error) } }
      self.began()
    }
    return film
  }
  lazy var screens = NSScreen.screens.map(\.frame.size)

  func hearVoice() throws {
    guard let device = AVCaptureDevice.default(for: .audio) else { throw CocoaError(.featureUnsupported) }
    let session = AVCaptureSession(), out = AVCaptureAudioDataOutput(), input = try AVCaptureDeviceInput(device: device)
    guard session.canAddInput(input), session.canAddOutput(out) else { throw CocoaError(.featureUnsupported) }
    session.addInput(input)
    session.addOutput(out)
    out.setSampleBufferDelegate(voiceTaker, queue: work)
    voiceTaker.take = { sample in self.film.map { $0.hear(sample, $0.voice) } }
    listener = session
    DispatchQueue.global().async { session.startRunning() }
  }
  let voiceTaker = VoiceTaker()

  func began() {
    guard !isEnding else { return }
    tell(["state": "recording", "kind": picked.kind.rawValue, "name": picked.words])
    let from = Date()
    ticker = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { _ in
      let passed = Int(Date().timeIntervalSince(from))
      self.bar.say(passed < 3600 ? String(format: "%d:%02d", passed / 60, passed % 60) : String(format: "%d:%02d:%02d", passed / 3600, passed / 60 % 60, passed % 60), isRecording: true)
      self.heard.look()
      if passed >= LONGEST_TIME { self.end("time") }
      // nothing is recorded that nobody can see
      if !self.bar.isSeen { self.end("bar") }
      let free = try? file.deletingLastPathComponent().resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]).volumeAvailableCapacityForImportantUsage
      if let free, free < LEAST_FREE { self.end("disk") }
    }
  }

  // MARK: pictures and sound

  func stream(_: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of kind: SCStreamOutputType) {
    guard sample.isValid else { return }
    if kind == .audio { heard.take(sample); film.map { $0.hear(sample, $0.sound) }; return }
    guard kind == .screen, let about = (CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]])?.first,
      let state = about[.status] as? Int, SCFrameStatus(rawValue: state) == .complete, let buffer = sample.imageBuffer
    else { return }
    let size = CGSize(width: CVPixelBufferGetWidth(buffer), height: CVPixelBufferGetHeight(buffer))
    let rect = { (key: SCStreamFrameInfo) in (about[key] as? NSDictionary).flatMap { CGRect(dictionaryRepresentation: $0) } }
    let scale = about[.scaleFactor] as? CGFloat ?? 1, seen = rect(.contentRect), screen = rect(.screenRect)
    guard let film = film(for: size, screen?.size) else { return }
    film.add(buffer, at: sample.presentationTimeStamp)
    DispatchQueue.main.async {
      if let screen, screen.width > 0 { self.onScreen = screen }
      if let seen, seen.width > 0 {
        self.inPicture = CGRect(x: seen.minX * scale / size.width, y: seen.minY * scale / size.height, width: seen.width * scale / size.width, height: seen.height * scale / size.height)
      }
    }
  }
  /// The system ended it: the window was closed, the screen changed or went to sleep, or somebody pressed Stop in the menu bar.
  func stream(_: SCStream, didStopWithError _: Error) { DispatchQueue.main.async { self.stream = nil; self.end("system") } }

  func placed(_ p: CGPoint) -> CGPoint? {
    guard onScreen.width > 0, onScreen.height > 0, onScreen.contains(p) else { return nil }
    let (x, y) = ((p.x - onScreen.minX) / onScreen.width, (p.y - onScreen.minY) / onScreen.height)
    return CGPoint(x: inPicture.minX + x * inPicture.width, y: inPicture.minY + y * inPicture.height)
  }

  /// A grey square that walks over a dark ground, and tones for the sounds.
  func draw(_ size: CGSize) {
    _ = screens
    let (w, h) = (Int(size.width), Int(size.height)), began = now()
    var n = 0
    let timer = DispatchSource.makeTimerSource(queue: work)
    timer.schedule(deadline: .now(), repeating: 1.0 / 30)
    timer.setEventHandler {
      var made: CVPixelBuffer?
      CVPixelBufferCreate(nil, w, h, kCVPixelFormatType_32BGRA, [kCVPixelBufferIOSurfacePropertiesKey: [:]] as CFDictionary, &made)
      guard let buffer = made else { return }
      CVPixelBufferLockBaseAddress(buffer, [])
      let row = CVPixelBufferGetBytesPerRow(buffer), at = CVPixelBufferGetBaseAddress(buffer)!, side = h / 5, x = (n * 4) % max(1, w - side)
      memset(at, 40, row * h)
      for y in 2 * side..<3 * side { memset(at + y * row + x * 4, 200, side * 4) }
      CVPixelBufferUnlockBaseAddress(buffer, [])
      let time = CMTimeAdd(began, CMTime(value: CMTimeValue(n), timescale: 30))
      guard let film = self.film(for: size, size) else { return }
      film.add(buffer, at: time)
      if madeSound != "missing", let tone = tone(time, 440, 2, madeSound == "tone" ? 4000 : 0) { self.heard.take(tone); film.hear(tone, film.sound) }
      if let tone = tone(time, 880, 1) { film.hear(tone, film.voice) }
      // it clicks on the square after a second, and again after three
      if n == 30 || n == 90 {
        let place = CGPoint(x: (Double(x) + Double(side) / 2) / Double(w), y: 0.5), at = time.seconds
        DispatchQueue.main.async { self.clicks.add(place, at) }
      }
      n += 1
    }
    timer.resume()
    drawing = timer
  }
  var drawing: DispatchSourceTimer?

  // MARK: the end

  @objc func stopPressed() { end() }

  /// Ends it once, whoever asks: the button, the app, the system, or that the app is gone.
  func end(_ why: String = "asked") {
    guard !isEnding else { return }
    isEnding = true
    ticker?.invalidate()
    drawing?.cancel()
    listener?.stopRunning()
    if made == nil { SCContentSharingPicker.shared.isActive = false }
    let finish = {
      // no file may begin any more
      let film = work.sync { () -> Film? in self.isWrong = true; return self.film }
      guard let film, self.keeps else { return self.leave(["state": "cancelled"]) }
      film.finish { error in
        DispatchQueue.main.async {
          self.clicks.finish()
          self.leave(error == nil ? ["state": "done", "clicks": self.clicks.count, "why": why, "sound": work.sync { self.heard.problem } ?? "fine"] : ["state": "failed", "what": "file", "error": "\(error!.localizedDescription)"])
        }
      }
    }
    // the stream first, then the bar: it is seen until nothing is taken any more
    if let stream { stream.stopCapture { _ in DispatchQueue.main.async(execute: finish) } } else { finish() }
  }
  func fail(_ what: String, _ error: Error?) {
    guard !isEnding else { return }
    isEnding = true
    ticker?.invalidate()
    drawing?.cancel()
    listener?.stopRunning()
    keeps = false
    let refused = (error as? SCStreamError)?.code == .userDeclined || (what == "voice" && AVCaptureDevice.authorizationStatus(for: .audio) == .denied)
    leave(["state": "failed", "what": what, "refused": refused, "error": error?.localizedDescription ?? ""])
  }
  func leave(_ last: [String: Any]) {
    guard !isOver else { return }
    isOver = true
    bar.panel.orderOut(nil)
    if !keeps {
      // only what this program made itself
      work.sync { isWrong = true; film?.writer.cancelWriting() }
      clicks.finish()
      for made in [file, clicks.list] { try? FileManager.default.removeItem(at: made) }
    }
    tell(last)
    exit(0)
  }
}

final class VoiceTaker: NSObject, AVCaptureAudioDataOutputSampleBufferDelegate {
  var take: (CMSampleBuffer) -> Void = { _ in }
  func captureOutput(_: AVCaptureOutput, didOutput sample: CMSampleBuffer, from _: AVCaptureConnection) { take(sample) }
}

/// A thirtieth of a second of a tone.
func tone(_ time: CMTime, _ pitch: Double, _ channels: Int, _ loud: Double = 4000) -> CMSampleBuffer? {
  let count = 1600, from = time.seconds
  var values = [Int16](repeating: 0, count: count * channels)
  for i in 0..<count { for c in 0..<channels { values[i * channels + c] = Int16(loud * sin(2 * .pi * pitch * (from + Double(i) / 48000))) } }
  var about = AudioStreamBasicDescription(
    mSampleRate: 48000, mFormatID: kAudioFormatLinearPCM, mFormatFlags: kAudioFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked,
    mBytesPerPacket: UInt32(2 * channels), mFramesPerPacket: 1, mBytesPerFrame: UInt32(2 * channels), mChannelsPerFrame: UInt32(channels), mBitsPerChannel: 16, mReserved: 0)
  var format: CMAudioFormatDescription?, block: CMBlockBuffer?, sample: CMSampleBuffer?
  let bytes = values.count * 2
  CMAudioFormatDescriptionCreate(allocator: nil, asbd: &about, layoutSize: 0, layout: nil, magicCookieSize: 0, magicCookie: nil, extensions: nil, formatDescriptionOut: &format)
  CMBlockBufferCreateWithMemoryBlock(allocator: nil, memoryBlock: nil, blockLength: bytes, blockAllocator: nil, customBlockSource: nil, offsetToData: 0, dataLength: bytes, flags: kCMBlockBufferAssureMemoryNowFlag, blockBufferOut: &block)
  guard let format, let block else { return nil }
  CMBlockBufferReplaceDataBytes(with: values, blockBuffer: block, offsetIntoDestination: 0, dataLength: bytes)
  CMAudioSampleBufferCreateReadyWithPacketDescriptions(allocator: nil, dataBuffer: block, formatDescription: format, sampleCount: count, presentationTimeStamp: time, packetDescriptions: nil, sampleBufferOut: &sample)
  return sample
}

signal(SIGPIPE, SIG_IGN)
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
// the system's window that asks what to record came with macOS 14
if #available(macOS 14.0, *) {
  let recorder = Recorder()
  app.delegate = recorder
  withExtendedLifetime(recorder) { app.run() }
} else {
  tell(["state": "failed", "what": "old"])
}
