import AppKit
import XCTest
@testable import RcHarness

@MainActor
final class ApplicationMenuTests: XCTestCase {
    private func withMenu(_ test: (NSMenu, RemoteDashboardModel, () -> Int) throws -> Void) throws {
        let app = NSApplication.shared
        let previous = (app.mainMenu, app.servicesMenu, app.windowsMenu, app.helpMenu)
        let suite = "RcHarness.ApplicationMenuTests." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer {
            (app.mainMenu, app.servicesMenu, app.windowsMenu, app.helpMenu) = previous
            defaults.removePersistentDomain(forName: suite)
        }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        var presentations = 0
        let menu = ApplicationMenu(model: model) { presentations += 1 }
        menu.install()
        try withExtendedLifetime(menu) {
            try test(XCTUnwrap(app.mainMenu), model, { presentations })
        }
    }

    func testNativeMenusAndShortcuts() throws {
        try withMenu { main, _, _ in
            let app = try XCTUnwrap(main.items.first?.submenu)
            XCTAssertNotNil(app.item(withTitle: "关于\(AppInfo.displayName)")?.target)
            XCTAssertEqual(app.item(withTitle: "设置…")?.keyEquivalent, ",")
            XCTAssertEqual(app.item(withTitle: "隐藏\(AppInfo.displayName)")?.keyEquivalent, "h")
            XCTAssertEqual(app.item(withTitle: "隐藏其他")?.keyEquivalentModifierMask, [.command, .option])
            XCTAssertEqual(app.item(withTitle: "退出\(AppInfo.displayName)")?.action, #selector(NSApplication.terminate(_:)))
            XCTAssertEqual(app.item(withTitle: "退出\(AppInfo.displayName)")?.keyEquivalent, "q")
            XCTAssertTrue(try XCTUnwrap(app.item(withTitle: "服务")?.submenu) === NSApp.servicesMenu)
            XCTAssertTrue(try XCTUnwrap(main.item(withTitle: "窗口")?.submenu) === NSApp.windowsMenu)
            XCTAssertTrue(try XCTUnwrap(main.item(withTitle: "帮助")?.submenu) === NSApp.helpMenu)

            let edit = try XCTUnwrap(main.item(withTitle: "编辑")?.submenu)
            let copy = try XCTUnwrap(edit.item(withTitle: "拷贝"))
            XCTAssertNil(copy.target)
            XCTAssertEqual(copy.action, #selector(NSText.copy(_:)))
            XCTAssertEqual(copy.keyEquivalent, "c")
            let close = try XCTUnwrap(NSApp.windowsMenu?.item(withTitle: "关闭窗口"))
            XCTAssertNil(close.target)
            XCTAssertEqual(close.action, #selector(NSWindow.performClose(_:)))
            XCTAssertEqual(close.keyEquivalent, "w")
        }
    }

    func testAboutPanelShowsBrandAboveSelectableVersionAndReopens() throws {
        try withMenu { main, _, _ in
            let menu = try XCTUnwrap(main.items.first?.submenu)
            let title = "关于\(AppInfo.displayName)"
            let item = try XCTUnwrap(menu.item(withTitle: title))
            menu.performActionForItem(at: menu.index(of: item))
            let panel = try XCTUnwrap(NSApp.windows.first { $0.title == title } as? NSPanel)
            defer { panel.close() }
            let content = try XCTUnwrap(panel.contentView as? NSStackView)
            content.layoutSubtreeIfNeeded()
            let labels = content.arrangedSubviews.compactMap { $0 as? NSTextField }
            XCTAssertEqual(labels.map(\.stringValue), [
                "逍遥控", "小小遥控器，大大生产力", "版本 \(AppInfo.version) (\(AppInfo.build))"
            ])
            XCTAssertTrue(try XCTUnwrap(labels.last).isSelectable)
            for label in labels {
                XCTAssertEqual(label.frame.midX, content.bounds.midX, accuracy: 1)
                XCTAssertGreaterThanOrEqual(label.frame.width + 1, label.fittingSize.width)
            }
            panel.close()
            menu.performActionForItem(at: menu.index(of: item))
            XCTAssertTrue(panel.isVisible)
        }
    }

    func testNavigationKeepsEditsAndSetupIntact() throws {
        try withMenu { main, model, presentations in
            let app = try XCTUnwrap(main.items.first?.submenu)
            let settings = try XCTUnwrap(app.item(withTitle: "设置…"))
            let help = try XCTUnwrap(NSApp.helpMenu)
            let feedback = try XCTUnwrap(help.item(withTitle: "提交反馈…"))
            let setup = try XCTUnwrap(help.item(withTitle: "设置向导"))
            model.editorVisible = true
            app.update()
            help.update()
            XCTAssertFalse(settings.isEnabled)
            XCTAssertFalse(feedback.isEnabled)
            XCTAssertFalse(setup.isEnabled)
            model.editorVisible = false

            model.hasPendingMacroEdit = true
            app.update()
            XCTAssertFalse(settings.isEnabled)
            model.hasPendingMacroEdit = false
            let target = DeletionTarget.macro(try XCTUnwrap(model.macros.first).id)
            model.pendingDeletion = PendingDeletion(target: target, name: "测试", impact: model.deletionImpact(for: target))
            app.update()
            XCTAssertFalse(settings.isEnabled)
            model.cancelDeletion()

            help.update()
            help.performActionForItem(at: help.index(of: feedback))
            XCTAssertTrue(model.feedbackVisible)
            XCTAssertEqual(model.page, .mapping)
            app.update()
            XCTAssertFalse(settings.isEnabled)
            model.feedbackVisible = false
            help.update()
            help.performActionForItem(at: help.index(of: setup))
            XCTAssertTrue(model.setup.isPresented)
            app.update()
            XCTAssertFalse(settings.isEnabled)
            model.setup.pause()

            app.update()
            XCTAssertTrue(settings.isEnabled)
            app.performActionForItem(at: app.index(of: settings))
            XCTAssertEqual(model.page, .about)
            XCTAssertEqual(presentations(), 3)
        }
    }

    func testUpdateItemTracksExistingUpdater() throws {
        try withMenu { main, model, _ in
            let app = try XCTUnwrap(main.items.first?.submenu)
            let check = try XCTUnwrap(app.item(withTitle: "检查更新…"))
            app.update()
            XCTAssertFalse(check.isEnabled)
            let driver = UpdateDriverStub()
            model.updates.start(driver: driver)
            app.update()
            XCTAssertTrue(check.isEnabled)
            app.performActionForItem(at: app.index(of: check))
            XCTAssertEqual(driver.checks, 1)
            app.update()
            XCTAssertFalse(check.isEnabled)
        }
    }
}
