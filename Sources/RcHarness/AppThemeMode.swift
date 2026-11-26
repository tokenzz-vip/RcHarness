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
    case cobalt, iris, plum, teal, raspberry, caramel, electricPurple, safari

    var id: String { rawValue }

    var title: String {
        switch self {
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
        case .cobalt: (0x2859CC, 0xAFC8FF)
        case .iris: (0x6044D4, 0xC9BFFF)
        case .plum: (0x7B389D, 0xE7B7F4)
        case .teal: (0x007680, 0x8DDFD9)
        case .raspberry: (0xAC285E, 0xF3AFCA)
        case .caramel: (0xA34A1F, 0xFFC2A0)
        case .electricPurple: (0x6D28D9, 0xD3B7FF)
        case .safari: (0x0066CC, 0x8DD1FF)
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
        case .iris: (0xF0ECFF, 0x302746)
        case .cobalt: (0xEDF4FF, 0x253655)
        case .plum: (0xFAEDFA, 0x3A2943)
        case .teal: (0xE5F6F5, 0x203C3F)
        case .raspberry: (0xFDECF3, 0x442738)
        case .caramel: (0xFFF1E7, 0x442F25)
        case .electricPurple: (0xF4EDFF, 0x34264B)
        case .safari: (0xEAF6FF, 0x17364D)
        }
        return Self.adaptiveColor(light: values.light, dark: values.dark)
    }

    var sidebarBackground: Color? {
        self == .safari ? Color(nsColor: Self.adaptiveColor(light: 0xF5F7FA, dark: 0x222A34)) : nil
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
