#!/usr/bin/env swift

import Darwin
import Foundation
@preconcurrency import IOKit.hid

private let defaultVendorID = 0x5262
private let defaultProductID = 0x4e4b
private let defaultUsagePage = 0xff60
private let defaultUsage = 0x61
private let reportSize = 32

private struct Options {
    var output = URL(fileURLWithPath: "/tmp/keypulse/minix-live.csv")
    var eventLimit = 10
    var timeoutSeconds = 30
    var vendorID = defaultVendorID
    var productID = defaultProductID
    var usagePage = defaultUsagePage
    var usage = defaultUsage
}

private enum ScriptError: Error, CustomStringConvertible {
    case usage(String)
    case invalidInteger(String)
    case managerOpenFailed(IOReturn)
    case deviceOpenFailed(IOReturn)
    case unsupportedReport(Int)
    case missingRawHID

    var description: String {
        switch self {
        case .usage(let message):
            return message
        case .invalidInteger(let value):
            return "invalid integer value `\(value)`"
        case .managerOpenFailed(let code):
            return "could not open IOHIDManager (\(codeLabel(code)))"
        case .deviceOpenFailed(let code):
            return "could not open miniX Raw HID interface (\(codeLabel(code))); close Vial, WebHID tabs, or minix-insight and reconnect miniX"
        case .unsupportedReport(let length):
            return "received unsupported \(length)-byte report"
        case .missingRawHID:
            return "timed out before finding miniX Raw HID; verify miniX is connected and exposes usage page 0xff60 usage 0x61"
        }
    }
}

private struct LegacyEvent {
    let hostTime: Date
    let hostTimeNs: Int64
    let qmkTimeMs: UInt32
    let sequence: UInt32
    let row: UInt8
    let col: UInt8
    let pressed: Bool
    let layer: UInt8
    let keycode: UInt16
}

private final class MiniXCapture {
    private let options: Options
    private let isoFormatter: ISO8601DateFormatter
    private var manager: IOHIDManager?
    private var devices: [IOHIDDevice] = []
    private var buffers: [IOHIDDevice: UnsafeMutablePointer<UInt8>] = [:]
    private var file: FileHandle?
    private var eventCount = 0
    private var sawDevice = false
    private var finishing = false
    private var finished = false

    var exitCode: Int32 = 1

    init(options: Options) {
        self.options = options
        self.isoFormatter = ISO8601DateFormatter()
        self.isoFormatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    }

    func start() {
        do {
            try prepareOutputFile()
            try setupManager()
        } catch {
            finish(error)
            return
        }

        DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(options.timeoutSeconds)) { [weak self] in
            self?.timeout()
        }
    }

    func deviceMatched(_ device: IOHIDDevice) {
        guard !finished else { return }
        guard !devices.contains(where: { $0 === device }) else { return }

        let result = IOHIDDeviceOpen(device, IOOptionBits(kIOHIDOptionsTypeNone))
        guard result == kIOReturnSuccess else {
            finish(ScriptError.deviceOpenFailed(result))
            return
        }

        sawDevice = true
        devices.append(device)

        let buffer = UnsafeMutablePointer<UInt8>.allocate(capacity: reportSize + 1)
        buffer.initialize(repeating: 0, count: reportSize + 1)
        buffers[device] = buffer

        let context = UnsafeMutableRawPointer(Unmanaged.passUnretained(self).toOpaque())
        IOHIDDeviceRegisterInputReportCallback(
            device,
            buffer,
            reportSize + 1,
            inputReportCallback,
            context
        )
        IOHIDDeviceScheduleWithRunLoop(device, CFRunLoopGetMain(), CFRunLoopMode.defaultMode.rawValue)

        fputs("connected: \(deviceName(device))\n", stderr)
    }

    func deviceRemoved(_ device: IOHIDDevice) {
        unregister(device)
        devices.removeAll { $0 === device }
    }

    func inputReport(device: IOHIDDevice, report: UnsafeMutablePointer<UInt8>, length: CFIndex) {
        guard !finished, !finishing else { return }
        let bytes = Array(UnsafeBufferPointer(start: report, count: length))
        guard let event = parseLegacyEvent(bytes) else {
            scheduleFinish(ScriptError.unsupportedReport(length))
            return
        }

        do {
            try write(event)
        } catch {
            finish(error)
            return
        }

        eventCount += 1
        print("event \(eventCount): seq=\(event.sequence) row=\(event.row) col=\(event.col) pressed=\(event.pressed ? 1 : 0) layer=\(event.layer) keycode=\(event.keycode)")

        if eventCount >= options.eventLimit {
            scheduleFinish(nil)
        }
    }

    private func prepareOutputFile() throws {
        let directory = options.output.deletingLastPathComponent()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        FileManager.default.createFile(atPath: options.output.path, contents: nil)
        file = try FileHandle(forWritingTo: options.output)
        try writeLine("host_time_iso,host_time_ns,qmk_time_ms,seq,row,col,pressed,layer,keycode")
    }

    private func setupManager() throws {
        let manager = IOHIDManagerCreate(kCFAllocatorDefault, IOOptionBits(kIOHIDOptionsTypeNone))
        self.manager = manager

        let match = [
            kIOHIDVendorIDKey as String: options.vendorID,
            kIOHIDProductIDKey as String: options.productID,
            kIOHIDDeviceUsagePageKey as String: options.usagePage,
            kIOHIDDeviceUsageKey as String: options.usage,
        ] as CFDictionary
        IOHIDManagerSetDeviceMatching(manager, match)

        let context = UnsafeMutableRawPointer(Unmanaged.passUnretained(self).toOpaque())
        IOHIDManagerRegisterDeviceMatchingCallback(manager, deviceMatchedCallback, context)
        IOHIDManagerRegisterDeviceRemovalCallback(manager, deviceRemovedCallback, context)
        IOHIDManagerScheduleWithRunLoop(manager, CFRunLoopGetMain(), CFRunLoopMode.defaultMode.rawValue)

        let result = IOHIDManagerOpen(manager, IOOptionBits(kIOHIDOptionsTypeNone))
        guard result == kIOReturnSuccess else {
            throw ScriptError.managerOpenFailed(result)
        }

        fputs(
            String(
                format: "waiting: vid=0x%04x pid=0x%04x usage_page=0x%04x usage=0x%02x events=%d timeout=%ds\n",
                options.vendorID,
                options.productID,
                options.usagePage,
                options.usage,
                options.eventLimit,
                options.timeoutSeconds
            ),
            stderr
        )
    }

    private func timeout() {
        guard !finished else { return }
        if eventCount > 0 {
            finish(nil)
        } else if sawDevice {
            finish(ScriptError.usage("timed out waiting for miniX key events; press a few keys while capture is running"))
        } else {
            finish(ScriptError.missingRawHID)
        }
    }

    private func write(_ event: LegacyEvent) throws {
        let hostTimeISO = isoFormatter.string(from: event.hostTime)
        try writeLine(
            "\(hostTimeISO),\(event.hostTimeNs),\(event.qmkTimeMs),\(event.sequence),\(event.row),\(event.col),\(event.pressed ? 1 : 0),\(event.layer),\(event.keycode)"
        )
    }

    private func writeLine(_ line: String) throws {
        guard let data = "\(line)\n".data(using: .utf8) else { return }
        try file?.write(contentsOf: data)
    }

    private func finish(_ error: Error?) {
        guard !finished else { return }
        finished = true
        finishing = true

        for device in devices {
            unregister(device)
        }
        devices.removeAll()

        if let manager {
            IOHIDManagerUnscheduleFromRunLoop(manager, CFRunLoopGetMain(), CFRunLoopMode.defaultMode.rawValue)
            IOHIDManagerClose(manager, IOOptionBits(kIOHIDOptionsTypeNone))
        }
        manager = nil

        try? file?.close()
        file = nil

        if let error {
            fputs("error: \(error)\n", stderr)
            if eventCount > 0 {
                fputs("partial_output: \(options.output.path)\n", stderr)
            }
            exitCode = 1
        } else {
            print("captured_events: \(eventCount)")
            print("output: \(options.output.path)")
            exitCode = 0
        }

        CFRunLoopStop(CFRunLoopGetMain())
    }

    private func scheduleFinish(_ error: Error?) {
        guard !finishing else { return }
        finishing = true
        DispatchQueue.main.async { [weak self] in
            self?.finish(error)
        }
    }

    private func unregister(_ device: IOHIDDevice) {
        IOHIDDeviceUnscheduleFromRunLoop(device, CFRunLoopGetMain(), CFRunLoopMode.defaultMode.rawValue)
        IOHIDDeviceClose(device, IOOptionBits(kIOHIDOptionsTypeNone))
        if let buffer = buffers.removeValue(forKey: device) {
            buffer.deinitialize(count: reportSize + 1)
            buffer.deallocate()
        }
    }
}

private func parseLegacyEvent(_ bytes: [UInt8]) -> LegacyEvent? {
    guard let offset = eventOffset(bytes), bytes.count >= offset + reportSize else {
        return nil
    }
    guard bytes[offset + 2] == 1, bytes[offset + 3] == 1 else {
        return nil
    }

    let now = Date()
    return LegacyEvent(
        hostTime: now,
        hostTimeNs: Int64(now.timeIntervalSince1970 * 1_000_000_000),
        qmkTimeMs: readUInt32(bytes, offset + 8),
        sequence: readUInt32(bytes, offset + 14),
        row: bytes[offset + 4],
        col: bytes[offset + 5],
        pressed: bytes[offset + 6] != 0,
        layer: bytes[offset + 7],
        keycode: readUInt16(bytes, offset + 12)
    )
}

private func eventOffset(_ bytes: [UInt8]) -> Int? {
    if bytes.count >= 2, bytes[0] == UInt8(ascii: "K"), bytes[1] == UInt8(ascii: "S") {
        return 0
    }
    if bytes.count >= 3, bytes[1] == UInt8(ascii: "K"), bytes[2] == UInt8(ascii: "S") {
        return 1
    }
    return nil
}

private func readUInt16(_ bytes: [UInt8], _ offset: Int) -> UInt16 {
    UInt16(bytes[offset]) | (UInt16(bytes[offset + 1]) << 8)
}

private func readUInt32(_ bytes: [UInt8], _ offset: Int) -> UInt32 {
    UInt32(bytes[offset])
        | (UInt32(bytes[offset + 1]) << 8)
        | (UInt32(bytes[offset + 2]) << 16)
        | (UInt32(bytes[offset + 3]) << 24)
}

private func deviceName(_ device: IOHIDDevice) -> String {
    if let product = IOHIDDeviceGetProperty(device, kIOHIDProductKey as CFString) as? String {
        return product
    }
    return "miniX"
}

private func codeLabel(_ code: IOReturn) -> String {
    String(format: "0x%08x", UInt32(bitPattern: code))
}

private func parseOptions(_ arguments: [String]) throws -> Options {
    var options = Options()
    var index = 1

    while index < arguments.count {
        let argument = arguments[index]
        switch argument {
        case "-h", "--help":
            printHelp()
            exit(0)
        case "-o", "--output":
            options.output = URL(fileURLWithPath: try nextValue(arguments, &index, argument))
        case "-n", "--events":
            options.eventLimit = try parsePositiveInt(try nextValue(arguments, &index, argument))
        case "--timeout":
            options.timeoutSeconds = try parsePositiveInt(try nextValue(arguments, &index, argument))
        case "--vid":
            options.vendorID = try parseInteger(try nextValue(arguments, &index, argument))
        case "--pid":
            options.productID = try parseInteger(try nextValue(arguments, &index, argument))
        case "--usage-page":
            options.usagePage = try parseInteger(try nextValue(arguments, &index, argument))
        case "--usage":
            options.usage = try parseInteger(try nextValue(arguments, &index, argument))
        default:
            throw ScriptError.usage("unknown option `\(argument)`")
        }

        index += 1
    }

    return options
}

private func nextValue(_ arguments: [String], _ index: inout Int, _ option: String) throws -> String {
    index += 1
    guard index < arguments.count else {
        throw ScriptError.usage("missing value for \(option)")
    }
    return arguments[index]
}

private func parsePositiveInt(_ value: String) throws -> Int {
    let parsed = try parseInteger(value)
    guard parsed > 0 else {
        throw ScriptError.invalidInteger(value)
    }
    return parsed
}

private func parseInteger(_ value: String) throws -> Int {
    if value.hasPrefix("0x") || value.hasPrefix("0X") {
        guard let parsed = Int(value.dropFirst(2), radix: 16) else {
            throw ScriptError.invalidInteger(value)
        }
        return parsed
    }

    guard let parsed = Int(value) else {
        throw ScriptError.invalidInteger(value)
    }
    return parsed
}

private func printHelp() {
    print(
        """
        Usage:
          swift scripts/minix_live_capture.swift [options]

        Options:
          -o, --output <path>       CSV output path (default: /tmp/keypulse/minix-live.csv)
          -n, --events <count>      Number of events to capture (default: 10)
          --timeout <seconds>       Capture timeout (default: 30)
          --vid <id>                USB vendor id (default: 0x5262)
          --pid <id>                USB product id (default: 0x4e4b)
          --usage-page <id>         HID usage page (default: 0xff60)
          --usage <id>              HID usage (default: 0x61)
        """
    )
}

do {
    let options = try parseOptions(CommandLine.arguments)
    let capture = MiniXCapture(options: options)
    capture.start()
    CFRunLoopRun()
    exit(capture.exitCode)
} catch {
    fputs("error: \(error)\n", stderr)
    printHelp()
    exit(1)
}

private func deviceMatchedCallback(
    context: UnsafeMutableRawPointer?,
    result: IOReturn,
    sender: UnsafeMutableRawPointer?,
    device: IOHIDDevice
) {
    guard result == kIOReturnSuccess, let context else { return }
    Unmanaged<MiniXCapture>.fromOpaque(context).takeUnretainedValue().deviceMatched(device)
}

private func deviceRemovedCallback(
    context: UnsafeMutableRawPointer?,
    result: IOReturn,
    sender: UnsafeMutableRawPointer?,
    device: IOHIDDevice
) {
    guard result == kIOReturnSuccess, let context else { return }
    Unmanaged<MiniXCapture>.fromOpaque(context).takeUnretainedValue().deviceRemoved(device)
}

private func inputReportCallback(
    context: UnsafeMutableRawPointer?,
    result: IOReturn,
    sender: UnsafeMutableRawPointer?,
    type: IOHIDReportType,
    reportID: UInt32,
    report: UnsafeMutablePointer<UInt8>,
    reportLength: CFIndex
) {
    guard result == kIOReturnSuccess, let context, let sender else { return }
    let device = unsafeBitCast(sender, to: IOHIDDevice.self)
    Unmanaged<MiniXCapture>.fromOpaque(context).takeUnretainedValue().inputReport(
        device: device,
        report: report,
        length: reportLength
    )
}
