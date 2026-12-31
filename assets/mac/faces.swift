// Finds faces and large text in a video. Boxes are in pixels, origin top left.
//   faces <video> <samples per second>  -> {w,h,faces:[[t,[x,y,w,h]...]],text:[[t,[x,y,w,h]...]]}   text: a quick look for text, every other sample
//   faces <video> read <t1,t2,...>      -> {w,h,text:[...]}   reads text carefully at the given seconds; slow, so ask only where the quick look found something
import AVFoundation
import Vision
let A = CommandLine.arguments, a = AVURLAsset(url: URL(fileURLWithPath: A[1]))
let g = AVAssetImageGenerator(asset: a); g.maximumSize = CGSize(width: 960, height: 960); g.requestedTimeToleranceBefore = .zero; g.requestedTimeToleranceAfter = CMTime(seconds: 0.05, preferredTimescale: 600)
let length = CMTimeGetSeconds(try await a.load(.duration)), tr = try await a.loadTracks(withMediaType: .video)[0], s = try await tr.load(.naturalSize); let W = s.width, H = s.height
func px(_ b: CGRect) -> [Double] { [b.minX * W, (1 - b.maxY) * H, b.width * W, b.height * H].map { Double(($0 * 10).rounded() / 10) } }
func textRequest(_ level: VNRequestTextRecognitionLevel) -> VNRecognizeTextRequest { let r = VNRecognizeTextRequest(); r.recognitionLevel = level; r.usesLanguageCorrection = false; r.minimumTextHeight = 0.035; return r }
func boxes(_ r: VNRecognizeTextRequest) -> [[Double]] {
  (r.results ?? []).filter { o in guard let x = o.topCandidates(1).first else { return false }; return x.confidence >= 0.3 && x.string.filter { $0.isLetter || $0.isNumber }.count >= 3 }.map { px($0.boundingBox) }
}
func image(_ t: Double) -> CGImage? { try? g.copyCGImage(at: CMTime(seconds: t, preferredTimescale: 600), actualTime: nil) }
var found: [[Any]] = [], read: [[Any]] = [], out: [String: Any] = ["w": W, "h": H]
if A.count > 3, A[2] == "read" {
  for t in A[3].split(separator: ",").compactMap({ Double($0) }) {
    autoreleasepool { if let c = image(t) { let r = textRequest(.accurate); try? VNImageRequestHandler(cgImage: c).perform([r]); read.append([t] + boxes(r)) } }
  }
} else {
  let rate = A.count > 2 ? Double(A[2]) ?? 2 : 2
  var i = 0
  while Double(i) / rate < length {
    let t = Double(i) / rate
    autoreleasepool { if let c = image(t) {
      let f = VNDetectFaceRectanglesRequest(), r = textRequest(.fast)
      try? VNImageRequestHandler(cgImage: c).perform(i % 2 == 0 ? [f, r] : [f])
      found.append([t] + (f.results ?? []).filter { $0.confidence > 0.4 }.map { px($0.boundingBox) })
      if i % 2 == 0 { read.append([t] + boxes(r)) } } }
    i += 1
  }
  out["faces"] = found
}
out["text"] = read
print(String(data: try JSONSerialization.data(withJSONObject: out), encoding: .utf8)!)
