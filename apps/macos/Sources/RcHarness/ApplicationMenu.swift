import AppKit

/// The SwiftPM entry point starts AppKit without a main-menu nib.
@MainActor
final class ApplicationMenu: NSObject, NSMenuItemValidation {
    private let model: RemoteDashboardModel
    private let showWindow: () -> Void

    init(model: RemoteDashboardModel, showWindow: @escaping () -> Void) {
        self.model = model
        self.showWindow = showWindow
    }

    func install() {
        let main = NSMenu()
        let name = AppInfo.displayName
        let app = main.addSubmenu(name)
        app.addItem(withTitle: "关于\(name)", action: #selector(showAbout), keyEquivalent: "").target = self
        app.addItem(withTitle: "检查更新…", action: #selector(checkForUpdates), keyEquivalent: "").target = self
        app.addItem(.separator())
        app.addItem(withTitle: "设置…", action: #selector(showSettings), keyEquivalent: ",").target = self
        app.addItem(.separator())
        let services = app.addSubmenu("服务")
        app.addItem(.separator())
        app.addItem(withTitle: "隐藏\(name)", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        app.addItem(withTitle: "隐藏其他", action: #selector(NSApplication.hideOtherApplications(_:)), keyEquivalent: "h")
            .keyEquivalentModifierMask = [.command, .option]
        app.addItem(withTitle: "全部显示", action: #selector(NSApplication.unhideAllApplications(_:)), keyEquivalent: "")
        app.addItem(.separator())
        app.addItem(withTitle: "退出\(name)", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")

        // Leave these targets nil so AppKit dispatches to the focused editor or window.
        let edit = main.addSubmenu("编辑")
        edit.addItem(withTitle: "撤销", action: Selector(("undo:")), keyEquivalent: "z")
        edit.addItem(withTitle: "重做", action: Selector(("redo:")), keyEquivalent: "z")
            .keyEquivalentModifierMask = [.command, .shift]
        edit.addItem(.separator())
        edit.addItem(withTitle: "剪切", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        edit.addItem(withTitle: "拷贝", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.addItem(withTitle: "粘贴", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "全选", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")

        let window = main.addSubmenu("窗口")
        window.addItem(withTitle: "关闭窗口", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        window.addItem(withTitle: "最小化", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        window.addItem(withTitle: "缩放", action: #selector(NSWindow.performZoom(_:)), keyEquivalent: "")
        window.addItem(.separator())
        window.addItem(withTitle: "打开主面板", action: #selector(showDashboard), keyEquivalent: "o").target = self
        window.addItem(withTitle: "全部移到前面", action: #selector(NSApplication.arrangeInFront(_:)), keyEquivalent: "")

        let help = main.addSubmenu("帮助")
        addSetupItem(to: help)
        help.addItem(withTitle: "提交反馈…", action: #selector(showFeedback), keyEquivalent: "").target = self
        help.addItem(.separator())
        addProjectLinks(to: help)

        NSApp.mainMenu = main
        NSApp.servicesMenu = services
        NSApp.windowsMenu = window
        NSApp.helpMenu = help
    }

    func addSetupItem(to menu: NSMenu) {
        menu.addItem(withTitle: "设置向导", action: #selector(showSetup), keyEquivalent: "").target = self
    }

    func addProjectLinks(to menu: NSMenu) {
        for (title, url) in [("GitHub", AppInfo.repository), ("官网", AppInfo.website)] {
            let item = menu.addItem(withTitle: title, action: #selector(openProjectLink(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = url
        }
    }

    private var canNavigate: Bool {
        !model.editorVisible && !model.feedbackVisible && !model.setup.isPresented
            && !model.hasPendingMacroEdit && model.pendingDeletion == nil && model.pendingConfigurationImport == nil
            && NSApp.modalWindow == nil && !NSApp.windows.contains {
                $0.windowController is DashboardWindowController && $0.attachedSheet != nil
            }
    }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(checkForUpdates): return model.updates.canCheckForUpdates
        case #selector(showSettings), #selector(showFeedback), #selector(showSetup): return canNavigate
        default: return true
        }
    }

    // The standard About panel has no subtitle between the name and version.
    private lazy var aboutPanel: NSPanel = {
        let icon = NSImageView(image: NSApp.applicationIconImage)
        icon.imageScaling = .scaleProportionallyUpOrDown
        icon.widthAnchor.constraint(equalToConstant: 64).isActive = true
        icon.heightAnchor.constraint(equalToConstant: 64).isActive = true

        let name = NSTextField(labelWithString: AppInfo.chineseName)
        name.font = .systemFont(ofSize: 16, weight: .semibold)
        let slogan = NSTextField(labelWithString: AppInfo.slogan)
        slogan.font = .systemFont(ofSize: 13)
        let version = NSTextField(labelWithString: "版本 \(AppInfo.version) (\(AppInfo.build))")
        version.font = .systemFont(ofSize: 11)
        version.textColor = .secondaryLabelColor
        version.isSelectable = true

        let content = NSStackView(views: [icon, name, slogan, version])
        content.orientation = .vertical
        content.alignment = .centerX
        content.spacing = 6
        content.setCustomSpacing(12, after: slogan)
        content.edgeInsets = NSEdgeInsets(top: 34, left: 24, bottom: 20, right: 24)
        content.widthAnchor.constraint(greaterThanOrEqualToConstant: 284).isActive = true

        let panel = NSPanel(contentRect: NSRect(origin: .zero, size: content.fittingSize),
                            styleMask: [.titled, .closable, .fullSizeContentView], backing: .buffered, defer: false)
        panel.title = "关于\(AppInfo.displayName)"
        panel.titleVisibility = .hidden
        panel.titlebarAppearsTransparent = true
        panel.isReleasedWhenClosed = false
        panel.hidesOnDeactivate = false
        panel.contentView = content
        panel.center()
        return panel
    }()

    @objc private func showAbout() {
        aboutPanel.makeKeyAndOrderFront(nil)
    }

    @objc private func checkForUpdates() { model.updates.checkForUpdates() }

    @objc private func showDashboard() { showWindow() }

    @objc private func showSettings() {
        guard canNavigate else { return }
        model.page = .about
        showWindow()
    }

    @objc private func showSetup() {
        guard canNavigate else { return }
        model.setup.present()
        showWindow()
    }

    @objc private func showFeedback() {
        guard canNavigate else { return }
        showWindow()
        model.feedbackVisible = true
    }

    @objc private func openProjectLink(_ item: NSMenuItem) {
        guard let url = item.representedObject as? URL else { return }
        NSWorkspace.shared.open(url)
    }
}

private extension NSMenu {
    func addSubmenu(_ title: String) -> NSMenu {
        let submenu = NSMenu(title: title)
        addItem(withTitle: title, action: nil, keyEquivalent: "").submenu = submenu
        return submenu
    }
}
