// Drives and shoots the window of the sandbox Natamux app for manual tests (docs/manual-testing.md).
// Run: /usr/bin/swift scripts/manual-test-input.swift <command> ...
//   window <pid>                                 window id, x, y, width, height (points)
//   shot <pid> <out.png>                         a PNG of that window only
//   click <pid> <x> <y> [--right] [--double] [--front]   x, y are points inside the window
//   type <pid> <text> [--front]
//   key <pid> <keys> [--front]                   such as cmd-k, escape, enter, shift-tab
// Events go to the pid, so the owner's focus stays. --front brings the window to the front and
// posts a global event instead, for when the app ignores events sent to its pid; it refuses when
// the front window then belongs to another process, and puts the cursor back after a click.
import AppKit
import ApplicationServices
import CoreGraphics
import Foundation

struct Failure: Error {
    let message: String
    init(_ message: String) { self.message = message }
}

let usage = """
    usage: manual-test-input.swift window <pid> | shot <pid> <out.png>
           | click <pid> <x> <y> [--right] [--double] [--front]
           | type <pid> <text> [--front] | key <pid> <keys> [--front]
    """

struct Window {
    let id: CGWindowID
    let bounds: CGRect
}

func windows(of pid: pid_t) -> [Window] {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
        as? [[String: Any]] ?? []
    return list.compactMap { info in
        guard (info[kCGWindowOwnerPID as String] as? pid_t) == pid,
              (info[kCGWindowLayer as String] as? Int) == 0,
              let number = info[kCGWindowNumber as String] as? CGWindowID,
              let dict = info[kCGWindowBounds as String] as? NSDictionary,
              let bounds = CGRect(dictionaryRepresentation: dict)
        else { return nil }
        return Window(id: number, bounds: bounds)
    }
}

/// The biggest normal window of the pid: the main window, not a menu or a tooltip.
func mainWindow(_ pid: pid_t) throws -> Window {
    guard kill(pid, 0) == 0 else { throw Failure("No process with pid \(pid).") }
    guard let window = windows(of: pid).max(by: { $0.bounds.width * $0.bounds.height < $1.bounds.width * $1.bounds.height })
    else { throw Failure("Process \(pid) has no window on screen.") }
    return window
}

/// The owner of the frontmost normal window on screen (the list runs front to back).
func frontOwnerPid() -> pid_t? {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
        as? [[String: Any]] ?? []
    let front = list.first { ($0[kCGWindowLayer as String] as? Int) == 0 }
    return front?[kCGWindowOwnerPID as String] as? pid_t
}

func needAccessibility() throws {
    guard AXIsProcessTrusted() else {
        throw Failure("""
            Input needs Accessibility permission for the app that runs this script (your terminal or Natamux).
            Grant it in System Settings > Privacy & Security > Accessibility, then run again.
            """)
    }
}

/// Brings the window to the front and checks that it is there, before any global event.
func bringToFront(_ pid: pid_t) throws {
    NSRunningApplication(processIdentifier: pid)?.activate(options: [])
    for _ in 0..<20 where frontOwnerPid() != pid {
        Thread.sleep(forTimeInterval: 0.1)
    }
    guard frontOwnerPid() == pid else {
        throw Failure("The front window belongs to another process (pid \(frontOwnerPid().map(String.init) ?? "none")). No input sent.")
    }
}

func post(_ event: CGEvent?, _ pid: pid_t, front: Bool) {
    guard let event else { return }
    if front { event.post(tap: .cghidEventTap) } else { event.postToPid(pid) }
}

func pid(_ text: String) throws -> pid_t {
    guard let value = pid_t(text), value > 0 else { throw Failure("Not a pid: \(text)") }
    return value
}

func click(_ pid: pid_t, _ x: Double, _ y: Double, right: Bool, double: Bool, front: Bool) throws {
    try needAccessibility()
    let window = try mainWindow(pid)
    guard x >= 0, y >= 0, x < window.bounds.width, y < window.bounds.height else {
        throw Failure("\(x),\(y) is outside the window (\(Int(window.bounds.width))x\(Int(window.bounds.height))).")
    }
    let point = CGPoint(x: window.bounds.minX + x, y: window.bounds.minY + y)
    let saved = CGEvent(source: nil)?.location
    if front { try bringToFront(pid) }
    let (down, up, button): (CGEventType, CGEventType, CGMouseButton) =
        right ? (.rightMouseDown, .rightMouseUp, .right) : (.leftMouseDown, .leftMouseUp, .left)
    for count in 1...(double ? 2 : 1) {
        for type in [down, up] {
            let event = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: point, mouseButton: button)
            event?.setIntegerValueField(.mouseEventClickState, value: Int64(count))
            post(event, pid, front: front)
            Thread.sleep(forTimeInterval: 0.03)
        }
    }
    if front, let saved { CGWarpMouseCursorPosition(saved) }
}

func type(_ pid: pid_t, _ text: String, front: Bool) throws {
    try needAccessibility()
    _ = try mainWindow(pid)
    if front { try bringToFront(pid) }
    // One event per character keeps Vietnamese letters and emoji whole.
    for character in text {
        let units = Array(String(character).utf16)
        for down in [true, false] {
            let event = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: down)
            event?.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
            post(event, pid, front: front)
        }
        Thread.sleep(forTimeInterval: 0.01)
    }
}

let keyCodes: [String: CGKeyCode] = [
    "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9, "b": 11, "q": 12,
    "w": 13, "e": 14, "r": 15, "y": 16, "t": 17, "1": 18, "2": 19, "3": 20, "4": 21, "6": 22, "5": 23,
    "=": 24, "9": 25, "7": 26, "minus": 27, "8": 28, "0": 29, "]": 30, "o": 31, "u": 32, "[": 33,
    "i": 34, "p": 35, "l": 37, "j": 38, "'": 39, "k": 40, ";": 41, "\\": 42, ",": 43, "/": 44, "n": 45,
    "m": 46, ".": 47, "`": 50,
    "enter": 36, "return": 36, "tab": 48, "space": 49, "backspace": 51, "delete": 51, "escape": 53,
    "esc": 53, "forwarddelete": 117, "home": 115, "end": 119, "pageup": 116, "pagedown": 121,
    "left": 123, "right": 124, "down": 125, "up": 126,
    "f1": 122, "f2": 120, "f3": 99, "f4": 118, "f5": 96, "f6": 97, "f7": 98, "f8": 100, "f9": 101,
    "f10": 109, "f11": 103, "f12": 111,
]

let modifierFlags: [String: CGEventFlags] = [
    "cmd": .maskCommand, "shift": .maskShift, "alt": .maskAlternate, "option": .maskAlternate,
    "ctrl": .maskControl,
]

func key(_ pid: pid_t, _ chord: String, front: Bool) throws {
    var parts = chord.lowercased().split(separator: "-", omittingEmptySubsequences: false).map(String.init)
    // "cmd--" is cmd and the minus key.
    if parts.last == "" { parts.removeLast(); parts[parts.count - 1] = "minus" }
    guard let name = parts.last, let code = keyCodes[name] else { throw Failure("Unknown key in \(chord).") }
    var flags: CGEventFlags = []
    for modifier in parts.dropLast() {
        guard let flag = modifierFlags[modifier] else { throw Failure("Unknown modifier \(modifier) in \(chord).") }
        flags.insert(flag)
    }
    try needAccessibility()
    _ = try mainWindow(pid)
    if front { try bringToFront(pid) }
    for down in [true, false] {
        let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)
        event?.flags = flags
        post(event, pid, front: front)
    }
}

func shot(_ pid: pid_t, _ path: String) throws {
    let window = try mainWindow(pid)
    let capture = Process()
    capture.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    capture.arguments = ["-x", "-o", "-l", String(window.id), path]
    try capture.run()
    capture.waitUntilExit()
    guard capture.terminationStatus == 0, FileManager.default.fileExists(atPath: path) else {
        throw Failure("screencapture failed. It needs Screen Recording permission for the app that runs this script.")
    }
    print(path)
}

do {
    var arguments = Array(CommandLine.arguments.dropFirst())
    let flags = Set(arguments.filter { $0.hasPrefix("--") })
    arguments.removeAll { $0.hasPrefix("--") }
    let front = flags.contains("--front")
    guard flags.isSubset(of: ["--front", "--right", "--double"]) else { throw Failure(usage) }
    switch (arguments.first, arguments.count) {
    case ("window", 2):
        let window = try mainWindow(try pid(arguments[1]))
        let b = window.bounds
        print("\(window.id) \(Int(b.minX)) \(Int(b.minY)) \(Int(b.width)) \(Int(b.height))")
    case ("shot", 3):
        try shot(try pid(arguments[1]), arguments[2])
    case ("click", 4):
        guard let x = Double(arguments[2]), let y = Double(arguments[3]) else { throw Failure(usage) }
        try click(try pid(arguments[1]), x, y, right: flags.contains("--right"), double: flags.contains("--double"), front: front)
    case ("type", 3):
        try type(try pid(arguments[1]), arguments[2], front: front)
    case ("key", 3):
        try key(try pid(arguments[1]), arguments[2], front: front)
    default:
        throw Failure(usage)
    }
} catch let failure as Failure {
    FileHandle.standardError.write(Data("manual-test-input: \(failure.message)\n".utf8))
    exit(1)
} catch {
    FileHandle.standardError.write(Data("manual-test-input: \(error.localizedDescription)\n".utf8))
    exit(1)
}
