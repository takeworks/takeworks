// Separate the person from the background:  speaker <w> <h> [accurate]   reads raw BGRA frames from stdin, for each frame returns 8 bytes (width, height) then a gray mask
import CoreVideo
import Foundation
import Vision
let w = Int(CommandLine.arguments[1])!, h = Int(CommandLine.arguments[2])!, n = w * h * 4
let input = FileHandle.standardInput, output = FileHandle.standardOutput
let q = VNGeneratePersonSegmentationRequest()
q.qualityLevel = CommandLine.arguments.count > 3 && CommandLine.arguments[3] == "accurate" ? .accurate : .balanced
q.outputPixelFormat = kCVPixelFormatType_OneComponent8
let handler = VNSequenceRequestHandler()
while true {
  var d = Data(); while d.count < n { let x = input.readData(ofLength: n - d.count); if x.isEmpty { exit(0) }; d.append(x) }
  autoreleasepool {
    var b: CVPixelBuffer?; CVPixelBufferCreate(nil, w, h, kCVPixelFormatType_32BGRA, [kCVPixelBufferIOSurfacePropertiesKey: [:]] as CFDictionary, &b); let p = b!
    CVPixelBufferLockBaseAddress(p, []); let to = CVPixelBufferGetBaseAddress(p)!, r = CVPixelBufferGetBytesPerRow(p)
    d.withUnsafeBytes { s in for y in 0..<h { memcpy(to + y * r, s.baseAddress! + y * w * 4, w * 4) } }; CVPixelBufferUnlockBaseAddress(p, [])
    try? handler.perform([q], on: p); var o = Data()
    if let m = q.results?.first?.pixelBuffer {
      CVPixelBufferLockBaseAddress(m, .readOnly); let mw = CVPixelBufferGetWidth(m), mh = CVPixelBufferGetHeight(m), mr = CVPixelBufferGetBytesPerRow(m), a = CVPixelBufferGetBaseAddress(m)!
      for v in [UInt32(mw), UInt32(mh)] { withUnsafeBytes(of: v.littleEndian) { o.append(contentsOf: $0) } }
      for y in 0..<mh { o.append(Data(bytes: a + y * mr, count: mw)) }; CVPixelBufferUnlockBaseAddress(m, .readOnly)
    } else { o = Data(count: 8) }
    output.write(o)
  }
}
