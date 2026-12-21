// Read just the bottom band of the synthetic Peel latency window. Never save pixels.
import Foundation
import AppKit
import ScreenCaptureKit
import CoreMedia
import CoreVideo

final class Frames: NSObject, SCStreamOutput, SCStreamDelegate {
    private var previous = ""
    private var scale = mach_timebase_info_data_t()

    let windowID: CGWindowID
    let refresh: Int

    init(_ window: SCWindow, refresh: Int) {
        self.windowID = window.windowID
        self.refresh = refresh
        super.init()
        mach_timebase_info(&scale)
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        fputs("Frame stream stopped: \(error)\n", stderr)
        exit(1)
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer buffer: CMSampleBuffer,
                of outputType: SCStreamOutputType) {
        guard outputType == .screen, buffer.isValid,
              let info = (CMSampleBufferGetSampleAttachmentsArray(buffer, createIfNecessary: false)
                    as? [[SCStreamFrameInfo: Any]])?.first,
              let raw = info[.status] as? Int, raw == SCFrameStatus.complete.rawValue,
              let ticks = info[.displayTime] as? UInt64,
              let pixels = buffer.imageBuffer else { return }
        CVPixelBufferLockBaseAddress(pixels, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(pixels, .readOnly) }
        guard let start = CVPixelBufferGetBaseAddress(pixels) else { return }
        let row = CVPixelBufferGetHeight(pixels) - 3
        let column = CVPixelBufferGetWidth(pixels) / 2
        let point = start.advanced(by: row * CVPixelBufferGetBytesPerRow(pixels) + column * 4)
                         .assumingMemoryBound(to: UInt8.self)
        let color = point[2] > 180 && point[1] < 80 ? "red" :
                    point[1] > 180 && point[2] < 155 ? "green" : ""
        guard !color.isEmpty && color != previous else { return }
        previous = color
        let nanos = ticks * UInt64(scale.numer) / UInt64(scale.denom)
        let entries = CGWindowListCopyWindowInfo(.optionIncludingWindow, windowID) as? [[String:Any]]
        let visible = refresh > 0 && entries?.first?[kCGWindowIsOnscreen as String] as? Bool == true
        print(color, nanos, visible ? "onscreen" : "offscreen", refresh)
        fflush(stdout)
    }
}

#if !PEEL_FRAME_TEST
@main
#endif
struct Probe {
    static func captureSize(_ frame: CGRect) -> (width: Int, height: Int)? {
        // ScreenCaptureKit can expose a new window before its bounds are available.
        guard !frame.isEmpty, !frame.isInfinite else { return nil }
        return (max(1, Int(frame.width) / 4), max(4, Int(frame.height) / 4))
    }

    @MainActor static func main() async throws {
        _ = NSApplication.shared
        guard CGPreflightScreenCaptureAccess() else {
            fputs("Screen Recording permission is required for the window-only timing probe.\n", stderr)
            exit(1)
        }
        guard let target = readLine(), let pid = Int32(target), pid > 0 else { exit(2) }
        func display(for window: SCWindow) -> NSScreen? {
            NSScreen.screens.first { screen in
                guard let number = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? UInt32 else { return false }
                return CGDisplayBounds(number).contains(CGPoint(x: window.frame.midX, y: window.frame.midY))
            }
        }
        var found: SCWindow?
        for _ in 0..<40 {
            let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: false)
            found = content.windows.first {
                $0.owningApplication?.processID == pid && $0.title == "Peel latency"
                    && captureSize($0.frame) != nil
            }
            if let window = found, window.isOnScreen, window.windowLayer == NSWindow.Level.floating.rawValue,
               display(for: window) != nil { break }
            try await Task.sleep(nanoseconds: 50_000_000)
        }
        guard let window = found, let size = captureSize(window.frame) else {
            fputs("The synthetic timing window must be on screen.\n", stderr)
            exit(1)
        }
        let filter = SCContentFilter(desktopIndependentWindow: window)
        let config = SCStreamConfiguration()
        config.width = size.width
        config.height = size.height
        config.showsCursor = false
        config.ignoreShadowsSingleWindow = true
        config.minimumFrameInterval = CMTime(value: 1, timescale: 240)
        config.pixelFormat = kCVPixelFormatType_32BGRA
        let frames = Frames(window, refresh: display(for: window)?.maximumFramesPerSecond ?? 0)
        let stream = SCStream(filter: filter, configuration: config, delegate: frames)
        try stream.addStreamOutput(frames, type: .screen, sampleHandlerQueue: DispatchQueue(label: "PeelFrames"))
        try await stream.startCapture()
        while !Task.isCancelled { try await Task.sleep(nanoseconds: 1_000_000_000) }
        try await stream.stopCapture()
    }
}
