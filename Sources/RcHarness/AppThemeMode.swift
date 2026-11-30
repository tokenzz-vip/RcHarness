import AppKit
import SwiftUI

enum AppThemeMode: String, CaseIterable, Identifiable {
    case system, light, dark

    var id: String { rawValue }

    var title: String {
        switch self {
        case .system: "跟随系统"
        case .light: "浅色"
        case .dark: "深色"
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
    case graphite, cobalt, iris, plum, teal, raspberry, caramel, electricPurple, safari

    var id: String { rawValue }

    var title: String {
        switch self {
        case .graphite: "经典灰"
        case .cobalt: "钴蓝"
        case .iris: "鸢尾紫"
        case .plum: "梅子紫"
        case .teal: "湖蓝绿"
        case .raspberry: "覆盆子红"
        case .caramel: "焦糖橙"
        case .electricPurple: "电光紫"
        case .safari: "指南针蓝"
        }
    }

    private var colors: (light: UInt32, dark: UInt32) {
        switch self {
        case .graphite: (0x4D4D4D, 0xD0D0D0)
        case .cobalt: (0x1A65D3, 0xADD1FF)
        case .iris: (0x6D28D9, 0xBBADFF)
        case .plum: (0x9333EA, 0xCC8EFF)
        case .teal: (0x0A8FA8, 0x65E2D0)
        case .raspberry: (0xBF1B60, 0xFFADD4)
        case .caramel: (0xD47A07, 0xF5B82E)
        case .electricPurple: (0x5B2EDA, 0xBC90FD)
        case .safari: (0x0C9FE0, 0x82CBFC)
        }
    }

    var actionTint: Color { Color(nsColor: Self.rgb(colors.light)) }

    var tint: Color { Color(nsColor: selectionInk) }
    var selectionBackground: Color { Color(nsColor: selectionFill) }

    var selectionInk: NSColor {
        let values = colors
        return Self.adaptiveColor(light: values.light, dark: values.dark)
    }

    var selectionFill: NSColor {
        let values: (light: UInt32, dark: UInt32) = switch self {
        case .graphite: (0xE7E7E7, 0x3A3A3A)
        case .cobalt: (0xDCECFF, 0x1B3659)
        case .iris: (0xEEEAFF, 0x2A1D5E)
        case .plum: (0xF4E8FF, 0x361850)
        case .teal: (0xCCFAF0, 0x0F4440)
        case .raspberry: (0xFFE8F3, 0x451540)
        case .caramel: (0xFEF2C0, 0x3D1A05)
        case .electricPurple: (0xECE8FF, 0x28186A)
        case .safari: (0xDDF1FF, 0x0A2C47)
        }
        return Self.adaptiveColor(light: values.light, dark: values.dark)
    }

    var sidebarBackground: Color? {
        switch self {
        case .graphite: Color(nsColor: Self.adaptiveColor(light: 0xF3F3F3, dark: 0x242424))
        case .safari: Color(nsColor: Self.adaptiveColor(light: 0xF5F7FA, dark: 0x222A34))
        default: nil
        }
    }

    private static func adaptiveColor(light: UInt32, dark: UInt32) -> NSColor {
        NSColor(name: nil) { appearance in
            let hex = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? dark : light
            return rgb(hex)
        }
    }

    private static func rgb(_ hex: UInt32) -> NSColor {
        NSColor(srgbRed: CGFloat((hex >> 16) & 255) / 255,
                green: CGFloat((hex >> 8) & 255) / 255,
                blue: CGFloat(hex & 255) / 255, alpha: 1)
    }
}
