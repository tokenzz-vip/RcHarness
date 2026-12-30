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
        let showingAbout = aboutPanel?.isVisible == true
        aboutPanel?.close()
        aboutPanel = nil
        if showingAbout { showAbout() }
        let main = NSMenu()
        let name = AppInfo.displayName
        let app = main.addSubmenu(name)
        app.addItem(withTitle: tr("关于\(name)", "About \(name)"), action: #selector(showAbout), keyEquivalent: "").target = self
        app.addItem(withTitle: tr("检查更新…", "Check for Updates…"), action: #selector(checkForUpdates), keyEquivalent: "").target = self
        app.addItem(.separator())
        app.addItem(withTitle: tr("设置…", "Settings…"), action: #selector(showSettings), keyEquivalent: ",").target = self
        app.addItem(.separator())
        let services = app.addSubmenu(tr("服务", "Services"))
        app.addItem(.separator())
        app.addItem(withTitle: tr("隐藏\(name)", "Hide \(name)"), action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        app.addItem(withTitle: tr("隐藏其他", "Hide Others"), action: #selector(NSApplication.hideOtherApplications(_:)), keyEquivalent: "h")
            .keyEquivalentModifierMask = [.command, .option]
        app.addItem(withTitle: tr("全部显示", "Show All"), action: #selector(NSApplication.unhideAllApplications(_:)), keyEquivalent: "")
        app.addItem(.separator())
        app.addItem(withTitle: tr("退出\(name)", "Quit \(name)"), action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")

        // Leave these targets nil so AppKit dispatches to the focused editor or window.
        let edit = main.addSubmenu(tr("编辑", "Edit"))
        edit.addItem(withTitle: tr("撤销", "Undo"), action: Selector(("undo:")), keyEquivalent: "z")
        edit.addItem(withTitle: tr("重做", "Redo"), action: Selector(("redo:")), keyEquivalent: "z")
            .keyEquivalentModifierMask = [.command, .shift]
        edit.addItem(.separator())
        edit.addItem(withTitle: tr("剪切", "Cut"), action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        edit.addItem(withTitle: tr("拷贝", "Copy"), action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.addItem(withTitle: tr("粘贴", "Paste"), action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: tr("全选", "Select All"), action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")

        let window = main.addSubmenu(tr("窗口", "Window"))
        window.addItem(withTitle: tr("关闭窗口", "Close Window"), action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        window.addItem(withTitle: tr("最小化", "Minimize"), action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        window.addItem(withTitle: tr("缩放", "Zoom"), action: #selector(NSWindow.performZoom(_:)), keyEquivalent: "")
        window.addItem(.separator())
        window.addItem(withTitle: tr("打开主面板", "Open Dashboard"), action: #selector(showDashboard), keyEquivalent: "o").target = self
        window.addItem(withTitle: tr("全部移到前面", "Bring All to Front"), action: #selector(NSApplication.arrangeInFront(_:)), keyEquivalent: "")

        let help = main.addSubmenu(tr("帮助", "Help"))
        addSetupItem(to: help)
        help.addItem(withTitle: tr("提交反馈…", "Send Feedback…"), action: #selector(showFeedback), keyEquivalent: "").target = self
        help.addItem(.separator())
        addProjectLinks(to: help)

        NSApp.mainMenu = main
        NSApp.servicesMenu = services
        NSApp.windowsMenu = window
        NSApp.helpMenu = help
    }

    func addSetupItem(to menu: NSMenu) {
        menu.addItem(withTitle: tr("设置向导", "Setup Assistant"), action: #selector(showSetup), keyEquivalent: "").target = self
    }

    func addProjectLinks(to menu: NSMenu) {
        for (title, url) in [("GitHub", AppInfo.repository), (tr("官网", "Website"), AppInfo.website)] {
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
    private var aboutPanel: NSPanel?

    private func makeAboutPanel() -> NSPanel {
        let icon = NSImageView(image: NSApp.applicationIconImage)
        icon.imageScaling = .scaleProportionallyUpOrDown
        icon.widthAnchor.constraint(equalToConstant: 64).isActive = true
        icon.heightAnchor.constraint(equalToConstant: 64).isActive = true

        let name = NSTextField(labelWithString: AppInfo.displayName)
        name.font = .systemFont(ofSize: 16, weight: .semibold)
        let slogan = NSTextField(labelWithString: AppInfo.slogan)
        slogan.font = .systemFont(ofSize: 13)
        let version = NSTextField(labelWithString: tr("版本 \(AppInfo.version) (\(AppInfo.build))", "Version \(AppInfo.version) (\(AppInfo.build))"))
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
        panel.title = tr("关于\(AppInfo.displayName)", "About \(AppInfo.displayName)")
        panel.titleVisibility = .hidden
        panel.titlebarAppearsTransparent = true
        panel.isReleasedWhenClosed = false
        panel.hidesOnDeactivate = false
        panel.contentView = content
        panel.center()
        return panel
    }

    @objc private func showAbout() {
        if aboutPanel == nil { aboutPanel = makeAboutPanel() }
        aboutPanel?.makeKeyAndOrderFront(nil)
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
