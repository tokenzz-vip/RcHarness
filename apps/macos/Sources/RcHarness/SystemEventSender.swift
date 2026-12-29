import AppKit
import Carbon.HIToolbox
import CoreGraphics
import Foundation

/// macOS virtual key codes (HIToolbox kVK_*) used by the built-in actions.
enum VirtualKey {
    static let returnKey: CGKeyCode = 0x24
    static let tab: CGKeyCode = 0x30
    static let delete: CGKeyCode = 0x33
    static let escape: CGKeyCode = 0x35
    static let upArrow: CGKeyCode = 0x7E
    static let downArrow: CGKeyCode = 0x7D
    static let leftArrow: CGKeyCode = 0x7B
    static let rightArrow: CGKeyCode = 0x7C
    static let rightCommand: CGKeyCode = 0x36
    static let command: CGKeyCode = 0x37
    static let function: CGKeyCode = 0x3F
    static let option: CGKeyCode = 0x3A
    static let rightOption: CGKeyCode = 0x3D
    static let c: CGKeyCode = 0x08
    static let v: CGKeyCode = 0x09
    static let leftBracket: CGKeyCode = 0x21
    static let rightBracket: CGKeyCode = 0x1E

    static let fnNavigation: [CGKeyCode: CGKeyCode] = [
        delete: CGKeyCode(kVK_ForwardDelete),
        upArrow: CGKeyCode(kVK_PageUp),
        downArrow: CGKeyCode(kVK_PageDown),
        leftArrow: CGKeyCode(kVK_Home),
        rightArrow: CGKeyCode(kVK_End)
    ]

    static let modifierDeviceFlags: [CGKeyCode: CGEventFlags] = [
        command: .init(rawValue: 0x08), rightCommand: .init(rawValue: 0x10),
        option: .init(rawValue: 0x20), rightOption: .init(rawValue: 0x40),
        CGKeyCode(kVK_Shift): .init(rawValue: 0x02), CGKeyCode(kVK_RightShift): .init(rawValue: 0x04),
        CGKeyCode(kVK_Control): .init(rawValue: 0x01), CGKeyCode(kVK_RightControl): .init(rawValue: 0x2000)
    ]
}

/// NX_KEYTYPE_* codes for system-defined media key events.
private enum MediaKey {
    static let soundUp = 0
    static let soundDown = 1
    static let mute = 7
    static let play = 16
}

/// Every synthesized event goes through `postEvent`, so tests can observe all
/// output without posting into the real session.
final class SystemEventSender {
    static let keyboardEventMarker: Int64 = 0x5263_4861_726E_6573
    private static let modifierKeyCodes: Set<CGKeyCode> = [
        0x36, 0x37, 0x38, 0x39, 0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F,
    ]
    private struct HeldKey: Hashable {
        let keyCode: CGKeyCode
        let flags: UInt64
        let usesFunctionSource: Bool
    }

    // Posting at cghidEventTap does not change a nil source's state table.
    // Keep Fn in the HID table, as on the physical Fn/Globe keyboard path.
    private let functionKeySource = CGEventSource(stateID: .hidSystemState)
    private let cursorLocation: () -> CGPoint
    private let postEvent: (CGEvent) -> Void
    private let movePointer: (CGPoint) -> Void
    private let openApplication: (URL) -> Void
    private let desktopController: any DesktopController
    private var heldKeys: [HeldKey: Int] = [:]
    private var keyUsesFunctionSource: [CGKeyCode: Bool] = [:]
    private var heldMouseButtons: [UInt32: Int] = [:]
    private var heldMediaKeys: [Int: Int] = [:]

    private var heldModifiers: CGEventFlags {
        heldKeys.keys.reduce(CGEventFlags()) { $0.union(CGEventFlags(rawValue: $1.flags)) }
    }

    init(
        cursorLocation: @escaping () -> CGPoint = { CGEvent(source: nil)?.location ?? .zero },
        postEvent: @escaping (CGEvent) -> Void = { $0.post(tap: .cghidEventTap) },
        movePointer: @escaping (CGPoint) -> Void = { CGWarpMouseCursorPosition($0) },
        openApplication: @escaping (URL) -> Void = { NSWorkspace.shared.open($0) },
        desktopController: any DesktopController = SystemDesktopController.shared
    ) {
        self.cursorLocation = cursorLocation
        self.postEvent = postEvent
        self.movePointer = movePointer
        self.openApplication = openApplication
        self.desktopController = desktopController
    }

    func sendVoiceTrigger(_ mapping: ButtonMapping, pressed: Bool) {
        if mapping == .siriLauncher {
            send(mapping, pressed: pressed)
        } else if let shortcut = mapping.shortcutForVoice {
            sendShortcut(shortcut, pressed: pressed)
        }
    }

    // The originating login session is no longer active. Release only the
    // local ownership of its modifiers, without posting into another session.
    func forgetVoiceTrigger(_ mapping: ButtonMapping) {
        guard let shortcut = mapping.shortcutForVoice else { return }
        sendShortcut(shortcut, pressed: false, postRelease: false)
    }

    func send(_ mapping: ButtonMapping, pressed: Bool) {
        switch mapping.action {
        case .enter: heldKey(VirtualKey.returnKey, flags: [], pressed: pressed)
        case .backspace, .rapidDelete: heldKey(VirtualKey.delete, flags: [], pressed: pressed)
        case .escape: heldKey(VirtualKey.escape, flags: [], pressed: pressed)
        case .arrowUp: heldKey(VirtualKey.upArrow, flags: [], pressed: pressed)
        case .arrowDown: heldKey(VirtualKey.downArrow, flags: [], pressed: pressed)
        case .arrowLeft: heldKey(VirtualKey.leftArrow, flags: [], pressed: pressed)
        case .arrowRight: heldKey(VirtualKey.rightArrow, flags: [], pressed: pressed)
        case .rightCommand: heldKey(VirtualKey.rightCommand, flags: .maskCommand, pressed: pressed)
        case .leftCommand: heldKey(VirtualKey.command, flags: .maskCommand, pressed: pressed)
        case .fn:
            guard let functionKeySource else {
                Log.hid.error("Cannot create HID event source for Fn")
                return
            }
            heldKey(VirtualKey.function, flags: .maskSecondaryFn, pressed: pressed, source: functionKeySource)
        case .leftOption: heldKey(VirtualKey.option, flags: .maskAlternate, pressed: pressed)
        case .rightOption: heldKey(VirtualKey.rightOption, flags: .maskAlternate, pressed: pressed)
        case .copy: heldKey(VirtualKey.c, flags: .maskCommand, pressed: pressed)
        case .paste: heldKey(VirtualKey.v, flags: .maskCommand, pressed: pressed)
        case .browserBack: heldKey(VirtualKey.leftBracket, flags: .maskCommand, pressed: pressed)
        case .browserForward: heldKey(VirtualKey.rightBracket, flags: .maskCommand, pressed: pressed)
        case .showAllWindows:
            guard pressed else { return }
            shortcutEvent(RecordedShortcut(keyCode: VirtualKey.upArrow,
                modifiers: CGEventFlags.maskControl.rawValue, label: "Control + ↑"))
        case .showDesktop:
            guard pressed, desktopController.isSupported else { return }
            desktopController.toggle()
        case .mouseLeft: mouse(.left, pressed: pressed)
        case .mouseRight: mouse(.right, pressed: pressed)
        case .pointerUp: move(0, -12, pressed: pressed)
        case .pointerDown: move(0, 12, pressed: pressed)
        case .pointerLeft: move(-12, 0, pressed: pressed)
        case .pointerRight: move(12, 0, pressed: pressed)
        case .scrollUp: scroll(4, pressed: pressed)
        case .scrollDown: scroll(-4, pressed: pressed)
        case .recordedShortcut:
            if pressed, let shortcut = mapping.shortcut { shortcutEvent(shortcut) }
        case .openApplication:
            if pressed, let path = mapping.applicationPath { openApplication(URL(fileURLWithPath: path)) }
        case .volumeUp: mediaKey(MediaKey.soundUp, pressed: pressed)
        case .volumeDown: mediaKey(MediaKey.soundDown, pressed: pressed)
        case .mute: mediaKey(MediaKey.mute, pressed: pressed)
        case .playPause: mediaKey(MediaKey.play, pressed: pressed)
        case .phrase, .macro, .switchToNativeMode, .toggleMouseMode, .openHarnessSwitcher, .openPhrases, .showShortcuts, .switchApplications,
             .focusChatGPT, .focusClaude, .focusCursor, .focusDeepSeek, .focusWorkBuddy, .focusOpenCode, .disabled: break
        }
    }

    func typeText(_ text: String) {
        var chunks: [[UInt16]] = [[]]
        // Never split a UTF-16 surrogate pair across two Unicode events.
        for scalar in text.unicodeScalars {
            let units = Array(String(scalar).utf16)
            if chunks[chunks.count - 1].count + units.count > 20 { chunks.append([]) }
            chunks[chunks.count - 1].append(contentsOf: units)
        }
        for chunk in chunks where !chunk.isEmpty {
            for down in [true, false] {
                guard let event = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: down) else { continue }
                event.keyboardSetUnicodeString(stringLength: chunk.count, unicodeString: chunk)
                postKeyboardEvent(event)
            }
        }
    }

    private func mediaKey(_ code: Int, pressed: Bool) {
        let count = heldMediaKeys[code, default: 0]
        if pressed {
            heldMediaKeys[code] = count + 1
            guard count == 0 else { return }
        } else {
            guard count > 0 else { return }
            if count == 1 { heldMediaKeys.removeValue(forKey: code) }
            else { heldMediaKeys[code] = count - 1; return }
        }
        let flags = pressed ? 0xA00 : 0xB00
        let event = NSEvent.otherEvent(with: .systemDefined, location: .zero, modifierFlags: NSEvent.ModifierFlags(rawValue: UInt(flags)),
                                       timestamp: 0, windowNumber: 0, context: nil, subtype: 8, data1: (code << 16) | flags, data2: -1)
        if let event = event?.cgEvent { postEvent(event) }
    }

    private func key(_ code: CGKeyCode, flags: CGEventFlags = [], pressed: Bool, source: CGEventSource? = nil) {
        guard let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: pressed) else { return }
        var eventFlags = flags.union(heldModifiers)
        if event.type == .flagsChanged {
            eventFlags.formUnion(event.flags.intersection(.maskAlphaShift))
        } else {
            // Keep native keypad and function/navigation flags local to this event.
            eventFlags.formUnion(event.flags.intersection([.maskNumericPad, .maskSecondaryFn, .maskHelp]))
        }
        switch code {
        case VirtualKey.upArrow, VirtualKey.downArrow, VirtualKey.leftArrow, VirtualKey.rightArrow:
            // Native arrow events carry both flags even when Fn is not held.
            // Mission Control and Spaces require them for shortcut matching.
            // Apply them only to this event so they cannot become held modifiers.
            eventFlags.formUnion([.maskSecondaryFn, .maskNumericPad])
        default: break
        }
        event.flags = eventFlags
        postKeyboardEvent(event)
    }

    private func postKeyboardEvent(_ event: CGEvent) {
        event.setIntegerValueField(.eventSourceUserData, value: Self.keyboardEventMarker)
        postEvent(event)
    }

    private func mouse(_ button: CGMouseButton, pressed: Bool) {
        let count = heldMouseButtons[button.rawValue, default: 0]
        if pressed {
            heldMouseButtons[button.rawValue] = count + 1
            guard count == 0 else { return }
        } else {
            guard count > 0 else { return }
            if count == 1 { heldMouseButtons.removeValue(forKey: button.rawValue) }
            else { heldMouseButtons[button.rawValue] = count - 1; return }
        }
        let type: CGEventType
        switch (button, pressed) {
        case (.left, true): type = .leftMouseDown
        case (.left, false): type = .leftMouseUp
        case (.right, true): type = .rightMouseDown
        case (.right, false): type = .rightMouseUp
        default: return
        }
        if let event = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: cursorLocation(), mouseButton: button) {
            event.flags = heldModifiers
            event.setIntegerValueField(.mouseEventClickState, value: 1)
            postEvent(event)
        }
    }

    private func move(_ x: CGFloat, _ y: CGFloat, pressed: Bool) {
        guard pressed else { return }
        let current = cursorLocation()
        movePointer(CGPoint(x: current.x + x, y: current.y + y))
    }

    func moveCursor(dx: CGFloat, dy: CGFloat, nativeDragButton: CGMouseButton? = nil) {
        let current = cursorLocation()
        let location = CGPoint(x: current.x + dx, y: current.y + dy)
        let type: CGEventType
        let button: CGMouseButton
        let native = heldMouseButtons.isEmpty ? nativeDragButton : nil
        if heldMouseButtons[CGMouseButton.left.rawValue] != nil || native == .left {
            (type, button) = (.leftMouseDragged, .left)
        } else if heldMouseButtons[CGMouseButton.right.rawValue] != nil || native == .right {
            (type, button) = (.rightMouseDragged, .right)
        } else {
            (type, button) = (.mouseMoved, .left)
        }
        if let event = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: location, mouseButton: button) {
            event.flags = heldModifiers
            postEvent(event)
        }
    }

    private func scroll(_ value: Int32, pressed: Bool) {
        guard pressed, let event = CGEvent(scrollWheelEvent2Source: nil, units: .line, wheelCount: 1, wheel1: value, wheel2: 0, wheel3: 0) else { return }
        postEvent(event)
    }

    private func shortcutEvent(_ shortcut: RecordedShortcut) {
        let shortcut: RecordedShortcut = if CGEventFlags(rawValue: shortcut.modifiers).contains(.maskSecondaryFn),
            shortcut.modifierKeyCodes == nil, let navigationKey = VirtualKey.fnNavigation[shortcut.keyCode] {
            // Physical Fn translates these keys before AppKit receives an event.
            RecordedShortcut(keyCode: navigationKey, modifiers: shortcut.modifiers, label: shortcut.label)
        } else {
            shortcut
        }
        if let usesFunctionSource = keyUsesFunctionSource[shortcut.keyCode],
           !Self.modifierKeyCodes.contains(shortcut.keyCode) {
            // A one-shot action still needs a down when its key is already
            // held. Do not send an up or acquire persistent modifiers: the
            // existing owners retain the key and its original event source.
            key(shortcut.keyCode, flags: CGEventFlags(rawValue: shortcut.modifiers), pressed: true,
                source: usesFunctionSource ? functionKeySource : nil)
            return
        }
        sendShortcut(shortcut, pressed: true)
        sendShortcut(shortcut, pressed: false)
    }

    /// Voice holds need independent key edges; ordinary recorded macros still
    /// tap by calling both edges together above.
    func sendShortcut(_ shortcut: RecordedShortcut, pressed: Bool, postRelease: Bool = true) {
        if let codes = shortcut.modifierKeyCodes {
            guard let choice = VoiceShortcutChoice.matching(shortcut, mode: .tap) else { return }
            let usesFunction = codes.contains(VirtualKey.function)
            if usesFunction && functionKeySource == nil { return }
            var flags = CGEventFlags()
            let keys = choice.keys.map { key -> (VoiceShortcutKey, CGEventFlags) in
                flags.formUnion(key.flags)
                return (key, flags)
            }
            for (key, flags) in pressed ? keys : Array(keys.reversed()) {
                heldKey(key.keyCode, flags: flags, pressed: pressed, source: usesFunction ? functionKeySource : nil,
                        postRelease: postRelease)
            }
            return
        }
        let isFunction = shortcut.keyCode == VirtualKey.function
        let usesFunction = isFunction || CGEventFlags(rawValue: shortcut.modifiers).contains(.maskSecondaryFn)
        if usesFunction {
            guard let functionKeySource else { return }
            let downFlags = isFunction ? CGEventFlags(rawValue: shortcut.modifiers).union(.maskSecondaryFn) : CGEventFlags(rawValue: shortcut.modifiers)
            heldKey(shortcut.keyCode, flags: downFlags, pressed: pressed, source: functionKeySource, postRelease: postRelease)
        } else {
            heldKey(shortcut.keyCode, flags: CGEventFlags(rawValue: shortcut.modifiers), pressed: pressed, postRelease: postRelease)
        }
    }

    private func heldKey(_ code: CGKeyCode, flags: CGEventFlags, pressed: Bool,
                         source: CGEventSource? = nil, postRelease: Bool = true) {
        let flags = flags.union(VirtualKey.modifierDeviceFlags[code] ?? [])
        let identity = HeldKey(keyCode: code, flags: flags.rawValue, usesFunctionSource: source != nil)
        if pressed {
            let count = heldKeys[identity, default: 0]
            let wasHeld = heldKeys.keys.contains { $0.keyCode == code }
            heldKeys[identity] = count + 1
            if wasHeld {
                // Sharing a modifier or the exact same held mapping must not
                // retrigger it. A different nonmodifier chord has its own down,
                // while all owners still share the final up.
                if count == 0, !Self.modifierKeyCodes.contains(code) {
                    key(code, flags: flags, pressed: true,
                        source: keyUsesFunctionSource[code] == true ? functionKeySource : nil)
                }
                return
            }
            keyUsesFunctionSource[code] = source != nil
            key(code, flags: flags, pressed: true, source: source)
        } else {
            guard let count = heldKeys[identity], count > 0 else { return }
            if count == 1 { heldKeys.removeValue(forKey: identity) }
            else { heldKeys[identity] = count - 1; return }
            guard !heldKeys.keys.contains(where: { $0.keyCode == code }) else { return }
            let usesFunctionSource = keyUsesFunctionSource.removeValue(forKey: code) ?? false
            guard postRelease else { return }
            key(code, flags: [], pressed: false, source: usesFunctionSource ? functionKeySource : nil)
        }
    }
}
