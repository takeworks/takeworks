// Find the face and the text bands already in the video:  largest-face <video> <samples per second>  -> JSON {w,h,faces:[[t,x,y,w,h]],texts:[[t,y0,y1]]} (pixels, origin top left)
import AVFoundation
import Vision
let A = CommandLine.arguments; let a = AVURLAsset(url: URL(fileURLWithPath: A[1])); let rate = Double(A[2]) ?? 1
let g = AVAssetImageGenerator(asset: a); g.appliesPreferredTrackTransform = true; g.maximumSize = CGSize(width: 960, height: 960); g.requestedTimeToleranceBefore = CMTime(seconds: 0.2, preferredTimescale: 600); g.requestedTimeToleranceAfter = g.requestedTimeToleranceBefore
let duration = CMTimeGetSeconds(try await a.load(.duration)); let tr = try await a.loadTracks(withMediaType: .video)[0]
let s = try await tr.load(.naturalSize).applying(try await tr.load(.preferredTransform)); let W = abs(s.width), H = abs(s.height)
var faces: [[Double]] = [], texts: [[Double]] = []; var i = 0
while Double(i) / rate < duration {
  let t = Double(i) / rate
  autoreleasepool {
    if let c = try? g.copyCGImage(at: CMTime(seconds: t, preferredTimescale: 600), actualTime: nil) {
      let f = VNDetectFaceRectanglesRequest(), x = VNDetectTextRectanglesRequest()
      try? VNImageRequestHandler(cgImage: c).perform(i % 4 == 0 ? [f, x] : [f])
      if let m = (f.results ?? []).max(by: { $0.boundingBox.width < $1.boundingBox.width })?.boundingBox { faces.append([t, m.minX * W, (1 - m.maxY) * H, m.width * W, m.height * H].map { ($0 * 100).rounded() / 100 }) }
      for r in x.results ?? [] where r.confidence > 0.5 { texts.append([t, (1 - r.boundingBox.maxY) * H, (1 - r.boundingBox.minY) * H].map { ($0 * 10).rounded() / 10 }) }
    }
  }
  i += 1
}
print(String(data: try JSONSerialization.data(withJSONObject: ["w": W, "h": H, "duration": duration, "faces": faces, "texts": texts]), encoding: .utf8)!)
