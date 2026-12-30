import Foundation

/// Each occurrence owns its lifetime; equal text never shares a dismissal timer.
struct ActionNotice: Identifiable, Equatable {
    enum Level: Equatable {
        case success, information, warning, error

        var dismissalDelay: TimeInterval? {
            switch self {
            case .success: 3
            case .information: 5
            case .warning, .error: nil
            }
        }

        var title: String {
            switch self {
            case .success: tr("操作完成", "Done")
            case .information: tr("提示", "Notice")
            case .warning: tr("需要处理", "Action needed")
            case .error: tr("操作失败", "Action failed")
            }
        }

        var symbol: String {
            switch self {
            case .success: "checkmark.circle.fill"
            case .information: "info.circle.fill"
            case .warning: "exclamationmark.triangle.fill"
            case .error: "exclamationmark.circle.fill"
            }
        }
    }

    enum RecoveryAction: Equatable {
        case permissions, connection, siriMicrophone, configuration, macros, loginItems

        var title: String {
            switch self {
            case .permissions: tr("打开设置 → 权限", "Open permissions")
            case .connection: tr("检查接收设备与麦克风组件", "Check audio output and microphone")
            case .siriMicrophone: tr("查看 Siri Remote 麦克风授权", "Review Siri Remote mic access")
            case .configuration: tr("打开配置导入与导出", "Open configuration settings")
            case .macros: tr("检查组合动作", "Review macros")
            case .loginItems: tr("打开系统登录项设置", "Open Login Items")
            }
        }
    }

    enum Source: Equatable {
        case configurationImport, configurationExport, configurationRecovery, configurationDeletion
        case audioOutput, testTone, voiceConnection, voicePermissions, microphoneUpdate
    }

    struct NavigationRequest {
        let id = UUID()
        let action: RecoveryAction
    }

    let id = UUID()
    let level: Level
    let message: String
    let recoveryAction: RecoveryAction?
    let source: Source?
}
