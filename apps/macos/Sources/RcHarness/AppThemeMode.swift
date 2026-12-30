import AppKit
import SwiftUI

enum AppThemeMode: String, CaseIterable, Identifiable {
    case system, light, dark

    var id: String { rawValue }

    var title: String {
        switch self {
        case .system: tr("跟随系统", "System")
        case .light: tr("浅色", "Light")
        case .dark: tr("深色", "Dark")
        }
    }

    @MainActor
    var appearance: NSAppearance? {
        switch self {
        case .system: nil
        case .light: NSAppearance(named: .aqua)
        case .dark: NSAppearance(named: .darkAqua)
        }
    }
}

enum AppColorMode: String, CaseIterable, Identifiable {
    case graphite, cobalt, teal, iris

    var id: String { rawValue }

    var title: String {
        switch self {
        case .graphite: tr("经典灰", "Graphite")
        case .cobalt: tr("钴蓝", "Cobalt")
        case .teal: tr("湖蓝绿", "Teal")
        case .iris: tr("鸢尾紫", "Iris")
        }
    }

    // Resolve old preferences without writing them back until the user makes a choice.
    static func resolve(_ value: String?) -> Self {
        switch value {
        case "safari": .cobalt
        case "plum", "electricPurple", "raspberry": .iris
        default: value.flatMap(Self.init(rawValue:)) ?? .graphite
        }
    }

    // Light ink in dark mode needs a separate, deeper fill under white labels.
    private struct Palette {
        let ink: NSColor
        let selection: NSColor
        let action: NSColor
        let sidebar: NSColor

        static let graphite = Self(
            ink: .settingsColor(light: 0x363636, dark: 0xEEEEEE),
            selection: .settingsColor(light: 0xDBDBDB, dark: 0x414141),
            action: .settingsColor(light: 0x505050, dark: 0x737373),
            sidebar: .settingsColor(light: 0xEFEFEF, dark: 0x212121)
        )
        static let cobalt = Self(
            ink: .settingsColor(light: 0x174FA6, dark: 0x9CC6FF),
            selection: .settingsColor(light: 0xD8E7FC, dark: 0x243E60),
            action: .settingsColor(light: 0x1D60C5, dark: 0x266ED8),
            sidebar: .settingsColor(light: 0xEDF1F7, dark: 0x1F232B)
        )
        static let teal = Self(
            ink: .settingsColor(light: 0x075E59, dark: 0x82DCD0),
            selection: .settingsColor(light: 0xCEEAE5, dark: 0x1D4441),
            action: .settingsColor(light: 0x08756E, dark: 0x0B8076),
            sidebar: .settingsColor(light: 0xECF2F1, dark: 0x1C2525)
        )
        static let iris = Self(
            ink: .settingsColor(light: 0x583B9E, dark: 0xCAB5FF),
            selection: .settingsColor(light: 0xE7DFF9, dark: 0x403458),
            action: .settingsColor(light: 0x6C4BC0, dark: 0x795BCE),
            sidebar: .settingsColor(light: 0xF1EFF6, dark: 0x24212A)
        )
    }

    private var palette: Palette {
        switch self {
        case .graphite: .graphite
        case .cobalt: .cobalt
        case .teal: .teal
        case .iris: .iris
        }
    }

    var actionTint: Color { Color(nsColor: palette.action) }
    var tint: Color { Color(nsColor: selectionInk) }
    var selectionBackground: Color { Color(nsColor: selectionFill) }
    var sidebarBackground: Color { Color(nsColor: palette.sidebar) }
    var selectionInk: NSColor { palette.ink }
    var selectionFill: NSColor { palette.selection }
}

extension NSColor {
    static func settingsColor(light: UInt32, dark: UInt32) -> NSColor {
        NSColor(name: nil) { appearance in
            let hex = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? dark : light
            return NSColor(srgbRed: CGFloat((hex >> 16) & 255) / 255,
                           green: CGFloat((hex >> 8) & 255) / 255,
                           blue: CGFloat(hex & 255) / 255, alpha: 1)
        }
    }
}

extension EnvironmentValues {
    @Entry var appColorMode: AppColorMode = .graphite
}

extension View {
    func settingsColors(_ mode: AppColorMode) -> some View {
        environment(\.appColorMode, mode)
            .accentColor(mode.tint)
            .tint(mode.actionTint)
    }
}
