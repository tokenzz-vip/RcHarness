import AppKit
import ApplicationServices
import Foundation
import SwiftUI

extension Notification.Name {
    static let rcHarnessShowDashboard = Notification.Name("vip.tokenzz.rcharness.showDashboard")
}

@MainActor
final class RcHarnessApp: NSObject, NSApplicationDelegate, NSMenuItemValidation {
    struct TapVoiceRouter {
        private var g10PressUsesVoice: Bool?

        static func allowsCapture(for profile: RemoteProfile, sleeping: Bool, sessionInactive: Bool) -> Bool {
            profile.adapter != .g10sProBT || (!sleeping && !sessionInactive)
        }

        static func consumes(_ input: ControllerInput, pressed: Bool, switcherConsumed: Bool,
                             stopInputs: inout Set<ControllerInput>) -> Bool {
            // Cmd-Tab can take over a held stop key. Its release belongs to both.
            let stopping = pressed ? stopInputs.contains(input) : stopInputs.remove(input) != nil
            return stopping || switcherConsumed
        }

        mutating func routesToVoice(_ input: ControllerInput, pressed: Bool, profile: RemoteProfile,
                                    voiceMode: VoiceTriggerMode, applicationSwitcherPresented: Bool) -> Bool {
            guard profile.supportsBLEVoice, input == .options, voiceMode == .tap else { return false }
            guard profile.adapter == .g10sProBT else { return !applicationSwitcherPresented }
            // G10 starts on key-down. Even if Cmd-Tab closes before key-up,
            // the same handler must release the press it consumed.
            let usesVoice = g10PressUsesVoice ?? !applicationSwitcherPresented
            g10PressUsesVoice = pressed ? usesVoice : nil
            return usesVoice
        }
    }

    static func releaseVoiceKey(applicationSwitcher: ApplicationSwitcherController,
                               phrasePicker: PhrasePickerModel, harnessSwitcher: HarnessSwitcherModel,
                               stopRecording: () -> Void) {
        stopRecording()
        // Each panel saw the down edge even while hidden. A stale hold would
        // make the next panel consume the first voice press after dismissal.
        applicationSwitcher.handle(.options, pressed: false)
        phrasePicker.handle(.options, pressed: false)
        harnessSwitcher.handle(.options, pressed: false)
    }

    private var hid = XiaomiRemoteHIDManager()
    private var settingsDefaults: UserDefaults = .standard
    private let siriVoice = SiriRemoteVoiceController(transport: SiriSessionClient())
    private var sleeping = false
    private var sessionInactive = false
    private var siriSuspended: Bool { sleeping || sessionInactive }
    private var siriVoiceNoticeID: UUID?
    private lazy var voice = XiaomiRemoteVoice(defaults: settingsDefaults)
    private lazy var microphone = RemoteMicrophoneOutput(outputUID: { [weak self] in
        self?.dashboardModel?.outputUID ?? RemoteMicrophoneOutput.deviceUID
    })
    private lazy var sender = SystemEventSender(openApplication: { [weak self] url in
        if !NSWorkspace.shared.open(url), url.path == ButtonMapping.siriLauncher.applicationPath {
            self?.dashboardModel.postNotice(tr("无法打开 Siri，请检查 Mac 上的 Siri 设置。", "Couldn’t open Siri. Check your Mac’s Siri settings."), level: .error)
        }
    })
    private lazy var remoteMouse = RemoteMouseController(sender: sender, speed: { [weak self] in
        self?.dashboardModel.mouseSettings.speed ?? RemoteMouseSettings().speed
    }, nativeDragButton: { [weak self] in
        self?.hid.nativeDragButton
    }, tapAction: { [weak self] region in
        guard let model = self?.dashboardModel, model.mouseModeEnabled, model.pressedInputs.isEmpty else { return nil }
        return model.mouseSettings.tapAction(for: region)
    })
    private let harnessComposerFocus = HarnessComposerFocus()
    private var harnessFocusRequest = UUID()
    private var renderDefaultsSuite: String?
    private var mapping = RemoteMapping.defaults
    private let gestures = RemoteGestureController()
    private lazy var applicationSwitcher = ApplicationSwitcherController { [weak self] mapping, pressed in
        self?.sender.send(mapping, pressed: pressed)
    }
    private var heldVoiceInput: ControllerInput?
    private var voiceStopInputs: Set<ControllerInput> = []
    private lazy var harnessSwitcher = HarnessSwitcherController(
        harnesses: { [weak self] in self?.dashboardModel?.harnesses ?? [] },
        onSelection: { [weak self] _ in self?.foreground.refresh() },
        onError: { [weak self] message in self?.dashboardModel?.postNotice(message, level: .error) }
    )
    private lazy var phrasePicker = PhrasePickerController { [weak self] text in
        self?.sender.typeText(text)
    }
    private let shortcutOverview = ShortcutOverviewController()
    private lazy var foreground = ForegroundInputRouter(gestures: gestures) { [weak self] in
        guard let self, !self.sessionInactive, !self.sleeping,
              let app = NSWorkspace.shared.frontmostApplication, !app.isTerminated else { return nil }
        return HarnessRunningApplication(processID: app.processIdentifier,
                                         bundleIdentifier: app.bundleIdentifier, applicationPath: app.bundleURL?.path)
    } onChange: { [weak self] app in
        self?.applyForeground(app)
    }
    private lazy var voiceSession = RemoteVoiceSessionController(output: microphone,
        shouldRouteRemoteAudio: { [weak self] in self?.dashboardModel?.useRemoteMicrophone == true }) { [weak self] mapping, pressed in
            self?.sender.sendVoiceTrigger(mapping, pressed: pressed)
        }
    private var mode: ControllerOperationMode = .mapping
    private var inputPermissionsWereReady = false
    private var statusItem: NSStatusItem!
    private let regularStatusIcon = MenuBarIcon.make()
    private lazy var mouseModeStatusIcon = MenuBarIcon.makeMouseMode(appIcon: NSApp.applicationIconImage)
    private var statusMenu: NSMenu!
    private lazy var applicationMenu = ApplicationMenu(model: dashboardModel) { [weak self] in
        self?.showWindow()
    }
    private lazy var windowController: DashboardWindowController = {
        let controller = DashboardWindowController(model: dashboardModel)
        controller.onWindowClose = { [weak self] in
            // Closing the window leaves RcHarness running from the menu bar.
            self?.dashboardModel.siriService.cancelInstallation()
            self?.setDockVisibility(false)
        }
        return controller
    }()
    private var dashboardModel: RemoteDashboardModel!
    private var shouldShowWindowAfterLaunch = false
    private var remoteSelectionRevision = 0

    func applicationDidFinishLaunching(_ notification: Notification) {
        if CommandLine.arguments.contains("--render-settings") {
            let suite = "RcHarness.Render." + UUID().uuidString
            renderDefaultsSuite = suite
            settingsDefaults = UserDefaults(suiteName: suite)!
            if let flag = CommandLine.arguments.firstIndex(of: "--remote-profile"),
               CommandLine.arguments.count > flag + 1,
               let profile = RemoteProfiles.all.first(where: { $0.id == CommandLine.arguments[flag + 1] }) {
                settingsDefaults.set(profile.id, forKey: SettingsKeys.selectedRemoteProfileID)
            }
        }
        AppLanguage(preference: settingsDefaults.string(forKey: SettingsKeys.appLanguage)).apply()
        NSApp.setActivationPolicy(.regular)
        // The legacy per-device mapping only seeds the default profile on first launch.
        let initialMapping = RemoteMapping.legacy(profileID: RemoteProfiles.xiaomiRC003.id, defaults: settingsDefaults) ?? .defaults
        dashboardModel = RemoteDashboardModel(mapping: initialMapping, defaults: settingsDefaults)
        applicationMenu.install()
        configureStatusMenu()
        dashboardModel.startMonitoringSystemState()
        if renderDefaultsSuite != nil, dashboardModel.remoteProfile.adapter == .siriRemote,
           CommandLine.arguments.contains("--siri-dictation") {
            dashboardModel.voiceTarget = .dictation
        }
        microphone.setEnabled(dashboardModel.useRemoteMicrophone)
        NSApp.appearance = dashboardModel.themeMode.appearance
        dashboardModel.onLanguageChange = { [weak self] in
            guard let self else { return }
            self.applicationMenu.install()
            self.rebuildStatusMenu()
            self.windowController.window?.title = AppInfo.displayName
        }
        dashboardModel.onThemeModeChange = { NSApp.appearance = $0.appearance }
        hid = XiaomiRemoteHIDManager(profiles: [dashboardModel.remoteProfile])
        voice = XiaomiRemoteVoice(profile: dashboardModel.remoteProfile, defaults: settingsDefaults)
        voice.setVoiceMode(dashboardModel.voiceMode, allowTap: dashboardModel.voiceTapAvailable)
        voice.setRemoteAudioEnabled(dashboardModel.useRemoteMicrophone)
        hid.setVoiceMode(dashboardModel.voiceMode)
        hid.setVoiceTapAllowed(dashboardModel.voiceTapAvailable)
        configureInput()
        mapping = dashboardModel.runtimeMapping
        dashboardModel.onRemoteProfileChange = { [weak self] profile in
            self?.foreground.refresh()
            self?.switchRemote(to: profile)
        }
        siriVoice.onAttaching = { [weak self] in self?.dashboardModel.setSiriAttaching($0) }
        dashboardModel.siriService.onCheckSession = { [weak self] in
            guard let self else { return }
            self.siriVoice.restoreLive(for: self.dashboardModel.remoteProfile) { [weak self] in
                self?.resumePausedSiriIfNeeded()
            }
        }
        siriVoice.onPausedProfileChange = { [weak self] profile in
            guard let self else { return }
            self.dashboardModel.pausedSiriProfile = profile
            if profile == nil, !self.siriVoice.enabled {
                self.dashboardModel.siriService.waitForLiveRestore()
            }
        }
        dashboardModel.onEndPausedSiriLive = { [weak self] in
            self?.siriVoice.endPausedLive()
        }
        // Changing the execution profile never changes an open draft or a voice session.
        dashboardModel.onMappingChange = { [weak self] mapping in
            self?.mapping = mapping
        }
        dashboardModel.onHarnessesChange = { [weak self] in self?.harnessSwitcher.refresh() }
        dashboardModel.onInstallMicrophone = { [weak self] in self?.installMicrophone() }
        dashboardModel.onUninstallMicrophone = { [weak self] in self?.uninstallMicrophone() }
        dashboardModel.onRescan = { [weak self] in
            self?.remoteMouse.reset()
            self?.applicationSwitcher.reset()
            self?.harnessSwitcher.model.reset(reason: "rescan")
            self?.phrasePicker.model.reset()
            self?.hid.rescan()
            self?.voice.stop()
            self?.voice.start()
        }
        dashboardModel.onToggleMode = { [weak self] in self?.toggleMode() }
        dashboardModel.onSetMouseMode = { [weak self] in self?.setMouseMode($0) }
        dashboardModel.onAudioChange = { [weak self] in
            self?.heldVoiceInput = nil
            self?.cancelVoiceSession()
            self?.voice.cancelActiveStream()
            self?.warmUpG10IfReady()
        }
        dashboardModel.onSiriLiveEnable = { [weak self] in
            guard let self, !self.siriSuspended, let model = self.dashboardModel, model.canEnableSiriLive else { return }
            self.siriVoice.enableLive(for: model.remoteProfile)
        }
        dashboardModel.onSiriVoicePermissionLoss = { [weak self] in self?.cancelSiriCapture() }
        dashboardModel.onSiriMicrophoneDisable = { [weak self] in
            guard let self, self.siriVoice.authorizing || self.siriVoice.enabled else { return }
            self.dashboardModel.siriService.reset()
            self.siriVoice.disable(status: self.siriVoice.authorizing ? .cancelled : .disabled)
            self.dashboardModel.siriService.waitForLiveRestore()
        }
        dashboardModel.onVoiceTriggerChange = { [weak self] in
            self?.heldVoiceInput = nil
            self?.microphone.setEnabled(self?.dashboardModel?.useRemoteMicrophone == true)
            self?.cancelVoiceSession()
            self?.voice.cancelActiveStream()
            if let self {
                self.voice.setVoiceMode(self.dashboardModel.voiceMode, allowTap: self.dashboardModel.voiceTapAvailable)
                self.voice.setRemoteAudioEnabled(self.dashboardModel.useRemoteMicrophone)
                self.hid.setVoiceMode(self.dashboardModel.voiceMode)
                self.hid.setVoiceTapAllowed(self.dashboardModel.voiceTapAvailable)
                self.warmUpG10IfReady()
            }
        }
        dashboardModel.onGainChange = { [weak self] in self?.voice.gainDB = Float($0) }
        voice.gainDB = Float(dashboardModel.gain)
        microphone.onStateChange = { [weak self] state in
            self?.dashboardModel?.audioOutputState = state
            if state == .idle { self?.resumePausedSiriIfNeeded() }
            if case .failed = state {
                self?.heldVoiceInput = nil
                self?.cancelVoiceSession()
                self?.voice.cancelActiveStream()
            }
        }
        if renderDefaultsSuite == nil, dashboardModel.remoteProfile.adapter != .g10sProBT,
           RemoteMicrophoneOutput.installed,
           dashboardModel.microphoneGranted,
           dashboardModel.useRemoteMicrophone {
            // Build the Core Audio graph before the first voice press. The
            // loopback driver adds no intentional device latency, so this work
            // belongs in idle time rather than on the first audio packet.
            microphone.warmUp()
        }
        gestures.onOutput = { [weak self] mapping, pressed, input in
            self?.sendAction(mapping, pressed: pressed, input: input)
        }
        dashboardModel.setup.onRoutingChange = { [weak self] in
            guard let self else { return }
            self.dashboardModel.siriService.cancelInstallation()
            self.applicationSwitcher.reset()
            self.harnessSwitcher.model.reset(reason: "setup-navigation")
            self.phrasePicker.model.reset()
            self.shortcutOverview.dismiss()
            self.gestures.cancel()
            self.foreground.cancelMacros()
            self.heldVoiceInput = nil
            self.voiceStopInputs.removeAll()
            self.cancelVoiceSession()
            self.voice.cancelActiveStream()
            self.dashboardModel.stopTestTone()
            if self.dashboardModel.setup.isPresented {
                self.setMouseMode(false)
                self.setOperationMode(.mapping)
            }
            self.resumePausedSiriIfNeeded()
            self.warmUpG10IfReady()
        }
        DistributedNotificationCenter.default().addObserver(
            self, selector: #selector(showExistingWindow(_:)), name: .rcHarnessShowDashboard, object: String(getuid())
        )
        NSApp.setActivationPolicy(dashboardModel.showDockIcon ? .regular : .accessory)
        if renderSettingsIfRequested() { return }
        NotificationCenter.default.addObserver(self, selector: #selector(audioDevicesRefreshed),
                                               name: .rcHarnessAudioDevicesChanged, object: nil)
        dashboardModel.setup.startIfNeeded()
        dashboardModel.updates.start()
        let workspaceNotifications = NSWorkspace.shared.notificationCenter
        workspaceNotifications.addObserver(self, selector: #selector(suspendVoice), name: NSWorkspace.willSleepNotification, object: nil)
        workspaceNotifications.addObserver(self, selector: #selector(resumeVoice), name: NSWorkspace.didWakeNotification, object: nil)
        workspaceNotifications.addObserver(self, selector: #selector(userSessionResigned), name: NSWorkspace.sessionDidResignActiveNotification, object: nil)
        workspaceNotifications.addObserver(self, selector: #selector(userSessionBecameActive), name: NSWorkspace.sessionDidBecomeActiveNotification, object: nil)
        workspaceNotifications.addObserver(self, selector: #selector(foregroundApplicationChanged(_:)),
                                           name: NSWorkspace.didActivateApplicationNotification, object: nil)
        foreground.refresh()
        if dashboardModel.openAtLaunch || dashboardModel.setup.isPresented {
            // Finder/login-item launches can finish before AppKit has made the
            // process active. Defer the first presentation until the app is
            // active, then retry once from the next run-loop turn as a
            // fallback for launches that do not emit a separate activation
            // notification.
            shouldShowWindowAfterLaunch = true
            DispatchQueue.main.async { [weak self] in
                guard let self, self.shouldShowWindowAfterLaunch else { return }
                self.shouldShowWindowAfterLaunch = false
                self.showWindow()
            }
        }
        if SiriServiceRegistration.state == .enabled {
            dashboardModel.siriService.onCheckSession?()
        }
        hid.start()
        voice.start()
        AudioDiagnostics.log("[RcHarness] voice permissions input=\(CGPreflightListenEventAccess()) accessibility=\(AXIsProcessTrusted())")
        inputPermissionsWereReady = dashboardModel.inputGranted && dashboardModel.accessibilityGranted
        if !dashboardModel.inputGranted || !dashboardModel.accessibilityGranted {
            dashboardModel.showVoicePermissionNotice()
        } else if dashboardModel.shouldSynchronizeMicrophoneOnLaunch {
            dashboardModel.postNotice(RemoteMicrophoneInstallation.updateNotice, level: .warning,
                                      recoveryAction: .connection, source: .microphoneUpdate)
        }
        updateStatusItem()
        if dashboardModel.shouldSynchronizeMicrophoneOnLaunch {
            DispatchQueue.main.async { [weak self] in self?.installMicrophone(synchronizing: true) }
        }
    }

    private func switchRemote(to profile: RemoteProfile) {
        setMouseMode(false)
        shortcutOverview.dismiss()
        applicationSwitcher.reset()
        remoteSelectionRevision += 1
        let revision = remoteSelectionRevision
        hid.onConnectionChange = nil
        hid.onG10SourcesChange = nil
        hid.onProfileConnectionsChange = nil
        hid.accessoryBattery.onChange = nil
        dashboardModel.setConnectedRemoteProfiles([])
        hid.onButtonInput = nil
        hid.onButtonCancelled = nil
        hid.onSuppressionFailure = nil
        voice.onStatus = nil
        voice.onSamples = nil
        voice.onStreamEvent = nil
        voice.onVoiceButtonInput = nil
        voice.onCaptureFailure = nil
        voice.canStartCapture = nil
        harnessSwitcher.model.reset(reason: "remote-changed")
        phrasePicker.model.reset()
        gestures.cancel()
        foreground.cancelMacros()
        heldVoiceInput = nil
        voiceStopInputs.removeAll()
        clearSiriVoiceNotice()
        siriVoice.leaveProfile()
        hid.stop()
        voice.stop()
        voiceSession.cancel { [weak self] in
            guard let self, self.remoteSelectionRevision == revision else { return }
            self.hid = XiaomiRemoteHIDManager(profiles: [profile])
            self.microphone.setEnabled(self.dashboardModel.useRemoteMicrophone)
            self.voice = XiaomiRemoteVoice(profile: profile, defaults: self.settingsDefaults)
            self.voice.setVoiceMode(self.dashboardModel.voiceMode, allowTap: self.dashboardModel.voiceTapAvailable)
            self.voice.setRemoteAudioEnabled(self.dashboardModel.useRemoteMicrophone)
            self.hid.setVoiceMode(self.dashboardModel.voiceMode)
            self.hid.setVoiceTapAllowed(self.dashboardModel.voiceTapAvailable)
            self.voice.gainDB = Float(self.dashboardModel.gain)
            self.voice.enabled = self.mode == .mapping
            self.configureInput()
            self.hid.setOperationMode(self.mode)
            self.statusMenu.item(withTag: 101)?.title = "\(AppInfo.displayName) · \(profile.model)"
            if self.renderDefaultsSuite == nil {
                self.hid.start()
                if profile.supportsBLEVoice { self.voice.start() }
            }
            self.updateStatusItem()
        }
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        guard let model = dashboardModel, renderDefaultsSuite == nil else { return }
        foreground.refresh()
        if model.appLanguage == .system && AppLanguage.system.resolved() != AppLanguage.current {
            AppLanguage.system.apply()
            model.onLanguageChange?()
        }
        if shouldShowWindowAfterLaunch {
            shouldShowWindowAfterLaunch = false
            showWindow()
        }
        model.refreshPermissions()
        hid.accessoryBattery.refresh()
        let ready = model.inputGranted && model.accessibilityGranted
        if !inputPermissionsWereReady, ready {
            hid.rescan()
            model.postNotice(tr("按键权限已就绪", "Button permissions granted"), level: .success)
            AudioDiagnostics.log("[RcHarness] voice permissions restored; HID restarted")
        }
        inputPermissionsWereReady = ready
        if !siriSuspended, model.remoteProfile.adapter == .siriRemote {
            model.continueSiriInstallation()
        }
        resumePausedSiriIfNeeded()
        warmUpG10IfReady()
    }

    @objc private func audioDevicesRefreshed() {
        // The device list and the old idle player are invalidated by the same notification.
        DispatchQueue.main.async { [weak self] in self?.warmUpG10IfReady() }
    }

    private func warmUpG10IfReady() {
        guard renderDefaultsSuite == nil, !sleeping, !sessionInactive, mode == .mapping,
              let model = dashboardModel, model.remoteProfile.adapter == .g10sProBT,
              model.isConnected, model.voiceReady, model.useRemoteMicrophone, model.microphoneGranted,
              model.setup.allowsVoiceCapture, model.setupReadiness.audio, voiceSession.isIdle else { return }
        microphone.warmUp()
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if renderDefaultsSuite != nil { return .terminateNow }
        sessionInactive = true
        foreground.refresh()
        if dashboardModel.remoteProfile.adapter == .siriRemote {
            dashboardModel.siriService.cancel()
        }
        remoteMouse.reset()
        applicationSwitcher.reset()
        hid.stop()
        voice.stop()
        siriVoice.detachForTermination()
        voiceSession.cancel {
            DispatchQueue.main.async { sender.reply(toApplicationShouldTerminate: true) }
        }
        return .terminateLater
    }

    func applicationWillTerminate(_ notification: Notification) {
        applicationSwitcher.reset()
        harnessSwitcher.model.reset(reason: "termination")
        phrasePicker.model.reset()
        dashboardModel?.flushPendingWrites()
        DistributedNotificationCenter.default().removeObserver(self)
        NotificationCenter.default.removeObserver(self)
        NSWorkspace.shared.notificationCenter.removeObserver(self)
        gestures.cancel()
        foreground.cancelMacros()
        dashboardModel?.stopTestTone()
        dashboardModel?.setStreaming(false)
        heldVoiceInput = nil
        cancelVoiceSession()
        hid.stop()
        voice.stop()
        microphone.stop()
        if let renderDefaultsSuite { UserDefaults.standard.removePersistentDomain(forName: renderDefaultsSuite) }
    }

    @objc private func foregroundApplicationChanged(_ notification: Notification) {
        // The activating app in a queued notification can already have lost focus.
        foreground.refresh()
    }

    private func applyForeground(_ app: HarnessRunningApplication?) {
        if sleeping || sessionInactive { applicationSwitcher.cancel() }
        else { applicationSwitcher.confirm() }
        harnessSwitcher.model.dismiss(reason: "foreground-application-changed")
        phrasePicker.model.dismiss()
        remoteMouse.cancelTap()
        dashboardModel.matchApplication(app?.applicationPath, bundleIdentifier: app?.bundleIdentifier)
    }

    private func resumePausedSiriIfNeeded() {
        guard renderDefaultsSuite == nil, !siriSuspended, mode == .mapping,
              siriVoice.pausedProfile != nil, let model = dashboardModel,
              model.remoteProfile.adapter == .siriRemote, model.isConnected else { return }
        model.refreshVoicePermissions()
        model.resumePausedSiriMicrophone(using: siriVoice)
    }

    /// Losing the current input cancels a pending request or press. An
    /// established diagnostic session remains available for the next press.
    private func cancelSiriCapture() {
        guard dashboardModel?.remoteProfile.adapter == .siriRemote else { return }
        dashboardModel.siriService.cancel()
        siriVoice.cancel()
        discardSiriOutput()
    }

    private func discardSiriOutput() {
        Self.discardSiriOutput(for: dashboardModel.remoteProfile, session: voiceSession) {
            dashboardModel.setStreaming(false)
            guard heldVoiceInput == .options else { return }
            Self.releaseVoiceKey(applicationSwitcher: applicationSwitcher, phrasePicker: phrasePicker.model,
                                harnessSwitcher: harnessSwitcher.model) {
                heldVoiceInput = nil
                dashboardModel.setInput(.options, pressed: false)
            }
        }
    }

    /// A cancelled press leaves earlier speech intact. Losing the session
    /// also discards released presses still waiting for their turn to play.
    static func discardSiriOutput(for profile: RemoteProfile, session: RemoteVoiceSessionController,
                                  resetInput: () -> Void) {
        // A paused Siri lease can end while a different remote owns the output.
        guard profile.adapter == .siriRemote else { return }
        resetInput()
        if !session.isIdle { session.cancel() }
    }

    @objc private func userSessionResigned() {
        sessionInactive = true
        foreground.refresh()
        cancelSiriCapture()
        guard dashboardModel?.remoteProfile.adapter == .g10sProBT else { return }
        heldVoiceInput = nil
        voiceStopInputs.removeAll()
        voiceSession.discardOnUserSwitch(clearHeldKey: sender.forgetVoiceTrigger)
        voice.cancelActiveStream()
        dashboardModel.setStreaming(false)
    }

    @objc private func userSessionBecameActive() {
        sessionInactive = false
        foreground.refresh()
        resumePausedSiriIfNeeded()
        warmUpG10IfReady()
    }

    @objc private func suspendVoice() {
        sleeping = true
        foreground.refresh()
        cancelSiriCapture()
        hid.onTouch = nil
        remoteMouse.reset()
        applicationSwitcher.reset()
        harnessSwitcher.model.reset(reason: "sleep")
        phrasePicker.model.reset()
        shortcutOverview.dismiss()
        dashboardModel?.flushPendingWrites()
        gestures.cancel()
        foreground.cancelMacros()
        heldVoiceInput = nil
        cancelVoiceSession()
        dashboardModel?.stopTestTone()
        voice.stop()
        microphone.stop()
        AudioDiagnostics.log("[RcHarness] Xiaomi voice suspended for sleep")
    }

    @objc private func resumeVoice() {
        heldVoiceInput = nil
        cancelVoiceSession()
        voice.start()
        hid.rescan()
        configureTouch()
        sleeping = false
        foreground.refresh()
        resumePausedSiriIfNeeded()
        warmUpG10IfReady()
        AudioDiagnostics.log("[RcHarness] Xiaomi voice reconnecting after wake")
    }

    // Finder/Dock sends a reopen event when the app is already running. This
    // matters after the user closes the only window: the status item remains
    // alive, but a second double-click must bring the dashboard back.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag { showWindow() }
        return true
    }

    private func configureStatusMenu() {
        statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        statusItem.button?.target = self
        statusItem.button?.action = #selector(showWindow)
        statusItem.button?.sendAction(on: [.leftMouseUp, .rightMouseUp])
        statusItem.button?.image = regularStatusIcon
        statusItem.button?.title = ""
        rebuildStatusMenu()
    }

    private var modeTitle: String {
        mode == .mapping ? tr("模式：映射", "Mode: Mapping") : tr("模式：原生", "Mode: Native")
    }

    private func rebuildStatusMenu() {
        statusItem.button?.setAccessibilityLabel(AppInfo.displayName)
        updateStatusItem()
        statusMenu = NSMenu()
        statusMenu.addItem(NSMenuItem(title: "\(AppInfo.displayName) · \(dashboardModel.remoteProfile.model)", action: nil, keyEquivalent: ""))
        statusMenu.items.last?.tag = 101
        let openItem = NSMenuItem(title: tr("打开\(AppInfo.displayName)", "Open \(AppInfo.displayName)"), action: #selector(showWindow), keyEquivalent: "o")
        openItem.target = self
        statusMenu.addItem(openItem)
        applicationMenu.addSetupItem(to: statusMenu)
        statusMenu.addItem(.separator())
        let modeItem = NSMenuItem(title: modeTitle, action: #selector(toggleMode), keyEquivalent: "")
        modeItem.target = self
        modeItem.tag = 100
        statusMenu.addItem(modeItem)
        let mouseItem = NSMenuItem(title: tr("鼠标模式", "Mouse mode"), action: #selector(toggleMouseMode), keyEquivalent: "")
        mouseItem.target = self
        mouseItem.tag = 102
        mouseItem.state = dashboardModel.mouseModeEnabled ? .on : .off
        statusMenu.addItem(mouseItem)
        let shortcutsItem = NSMenuItem(title: RemoteAction.showShortcuts.label, action: #selector(toggleShortcutOverview), keyEquivalent: "")
        shortcutsItem.target = self
        statusMenu.addItem(shortcutsItem)
        let resetItem = NSMenuItem(title: tr("恢复编辑中方案的默认映射", "Reset Profile Being Edited"), action: #selector(resetMapping), keyEquivalent: "")
        resetItem.target = self
        statusMenu.addItem(resetItem)
        statusMenu.addItem(.separator())
        applicationMenu.addProjectLinks(to: statusMenu)
        statusMenu.addItem(.separator())
        let stopDiagnostics = NSMenuItem(title: tr("结束实时诊断", "Stop Live Diagnostics"), action: #selector(stopLiveDiagnostics), keyEquivalent: "")
        stopDiagnostics.target = self
        stopDiagnostics.tag = 103
        stopDiagnostics.isHidden = true
        statusMenu.addItem(stopDiagnostics)
        let quitItem = NSMenuItem(title: tr("退出\(AppInfo.displayName)", "Quit \(AppInfo.displayName)"), action: #selector(quit), keyEquivalent: "q")
        quitItem.target = self
        statusMenu.addItem(quitItem)
    }

    private func cancelVoiceSession() {
        siriVoice.cancel()
        voiceSession.cancel()
        dashboardModel?.setStreaming(false)
    }

    private func clearSiriVoiceNotice() {
        if let id = siriVoiceNoticeID {
            dashboardModel.dismissNotice(id)
            siriVoiceNoticeID = nil
        }
    }

    private func showSiriMicrophoneIssue(_ message: String, retryPress: Bool = false) {
        guard dashboardModel.remoteProfile.adapter == .siriRemote else {
            // Ending a retained Siri session must still report a failed stop
            // without offering to change the active remote's settings.
            dashboardModel.postNotice("Siri Remote · " + message, level: .warning)
            return
        }
        clearSiriVoiceNotice()
        let action: ActionNotice.RecoveryAction = dashboardModel.voiceReady ? .connection : .siriMicrophone
        siriVoiceNoticeID = dashboardModel.postNotice(
            message, level: dashboardModel.siriMicrophoneAuthorizing || retryPress ? .information : .error,
            recoveryAction: retryPress ? nil : action, source: .voiceConnection)
    }

    private func configureInput() {
        microphone.schedulesBufferedSpeech = dashboardModel.remoteProfile.adapter == .g10sProBT
        configureTouch()
        siriVoice.onStatus = { [weak self] status in
            guard let self else { return }
            AudioDiagnostics.log("[RcHarness] Siri Remote microphone status=\(status.title)")
            if !status.authorizing, status != .liveReady { self.discardSiriOutput() }
            self.clearSiriVoiceNotice()
            self.dashboardModel.setSiriMicrophoneStatus(status)
        }
        siriVoice.onFailure = { [weak self] message in
            guard let self else { return }
            self.showSiriMicrophoneIssue(message, retryPress: self.dashboardModel.siriMicrophoneStatus == .liveReady)
        }
        siriVoice.onStream = { [weak self] event in
            guard let self, let model = self.dashboardModel else { return }
            model.setup.observeVoice(event)
            switch event {
            case .started:
                guard self.heldVoiceInput == .options, self.mode == .mapping,
                      model.remoteProfile.adapter == .siriRemote else {
                    self.siriVoice.cancel()
                    return
                }
                self.clearSiriVoiceNotice()
                model.setStreaming(true)
                let accepted = self.voiceSession.beginSiriStream(mapping: self.mapping[.options]) { [weak self] in
                    self?.siriVoice.cancel()
                    self?.dashboardModel.postNotice(tr("上一段语音仍在输出，本次录音已取消。请稍后重试。", "The previous recording is still playing. Recording canceled. Try again shortly."), level: .warning)
                }
                if !accepted {
                    self.siriVoice.cancel()
                    model.postNotice(tr("语音会话忙，请稍后重试。", "Voice input is busy. Try again shortly."), level: .warning)
                }
            case .ended:
                self.voiceSession.release()
                model.setStreaming(false)
                self.voiceSession.handle(.ended)
            case .cancelled:
                model.setStreaming(false)
                self.voiceSession.cancelSiriStream()
            }
        }
        siriVoice.onSamples = { [weak self] samples in
            self?.dashboardModel.observeSiriRemoteSamples(samples.count)
            self?.voiceSession.append(samples)
        }

        hid.onProfileConnectionsChange = { [weak self] ids in
            self?.dashboardModel?.setConnectedRemoteProfiles(ids)
        }
        hid.accessoryBattery.onChange = { [weak self] profile, level in
            self?.dashboardModel?.setAccessoryBatteryLevel(level, for: profile)
        }
        hid.onSuppressionFailure = { [weak self] message in
            self?.dashboardModel?.postNotice(message, level: .error)
        }
        var tapVoiceRouter = TapVoiceRouter()
        hid.onG10SourcesChange = { [weak self] sources in self?.voice.setG10Sources(sources) }
        hid.onConnectionChange = { [weak self] connected in
            guard let self else { return }
            self.dashboardModel?.setConnected(connected)
            if !connected {
                tapVoiceRouter = TapVoiceRouter()
                self.cancelSiriCapture()
                self.remoteMouse.reset()
                self.applicationSwitcher.reset()
                self.harnessSwitcher.model.reset(reason: "remote-disconnected")
                self.phrasePicker.model.reset()
                self.gestures.cancel()
                self.foreground.cancelMacros()
                self.heldVoiceInput = nil
                self.voiceStopInputs.removeAll()
                self.cancelVoiceSession()
                self.voice.cancelActiveStream()
                self.microphone.stop()
            } else {
                self.resumePausedSiriIfNeeded()
                self.warmUpG10IfReady()
            }
            self.updateStatusItem()
        }
        hid.onButtonInput = { [weak self] input, pressed, source in
            guard let self else { return }
            // A physical clickpad press also produces a touch, even when the
            // button is routed to a normal mapping, a global action or a menu.
            if pressed { self.remoteMouse.cancelTap() }
            if tapVoiceRouter.routesToVoice(input, pressed: pressed, profile: self.dashboardModel.remoteProfile,
                                            voiceMode: self.voice.voiceMode,
                                            applicationSwitcherPresented: self.applicationSwitcher.isPresented) {
                self.voice.receiveTapButton(pressed: pressed)
                return
            }
            self.dashboardModel.setInput(input, pressed: pressed)
            self.handle(input: input, pressed: pressed, source: source)
        }
        hid.onButtonCancelled = { [weak self] input in
            guard let self else { return }
            if input == .options { self.dashboardModel.setInput(input, pressed: false) }
            self.applicationSwitcher.cancel(self.dashboardModel.remoteProfile.physicalInput(for: input))
            _ = self.remoteMouse.release(input)
            self.gestures.cancel(input)
            self.phrasePicker.model.cancel(input)
            if self.heldVoiceInput == input {
                self.heldVoiceInput = nil
                self.cancelVoiceSession()
                self.voice.cancelActiveStream()
            }
        }
        voice.onStatus = { [weak self] in
            guard let self, self.dashboardModel.remoteProfile.supportsBLEVoice else { return }
            let becameReady = !self.dashboardModel.voiceReady && self.voice.isReady
            self.hid.updateModelNumber(self.voice.detectedModelNumber)
            self.dashboardModel?.setVoice(status: self.voice.status, ready: self.voice.isReady,
                                         battery: self.voice.batteryLevel)
            self.dashboardModel?.voiceDiagnostics = self.voice.diagnostics
            self.dashboardModel?.microphoneInstalled = RemoteMicrophoneOutput.installed
            if becameReady { self.warmUpG10IfReady() }
            self.updateStatusItem()
        }
        voice.onVoiceButtonInput = { [weak self] pressed in
            self?.dashboardModel?.setInput(.options, pressed: pressed)
            self?.handle(input: .options, pressed: pressed)
        }
        voice.onCaptureFailure = { [weak self] message in
            self?.dashboardModel?.postNotice(message, level: .error, recoveryAction: .connection, source: .voiceConnection)
        }
        voice.canStartCapture = { [weak self] in
            guard let self else { return false }
            return self.mode == .mapping && self.voiceSession.isIdle
                && TapVoiceRouter.allowsCapture(for: self.dashboardModel.remoteProfile,
                                                sleeping: self.sleeping, sessionInactive: self.sessionInactive)
                && self.dashboardModel.setup.allowsVoiceCapture
                && (!self.dashboardModel.setup.isPresented || self.dashboardModel.setupReadiness.ready)
                && self.dashboardModel?.microphoneOperationInProgress != true
                && !self.harnessSwitcher.model.isPresented && !self.phrasePicker.model.isPresented
                && !self.applicationSwitcher.isPresented
        }
        voice.onStreamEvent = { [weak self] event in
            guard self?.harnessSwitcher.model.isPresented != true,
                  self?.applicationSwitcher.isPresented != true,
                  self?.phrasePicker.model.isPresented != true else { return }
            self?.dashboardModel?.setup.observeVoice(event)
            if case .started = event {
                self?.dashboardModel?.stopTestTone()
            }
            self?.dashboardModel?.setStreaming({ if case .started = event { return true }; return false }())
            if case .cancelled = event { self?.heldVoiceInput = nil }
            self?.voiceSession.handle(event)
        }
        voice.onSamples = { [weak self] samples in
            guard self?.harnessSwitcher.model.isPresented != true,
                  self?.applicationSwitcher.isPresented != true,
                  self?.phrasePicker.model.isPresented != true else { return }
            self?.dashboardModel?.setup.observeSamples(samples.count)
            self?.voiceSession.append(samples)
        }
    }

    private func handle(input: ControllerInput, pressed: Bool, source: SiriRemoteSource? = nil) {
        // Release the physical key before a modal router can consume its up.
        if !pressed, input == .options, heldVoiceInput == input {
            heldVoiceInput = nil
            Self.releaseVoiceKey(applicationSwitcher: applicationSwitcher, phrasePicker: phrasePicker.model,
                                 harnessSwitcher: harnessSwitcher.model) {
                if dashboardModel.remoteProfile.adapter == .siriRemote {
                    siriVoice.release()
                } else {
                    voiceSession.release()
                    if dashboardModel.voiceMode == .hold { observeHostMicrophoneVoice(.ended) }
                }
            }
            return
        }
        if dashboardModel.setup.consumes(input, pressed: pressed) { return }
        // A key (including the up that resolves a pending tap) may beat the
        // workspace notification. Reconcile before selecting a gesture or panel.
        if mode == .mapping, input != .options { foreground.refresh() }
        let mouseReleased = !pressed && remoteMouse.release(input)
        // G10 emits distinct Back and Home usages from one switcher trigger.
        let switcherInput = dashboardModel.remoteProfile.physicalInput(for: input)
        let applicationConsumed = applicationSwitcher.handle(switcherInput, pressed: pressed)
        if applicationConsumed {
            // Keep the other modal routers' physical key tracking up to date.
            _ = phrasePicker.model.handle(input, pressed: pressed)
            _ = harnessSwitcher.model.handle(switcherInput, pressed: pressed)
        }
        if TapVoiceRouter.consumes(input, pressed: pressed, switcherConsumed: applicationConsumed,
                                   stopInputs: &voiceStopInputs) { return }
        if mode == .mapping, pressed, heldVoiceInput != input,
           voiceSession.finishToggle(waitForStreamEnd: dashboardModel.voiceMode == .tap) {
            heldVoiceInput = nil
            voiceStopInputs.insert(input)
            voice.releaseRemappedPress()
            observeHostMicrophoneVoice(.ended)
            return
        }
        let phraseConsumed = phrasePicker.model.handle(input, pressed: pressed)
        let switcherConsumed = harnessSwitcher.model.handle(switcherInput, pressed: pressed)
        let consumed = phraseConsumed || switcherConsumed
        if dashboardModel?.isGlobalInput(input) == true {
            Log.switcher.notice("Global input=\(input.rawValue, privacy: .public) down=\(pressed) consumed=\(consumed) mapping_mode=\(self.mode == .mapping) single=\(self.mapping[input, .single].action.rawValue, privacy: .public) double=\(self.mapping[input, .double].action.rawValue, privacy: .public) long=\(self.mapping[input, .long].action.rawValue, privacy: .public)")
        }
        if consumed || mouseReleased { return }
        let isGlobal = dashboardModel.isGlobalInput(input)
        if pressed, mode == .mapping, input != .options, !isGlobal, dashboardModel.runtimeProfileID == nil { return }
        if pressed, dashboardModel.mouseModeEnabled, !isGlobal,
           remoteMouse.press(input, settings: dashboardModel.mouseSettings, mapping: mapping) {
            gestures.cancel(input)
            return
        }
        if !pressed {
            gestures.handle(input, pressed: false, mapping: mapping)
            return
        }
        if heldVoiceInput == input { return }
        if mode == .native || input != .options {
            gestures.handle(input, pressed: pressed, mapping: mapping, isGlobal: isGlobal)
            return
        }
        guard !dashboardModel.microphoneOperationInProgress else { return }
        guard !voice.identityRejected else {
            heldVoiceInput = nil
            cancelVoiceSession()
            voice.cancelActiveStream()
            dashboardModel.postNotice(localizedVoiceStatus(voice.status), level: .error, recoveryAction: .connection, source: .voiceConnection)
            return
        }
        let tap = dashboardModel.voiceMode == .tap
        AudioDiagnostics.log("[RcHarness] voice button down=\(pressed) action=\(mapping[.options].action.rawValue) tap=\(tap) accessibility=\(AXIsProcessTrusted())")
        if pressed {
            dashboardModel.refreshVoicePermissions()
            guard dashboardModel.inputGranted, dashboardModel.accessibilityGranted else {
                if dashboardModel.remoteProfile.adapter != .siriRemote {
                    heldVoiceInput = nil
                    cancelVoiceSession()
                    voice.cancelActiveStream()
                }
                dashboardModel.showVoicePermissionNotice()
                return
            }
            if dashboardModel.remoteProfile.adapter == .siriRemote {
                guard !siriSuspended else { return }
                guard dashboardModel.microphoneGranted else {
                    dashboardModel.postNotice(tr("请在「设置 → 权限」中允许麦克风访问。", "Allow microphone access in Settings → Permissions."), level: .warning,
                                              recoveryAction: .permissions, source: .voicePermissions)
                    return
                }
            }
            guard heldVoiceInput == nil else { return }
            heldVoiceInput = input
            dashboardModel.stopTestTone()
            if dashboardModel.remoteProfile.adapter == .siriRemote {
                guard !voiceSession.isQueueFull else {
                    dashboardModel.postNotice(tr("语音队列已满，本次未录音。请稍后重试。", "The voice queue is full. No audio was recorded. Try again shortly."), level: .warning)
                    return
                }
                // Capture conditions may have changed since the connection event.
                resumePausedSiriIfNeeded()
                if let message = dashboardModel.siriMicrophoneIssue(defaultInputUID: AudioDeviceCatalog.defaultInputUID()) {
                    showSiriMicrophoneIssue(message)
                    return
                }
                siriVoice.press(profile: dashboardModel.remoteProfile, source: source,
                                gainDB: Float(dashboardModel.gain))
                return
            }
            voice.prepareForPress()
            let target: RemoteVoiceSessionController.DictationTarget?
            if dashboardModel.remoteProfile.adapter == .g10sProBT, dashboardModel.useRemoteMicrophone {
                target = .init(uid: dashboardModel.outputUID)
            } else {
                target = nil
            }
            voiceSession.press(mapping: mapping[.options], fnTap: false, toggle: tap,
                               endToggleWithStream: tap, target: target)
            observeHostMicrophoneVoice(.started)
        }
    }

    private func observeHostMicrophoneVoice(_ event: RemoteVoiceStreamEvent) {
        guard !dashboardModel.useRemoteMicrophone else { return }
        dashboardModel.setup.observeVoice(event)
        switch event {
        case .started: dashboardModel.setStreaming(true)
        case .ended, .cancelled: dashboardModel.setStreaming(false)
        }
    }

    private func sendAction(_ button: ButtonMapping, pressed: Bool, input: ControllerInput? = nil) {
        if button.action == .switchApplications {
            guard pressed, mode == .mapping, let input else { return }
            remoteMouse.reset()
            harnessSwitcher.model.dismiss(reason: "application-switcher-opened")
            phrasePicker.model.dismiss()
            gestures.cancel()
            foreground.cancelMacros()
            heldVoiceInput = nil
            cancelVoiceSession()
            voice.cancelActiveStream()
            applicationSwitcher.present(input: dashboardModel.remoteProfile.physicalInput(for: input))
        } else if button.action == .openPhrases {
            guard pressed, mode == .mapping else { return }
            applicationSwitcher.cancel()
            if phrasePicker.model.isPresented {
                phrasePicker.model.dismiss()
            } else {
                harnessSwitcher.model.dismiss(reason: "phrases-opened")
                remoteMouse.reset()
                gestures.cancel()
                foreground.cancelMacros()
                heldVoiceInput = nil
                cancelVoiceSession()
                voice.cancelActiveStream()
                phrasePicker.show(phrases: dashboardModel.phrases, assignments: dashboardModel.phraseAssignments,
                                  colorMode: dashboardModel.colorMode)
            }
        } else if button.action == .openHarnessSwitcher {
            guard pressed, mode == .mapping else { return }
            applicationSwitcher.cancel()
            if harnessSwitcher.model.isPresented {
                harnessSwitcher.model.dismiss(reason: "open-action-toggle")
            } else {
                phrasePicker.model.dismiss()
                remoteMouse.reset()
                harnessSwitcher.show(input: input.map { dashboardModel.remoteProfile.physicalInput(for: $0) },
                                     colorMode: dashboardModel.colorMode)
                gestures.cancel()
                foreground.cancelMacros()
                heldVoiceInput = nil
                cancelVoiceSession()
                voice.cancelActiveStream()
            }
        } else if let target = button.action.harnessFocusTarget {
            guard pressed, mode == .mapping else { return }
            focusHarness(target)
        } else if button.action == .switchToNativeMode {
            if pressed { setOperationMode(.native) }
        } else if button.action == .toggleMouseMode {
            if pressed { toggleMouseMode() }
        } else if button.action == .showShortcuts {
            if pressed { toggleShortcutOverview() }
        } else if button.action == .phrase {
            if pressed, let phrase = dashboardModel?.phrase(for: button.referenceID) {
                sender.typeText(phrase.text)
            }
        } else if button.action == .macro {
            if pressed, let macro = dashboardModel?.macro(for: button.referenceID) {
                runMacro(macro, isGlobal: input.map(dashboardModel.isGlobalInput) ?? false)
            }
        } else {
            sender.send(button, pressed: pressed)
        }
    }

    private func focusHarness(_ target: HarnessFocusTarget) {
        guard let harness = dashboardModel?.harnesses.first(where: { $0.id == target.rawValue })
            ?? HarnessConfiguration.defaults.first(where: { $0.id == target.rawValue }),
              let installedURL = harness.installedApplicationURL else { return }
        harnessComposerFocus.cancel()
        let request = UUID()
        harnessFocusRequest = request
        let runningApplication = NSWorkspace.shared.runningApplications.first { application in
            !application.isTerminated
                && harness.matches(applicationPath: application.bundleURL?.path,
                                   bundleIdentifier: application.bundleIdentifier)
        }
        let processID = runningApplication?.processIdentifier
        HarnessApplicationFocus.perform(installedURL: installedURL, runningProcessID: processID,
                                        focusRunning: { [weak self] processID in
            guard let self, self.mode == .mapping, self.harnessFocusRequest == request else { return }
            let result = HarnessApplicationActivation.perform(processID: processID, isAvailable: {
                guard let application = NSRunningApplication(processIdentifier: processID),
                      !application.isTerminated else { return false }
                return harness.matches(applicationPath: application.bundleURL?.path,
                                       bundleIdentifier: application.bundleIdentifier)
            })
            if case .failed = result {
                Log.app.error("Harness activation failed target=\(target.rawValue, privacy: .public) pid=\(processID) accessibility_granted=\(AXIsProcessTrusted())")
            }
            if result != .unavailable, AXIsProcessTrusted() {
                self.harnessComposerFocus.start(processID: processID, target: target)
            }
        }, launch: { url, completion in
            let configuration = NSWorkspace.OpenConfiguration()
            configuration.activates = true
            NSWorkspace.shared.openApplication(at: url, configuration: configuration) { application, error in
                DispatchQueue.main.async {
                    guard error == nil, let application else {
                        if let error {
                            Log.app.error("Harness launch failed target=\(target.rawValue, privacy: .public) error=\(error.localizedDescription, privacy: .public)")
                        }
                        completion(nil)
                        return
                    }
                    completion(application.processIdentifier)
                }
            }
        })
    }

    private func runMacro(_ macro: SavedMacro, isGlobal: Bool) {
        let plan: MacroExecutionPlan
        do {
            plan = try dashboardModel.executionPlan(for: macro)
        } catch {
            foreground.cancelMacros()
            dashboardModel?.postNotice(error.localizedDescription, level: .error, recoveryAction: .macros)
            return
        }
        foreground.play(plan, isGlobal: isGlobal) { [weak self] event in
            guard let self, self.mode == .mapping else { return }
            if let text = event.text { self.sender.typeText(text) }
            else {
                self.sendAction(event.mapping, pressed: true)
                self.sendAction(event.mapping, pressed: false)
            }
        }
    }

    @objc private func toggleMode() {
        setOperationMode(mode == .mapping ? .native : .mapping)
    }

    @objc private func toggleMouseMode() {
        setMouseMode(!dashboardModel.mouseModeEnabled)
    }

    @objc private func toggleShortcutOverview() {
        guard mode == .mapping, let dashboardModel, !dashboardModel.setup.isPresented else { return }
        foreground.refresh()
        shortcutOverview.toggle(model: dashboardModel)
    }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(toggleMode): return dashboardModel?.setup.isPresented == false
        case #selector(toggleMouseMode), #selector(toggleShortcutOverview):
            return mode == .mapping && dashboardModel?.setup.isPresented == false
        default: return true
        }
    }

    private func setMouseMode(_ enabled: Bool) {
        guard !enabled || (mode == .mapping && !dashboardModel.setup.isPresented),
              dashboardModel.mouseModeEnabled != enabled else { return }
        remoteMouse.reset()
        gestures.cancel()
        dashboardModel.mouseModeEnabled = enabled
        configureTouch()
        statusMenu.item(withTag: 102)?.state = enabled ? .on : .off
        statusItem.button?.image = enabled ? mouseModeStatusIcon : regularStatusIcon
        updateStatusItem()
    }

    private func configureTouch() {
        guard dashboardModel.mouseModeEnabled, dashboardModel.remoteProfile.adapter == .siriRemote else {
            hid.onTouch = nil
            return
        }
        hid.onTouch = { [weak self] frame in
            guard let self, !self.applicationSwitcher.isPresented, !self.harnessSwitcher.model.isPresented,
                  !self.phrasePicker.model.isPresented else { return }
            self.remoteMouse.handleTouch(frame)
        }
    }

    private func setOperationMode(_ newMode: ControllerOperationMode) {
        applicationSwitcher.reset()
        guard mode != newMode else { return }
        setMouseMode(false)
        harnessComposerFocus.cancel()
        harnessFocusRequest = UUID()
        harnessSwitcher.model.reset(reason: "mode-changed")
        phrasePicker.model.reset()
        shortcutOverview.dismiss()
        gestures.cancel()
        foreground.cancelMacros()
        heldVoiceInput = nil
        voiceStopInputs.removeAll()
        cancelVoiceSession()
        mode = newMode
        if mode == .mapping { foreground.refresh() }
        gestures.setOperationMode(mode)
        voice.enabled = mode == .mapping
        hid.setOperationMode(mode)
        dashboardModel?.operationMode = mode
        if mode == .native {
            cancelSiriCapture()
            microphone.stop()
        } else {
            resumePausedSiriIfNeeded()
            warmUpG10IfReady()
        }
        statusMenu.item(withTag: 100)?.title = modeTitle
        updateStatusItem()
    }

    @objc func resetMapping() {
        if let dashboardModel { SettingsDialogs.resetMapping(dashboardModel) }
    }

    @objc func installMicrophone() {
        installMicrophone(synchronizing: false)
    }

    private func installMicrophone(synchronizing: Bool) {
        guard let dashboardModel, !dashboardModel.microphoneOperationInProgress else { return }
        guard !synchronizing || (dashboardModel.microphoneComponentPresent && dashboardModel.microphoneUpdateAvailable) else { return }
        dashboardModel.microphoneOperationInProgress = true
        // Release the device before replacement and the coreaudiod restart.
        heldVoiceInput = nil
        cancelVoiceSession()
        voice.cancelActiveStream()
        dashboardModel.stopTestTone()
        microphone.stop()
        Task { @MainActor in
            defer {
                dashboardModel.microphoneOperationInProgress = false
                resumePausedSiriIfNeeded()
            }
            do {
                try await RemoteMicrophoneInstallation.install()
                dashboardModel.refreshDevices()
                if synchronizing {
                    dashboardModel.postNotice(tr("虚拟麦克风组件已同步更新。系统音频服务已重启，请在语音应用中确认输入设备。", "Virtual microphone updated and system audio restarted. Check the input device in your dictation app."), level: .success)
                    return
                }
                let receiver = dashboardModel.outputDevices.first { $0.id == dashboardModel.outputUID }?.name
                let alert = NSAlert()
                alert.messageText = tr("安装完成", "Installation complete")
                alert.informativeText = VoiceSetupGuidance.installationComplete(receiverName: receiver)
                alert.addButton(withTitle: tr("打开连接与语音", "Open Connection & voice"))
                alert.addButton(withTitle: tr("完成", "Done"))
                if alert.runModal() == .alertFirstButtonReturn {
                    dashboardModel.page = .connection
                    showWindow()
                }
            } catch is CancellationError {
                if synchronizing {
                    dashboardModel.postNotice(tr("麦克风组件更新已取消，可在「连接与语音」中继续更新。", "Update canceled. Resume in Connection & voice."), level: .warning,
                                              recoveryAction: .connection, source: .microphoneUpdate)
                }
                return
            } catch {
                dashboardModel.postNotice(tr("麦克风组件安装失败：\(error.localizedDescription)", "Microphone installation failed: \(error.localizedDescription)"), level: .error,
                                          recoveryAction: .connection, source: .microphoneUpdate)
            }
        }
    }

    func uninstallMicrophone() {
        guard let dashboardModel, !dashboardModel.microphoneOperationInProgress else { return }
        dashboardModel.microphoneOperationInProgress = true
        // Release the HAL device before coreaudiod unloads it.
        heldVoiceInput = nil
        cancelVoiceSession()
        voice.cancelActiveStream()
        dashboardModel.stopTestTone()
        microphone.stop()
        Task { @MainActor in
            defer { dashboardModel.microphoneOperationInProgress = false }
            do {
                try await RemoteMicrophoneInstallation.uninstall()
                dashboardModel.refreshDevices()
                showAlert(title: tr("已卸载", "Uninstalled"), message: tr("虚拟麦克风组件已移除。语音应用中如仍选择该设备，请改为其他麦克风。", "The virtual microphone has been removed. Select a different microphone in your dictation app."))
            } catch is CancellationError {
                return
            } catch {
                showAlert(title: tr("卸载失败", "Uninstall failed"), message: error.localizedDescription)
            }
        }
    }

    private func showAlert(title: String, message: String) {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = message
        alert.runModal()
    }

    @objc private func stopLiveDiagnostics() {
        if siriVoice.pausedProfile != nil { siriVoice.endPausedLive() }
        else if siriVoice.enabled { dashboardModel.onSiriMicrophoneDisable?() }
    }

    @objc private func quit() { NSApp.terminate(nil) }

    @objc private func showExistingWindow(_ notification: Notification) { showWindow() }

    @objc private func showWindow() {
        applicationSwitcher.cancel()
        harnessSwitcher.model.dismiss(reason: "dashboard-opened")
        phrasePicker.model.dismiss()
        if NSApp.currentEvent?.type == .rightMouseUp {
            statusMenu.item(withTag: 103)?.isHidden = !siriVoice.enabled && siriVoice.pausedProfile == nil
            statusItem.menu = statusMenu
            statusItem.button?.performClick(nil)
            statusItem.menu = nil
            return
        }
        // Activate before ordering the window. On a cold Finder/login-item
        // launch, ordering first can leave the window behind the app that
        // launched RcHarness; a second Dock click then appears to fix it.
        setDockVisibility(dashboardModel?.showDockIcon == true)
        NSApp.activate(ignoringOtherApps: true)
        windowController.showWindow(nil)
        windowController.window?.makeKeyAndOrderFront(nil)
        windowController.window?.orderFrontRegardless()
    }

    private func setDockVisibility(_ visible: Bool) {
        NSApp.setActivationPolicy(visible ? .regular : .accessory)
    }

    // Render actual SwiftUI pages without connecting hardware or changing permissions.
    private func renderSettingsIfRequested() -> Bool {
        guard let flag = CommandLine.arguments.firstIndex(of: "--render-settings"),
              CommandLine.arguments.count > flag + 1 else { return false }
        let directory = URL(fileURLWithPath: CommandLine.arguments[flag + 1], isDirectory: true)
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        dashboardModel.themeMode = CommandLine.arguments.contains("--dark") ? .dark : .light
        if dashboardModel.remoteProfile.adapter == .siriRemote, CommandLine.arguments.contains("--siri-registered") {
            let conflict = CommandLine.arguments.contains("--siri-conflict")
            dashboardModel.siriService = SiriServiceRegistration(readState: { .enabled }, inspect: {
                conflict ? .offeringClear(.init(.both)) : nil
            }, recoveryPending: { false })
            dashboardModel.refreshVoicePermissions(input: true, accessibility: true, microphone: true)
            dashboardModel.setConnected(!CommandLine.arguments.contains("--disconnected"))
        } else if CommandLine.arguments.contains("--siri-live") {
            dashboardModel.refreshVoicePermissions(input: true, accessibility: true, microphone: true)
            if CommandLine.arguments.contains("--siri-paused"),
               let other = dashboardModel.availableRemoteProfiles.first(where: {
                   $0.adapter == .siriRemote && $0.id != dashboardModel.remoteProfile.id
               }) {
                dashboardModel.setConnected(false)
                dashboardModel.setConnectedRemoteProfiles([other.id])
                dashboardModel.pausedSiriProfile = other
            } else if dashboardModel.remoteProfile.adapter == .siriRemote {
                dashboardModel.setConnected(!CommandLine.arguments.contains("--disconnected"))
                dashboardModel.setSiriMicrophoneStatus(.liveReady)
            }
        }
        if CommandLine.arguments.contains("--dictation") { dashboardModel.voiceTarget = .dictation }
        if let index = CommandLine.arguments.firstIndex(of: "--color-mode"),
           CommandLine.arguments.indices.contains(index + 1) {
            dashboardModel.colorMode = AppColorMode.resolve(CommandLine.arguments[index + 1])
        }
        if CommandLine.arguments.contains("--narrow") { windowController.window?.setContentSize(SettingsStyle.minimumWindowSize) }
        NSApp.activate(ignoringOtherApps: true)
        dashboardModel.phrases = DefaultPhrases.all
        dashboardModel.phraseAssignments = DefaultPhrases.assignments(for: dashboardModel.phrases)
        // Include both remote families and records outside the recent window.
        func seedStatistics(historyDays: Int) {
            dashboardModel.usageStore.clear()
            let now = Date()
            let calendar = Calendar.current
            for offset in [0, 1, 2, 4, 6, historyDays] {
                guard let date = calendar.date(byAdding: .day, value: -offset, to: now) else { continue }
                for _ in 0..<(offset % 5 + 1) { dashboardModel.usageStore.record(.buttonA, at: date) }
                dashboardModel.usageStore.record(offset.isMultiple(of: 2) ? .buttonY : .netflix, at: date)
                dashboardModel.usageStore.recordVoice(seconds: Double(offset % 20 + 5), at: date)
            }
        }
        seedStatistics(historyDays: 400)
        let pages = SettingsPage.allCases
        let previewHarnessID: String = {
            guard let flag = CommandLine.arguments.firstIndex(of: "--harness"),
                  CommandLine.arguments.count > flag + 1,
                  HarnessConfiguration.defaults.contains(where: { $0.id == CommandLine.arguments[flag + 1] }) else { return "chatgpt" }
            return CommandLine.arguments[flag + 1]
        }()
        let previewApp = HarnessConfiguration.defaults.first { $0.id == previewHarnessID }
        dashboardModel.matchApplication(nil, bundleIdentifier: previewApp?.bundleIdentifier)
        // Standalone previews do not inherit the dashboard's SwiftUI environment.
        func previewHost<Content: View>(rootView: Content) -> NSHostingView<some View> {
            let host = NSHostingView(rootView: rootView.settingsColors(dashboardModel.colorMode))
            host.appearance = dashboardModel.themeMode.appearance
            return host
        }
        func render(_ index: Int) {
            guard index <= pages.count + 21 else {
                renderSetupPreviews(in: directory)
                let shortcut = RecordedShortcut(keyCode: 12, flags: [.maskControl, .maskCommand], keyLabel: "Q")
                let keyboard = previewHost(rootView: ShortcutKeyboardPicker(shortcut: shortcut, colorMode: dashboardModel.colorMode, onCancel: {}, onConfirm: { _ in }))
                keyboard.frame.size = keyboard.fittingSize
                keyboard.layoutSubtreeIfNeeded()
                if let bitmap = keyboard.bitmapImageRepForCachingDisplay(in: keyboard.bounds) {
                    keyboard.cacheDisplay(in: keyboard.bounds, to: bitmap)
                    if let data = bitmap.representation(using: .png, properties: [:]) {
                        try? data.write(to: directory.appendingPathComponent("shortcut-keyboard.png"))
                    }
                }
                NSApp.terminate(nil)
                return
            }
            let systemActionPreview: RemoteAction? = switch index - pages.count {
            case 19: .switchApplications
            case 20: .toggleMouseMode
            default: nil
            }
            let chatgptPreview = index == pages.count
            let switcherPreview = index == pages.count + 1
            let voiceEditorPreview = index == pages.count + 2
            let profileNamePreview = (pages.count + 3...pages.count + 4).contains(index)
            let phrasePreview = index == pages.count + 5
            let phraseEmptyPreview = index == pages.count + 6
            let rapidDeletePreview = index == pages.count + 7
            let configurationImportPreview = index == pages.count + 8
            let deletionPreview = index == pages.count + 9
            let deletionUndoPreview = index == pages.count + 10
            let permissionNoticePreview = index == pages.count + 11
            let permissionsDestinationPreview = index == pages.count + 12
            let importFailurePreview = index == pages.count + 13
            let importFailureDetailsPreview = index == pages.count + 14
            let audioFailurePreview = index == pages.count + 15
            let statisticsYearsPreview = index == pages.count + 16
            let statisticsMonthsPreview = index == pages.count + 17
            let macroEditorPreview = index == pages.count + 18
            let shortcutsPreview = index == pages.count + 21
            if (!dashboardModel.remoteProfile.supportsVoiceInput && voiceEditorPreview)
                || (!dashboardModel.remoteProfile.supportsRemoteMicrophone && audioFailurePreview) {
                render(index + 1)
                return
            }
            if shortcutsPreview {
                dashboardModel.activateHarness(previewHarnessID)
                dashboardModel.update(ButtonMapping(action: .showShortcuts), for: .buttonB, trigger: .double)
                dashboardModel.mouseModeEnabled = CommandLine.arguments.contains("--mouse-mode")
                shortcutOverview.toggle(model: dashboardModel, narrow: CommandLine.arguments.contains("--narrow"))
            } else if macroEditorPreview {
                for notice in dashboardModel.actionNotices { dashboardModel.dismissNotice(notice.id) }
                dashboardModel.page = .mapping
                dashboardModel.selectedInput = dashboardModel.remoteProfile.inputs.contains(.buttonY) ? .buttonY : .dpadUp
                dashboardModel.selectedTrigger = .long
                dashboardModel.update(ButtonMapping(action: .macro, referenceID: dashboardModel.macros.first?.id.uuidString),
                                      for: dashboardModel.selectedInput, trigger: .long)
                windowController.window?.makeKeyAndOrderFront(nil)
            } else if statisticsYearsPreview || statisticsMonthsPreview {
                for notice in dashboardModel.actionNotices { dashboardModel.dismissNotice(notice.id) }
                dashboardModel.audioOutputState = .idle
                dashboardModel.page = .statistics
                seedStatistics(historyDays: statisticsMonthsPreview ? 60 : 400)
            } else if importFailurePreview {
                for notice in dashboardModel.actionNotices { dashboardModel.dismissNotice(notice.id) }
                dashboardModel.page = .about
                let details = (1...12).map {
                    tr("第 \($0) 项：配置文件包含无法识别的按键方案。请检查备份版本、文件访问权限，以及对应遥控器的方案设置。", "Item \($0): Unknown profile. Check the backup version, file permissions and profiles for this remote.")
                }.joined(separator: "\n")
                dashboardModel.postNotice(tr("导入失败：\n", "Import failed:\n") + details + tr("\n错误详情结束。", "\nEnd of error details."), level: .error,
                    recoveryAction: .configuration, source: .configurationImport)
            } else if importFailureDetailsPreview {
                dashboardModel.page = .about
            } else if audioFailurePreview {
                for notice in dashboardModel.actionNotices { dashboardModel.dismissNotice(notice.id) }
                dashboardModel.page = .connection
                dashboardModel.audioOutputState = .failed(tr("无法启动所选接收设备：设备已断开或麦克风组件未加载。请刷新音频设备，重新选择接收设备，必要时重新安装麦克风组件后发送测试音。", "Couldn’t start the selected output. The device disconnected or the microphone component didn’t load. Refresh the device list, select an output and reinstall the microphone if needed. Then send a test tone."))
            } else if permissionNoticePreview {
                dashboardModel.dismissDeletionUndo()
                dashboardModel.page = .connection
                dashboardModel.showVoicePermissionNotice()
                windowController.window?.makeKeyAndOrderFront(nil)
            } else if permissionsDestinationPreview {
                dashboardModel.openPermissions()
                windowController.window?.makeKeyAndOrderFront(nil)
            } else if deletionPreview {
                let phrase = dashboardModel.phrases[0]
                let macro = dashboardModel.addMacro()
                dashboardModel.renameMacro(macro, name: tr("检查并提交结果", "Review and submit"))
                dashboardModel.updateMacroSteps([MacroStep(mapping: ButtonMapping(action: .phrase,
                    referenceID: phrase.id.uuidString))], for: macro)
                let originalRemoteID = dashboardModel.remoteProfile.id
                for profile in dashboardModel.availableRemoteProfiles.prefix(2) {
                    dashboardModel.selectRemoteProfile(profile.id)
                    dashboardModel.update(ButtonMapping(action: .phrase, referenceID: phrase.id.uuidString),
                                          for: .buttonA, trigger: .double)
                    dashboardModel.update(ButtonMapping(action: .macro, referenceID: macro.uuidString),
                                          for: .buttonB, trigger: .long)
                }
                dashboardModel.selectRemoteProfile(originalRemoteID)
                dashboardModel.page = .phrases
                windowController.window?.makeKeyAndOrderFront(nil)
            } else if deletionUndoPreview {
                dashboardModel.deleteConfigurationObject(.phrase(dashboardModel.phrases[0].id))
                dashboardModel.page = .phrases
                windowController.window?.makeKeyAndOrderFront(nil)
            } else if configurationImportPreview {
                dashboardModel.page = .about
                dashboardModel.phrases = DefaultPhrases.all
                dashboardModel.phraseAssignments = DefaultPhrases.assignments(for: dashboardModel.phrases)
                windowController.window?.makeKeyAndOrderFront(nil)
            } else if let action = systemActionPreview {
                dashboardModel.page = .mapping
                dashboardModel.selectedInput = .home
                dashboardModel.selectedTrigger = .single
                dashboardModel.update(ButtonMapping(action: action), for: .home, trigger: .single)
                windowController.window?.makeKeyAndOrderFront(nil)
            } else if rapidDeletePreview {
                dashboardModel.page = .mapping
                dashboardModel.selectedInput = dashboardModel.remoteProfile.inputs.contains(.delete) ? .delete : .buttonB
                dashboardModel.selectedTrigger = .long
                dashboardModel.update(ButtonMapping(action: .rapidDelete), for: dashboardModel.selectedInput, trigger: .long)
                windowController.window?.makeKeyAndOrderFront(nil)
            } else if phrasePreview {
                phrasePicker.show(phrases: dashboardModel.phrases, assignments: dashboardModel.phraseAssignments,
                                  colorMode: dashboardModel.colorMode)
            } else if phraseEmptyPreview {
                phrasePicker.model.dismiss()
                dashboardModel.phrases = []
                dashboardModel.phraseAssignments = PhraseAssignments()
                dashboardModel.page = .phrases
                windowController.window?.makeKeyAndOrderFront(nil)
            } else if switcherPreview {
                harnessSwitcher.showPreview(narrow: CommandLine.arguments.contains("--narrow"), colorMode: dashboardModel.colorMode)
            } else if voiceEditorPreview || profileNamePreview {
                harnessSwitcher.model.dismiss(reason: "render-voice-editor")
                dashboardModel.page = .mapping
                if voiceEditorPreview { dashboardModel.selectedInput = .options }
                dashboardModel.selectedTrigger = .single
                windowController.window?.makeKeyAndOrderFront(nil)
            } else {
                if chatgptPreview {
                    dashboardModel.activateHarness(previewHarnessID)
                    dashboardModel.page = .mapping
                } else {
                    dashboardModel.page = pages[index]
                }
                windowController.window?.makeKeyAndOrderFront(nil)
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { [self] in
                let filename = shortcutsPreview ? "shortcut-overview"
                    : systemActionPreview == .toggleMouseMode ? "mouse-mode-editor"
                    : systemActionPreview == .switchApplications ? "application-switcher-editor"
                    : macroEditorPreview ? "macro-editor" : statisticsMonthsPreview ? "statistics-all-months" : statisticsYearsPreview ? "statistics-all-years" : audioFailurePreview ? "audio-failure-notice" : importFailureDetailsPreview ? "import-failure-details" : importFailurePreview ? "import-failure-notice" : permissionsDestinationPreview ? "permissions-destination" : permissionNoticePreview ? "permission-notice" : deletionUndoPreview ? "deletion-undo" : deletionPreview ? "deletion-confirmation" : configurationImportPreview ? "configuration-import" : rapidDeletePreview ? "rapid-delete-editor" : phrasePreview ? "phrase-picker" : phraseEmptyPreview ? "phrases-empty" : profileNamePreview ? (index == pages.count + 3 ? "profile-create" : "profile-rename") : voiceEditorPreview ? "voice-editor" : switcherPreview ? "harness-switcher" : chatgptPreview ? "mapping-" + previewHarnessID : pages[index].rawValue
                let voiceEditor = voiceEditorPreview || rapidDeletePreview || macroEditorPreview || systemActionPreview != nil
                    ? previewHost(rootView: MappingEditorSheet(model: dashboardModel,
                        actionFilter: .constant(systemActionPreview == nil ? .all : .system))) : nil
                if let voiceEditor, voiceEditorPreview {
                    voiceEditor.frame.size = voiceEditor.fittingSize
                } else {
                    voiceEditor?.frame = NSRect(x: 0, y: 0, width: 560, height: macroEditorPreview ? 460 : 560)
                }
                let isNewProfile = index == pages.count + 3
                let nameEditor = profileNamePreview ? previewHost(rootView: ProfileNameSheet(
                    title: isNewProfile ? tr("新建按键方案", "New profile") : tr("重命名按键方案", "Rename profile"), symbol: isNewProfile ? "plus" : "pencil",
                    confirmTitle: isNewProfile ? tr("创建", "Create") : tr("保存", "Save"), name: .constant(isNewProfile ? "" : dashboardModel.editingProfileName),
                    prefix: dashboardModel.profileDisplayPrefix, validateName: { _ in nil }, onCancel: {}, onConfirm: {})
                    .background(Color(nsColor: .windowBackgroundColor))) : nil
                nameEditor?.frame = NSRect(x: 0, y: 0, width: 420, height: 200)
                var configurationEditor: NSView?
                if statisticsYearsPreview || statisticsMonthsPreview {
                    let content = previewHost(rootView: StatisticsPage(store: dashboardModel.usageStore, range: .all)
                        .padding(SettingsStyle.pagePadding)
                        .frame(width: (windowController.window?.contentView?.bounds.width ?? 1120) - SettingsStyle.sidebarWidth - 1)
                        .fixedSize(horizontal: false, vertical: true)
                        .background(SettingsStyle.pageBackground))
                    content.frame.size = content.fittingSize
                    configurationEditor = content
                } else if importFailureDetailsPreview, let notice = dashboardModel.actionNotices.first {
                    let content = previewHost(rootView: ActionNoticeBanner(notice: notice,
                        count: dashboardModel.actionNotices.count, onDismiss: {}, onNext: {}, onRecovery: { _ in },
                        onCopy: {}, initiallyExpanded: true)
                        .padding(24)
                        .frame(width: 468)
                        .background(SettingsStyle.pageBackground))
                    content.frame.size = content.fittingSize
                    configurationEditor = content
                } else if deletionPreview {
                    let target = DeletionTarget.phrase(dashboardModel.phrases[0].id)
                    let pending = PendingDeletion(target: target, name: dashboardModel.phrases[0].displayTitle,
                        impact: dashboardModel.deletionImpact(for: target))
                    let content = previewHost(rootView: DeletionConfirmationSheet(model: dashboardModel, pending: pending)
                        .background(Color(nsColor: .windowBackgroundColor)))
                    content.frame.size = content.fittingSize
                    configurationEditor = content
                }
                if configurationImportPreview {
                    var backup = dashboardModel.configurationBackup()
                    backup.phrases = Array(backup.phrases.prefix(3))
                    if let prepared = try? PreparedConfiguration(backup, remoteProfile: dashboardModel.remoteProfile) {
                        let preview = ConfigurationImportPreview(source: tr("RcHarness-配置备份.json", "RcHarness-backup.json"), isRecovery: false,
                            current: ConfigurationCounts(dashboardModel.configurationBackup()), prepared: prepared)
                        let content = previewHost(rootView: ConfigurationImportSheet(model: dashboardModel, preview: preview)
                            .background(Color(nsColor: .windowBackgroundColor)))
                        content.frame.size = content.fittingSize
                        configurationEditor = content
                    }
                }
                let pageView = shortcutsPreview ? shortcutOverview.renderView
                    : phrasePreview ? phrasePicker.renderView
                    : switcherPreview ? harnessSwitcher.renderView
                    : windowController.window?.contentView
                if let view: NSView = configurationEditor ?? nameEditor ?? voiceEditor ?? pageView {
                    view.layoutSubtreeIfNeeded()
                    if let bitmap = view.bitmapImageRepForCachingDisplay(in: view.bounds) {
                        view.cacheDisplay(in: view.bounds, to: bitmap)
                        if let data = bitmap.representation(using: .png, properties: [:]) {
                            try? data.write(to: directory.appendingPathComponent(filename + ".png"))
                        }
                    }
                }
                if macroEditorPreview {
                    try? dashboardModel.saveCustomMacroTag(name: tr("日常工作", "Work"))
                    try? dashboardModel.saveCustomMacroTag(name: tr("演示", "Demo"))
                    let manager = previewHost(rootView: MacroTagManagementSheet(model: dashboardModel)
                        .background(Color(nsColor: .windowBackgroundColor)))
                    manager.frame.size = manager.fittingSize
                    manager.layoutSubtreeIfNeeded()
                    if let bitmap = manager.bitmapImageRepForCachingDisplay(in: manager.bounds) {
                        manager.cacheDisplay(in: manager.bounds, to: bitmap)
                        if let data = bitmap.representation(using: .png, properties: [:]) {
                            try? data.write(to: directory.appendingPathComponent("macro-tag-management.png"))
                        }
                    }
                    for width in [636, 456, 240, 180] {
                        let tags = previewHost(rootView: MacroTagFilter(selection: .constant(Set(MacroTag.all.map(\.id))))
                            .frame(width: CGFloat(width))
                            .padding(SettingsStyle.pagePadding)
                            .background(Color(nsColor: .controlBackgroundColor)))
                        tags.frame.size = tags.fittingSize
                        tags.layoutSubtreeIfNeeded()
                        if let bitmap = tags.bitmapImageRepForCachingDisplay(in: tags.bounds) {
                            tags.cacheDisplay(in: tags.bounds, to: bitmap)
                            if let data = bitmap.representation(using: .png, properties: [:]) {
                                try? data.write(to: directory.appendingPathComponent("macro-tags-\(width).png"))
                            }
                        }
                    }
                    for tagID in ["chatgpt", "cursor", MacroTag.general.id] {
                        let picker = previewHost(rootView: MacroReferencePicker(
                            referenceID: .constant(dashboardModel.macros.first?.id.uuidString), tagIDs: .constant([tagID]), model: dashboardModel)
                            .padding(SettingsStyle.pagePadding)
                            .frame(width: 560)
                            .background(Color(nsColor: .controlBackgroundColor)))
                        picker.frame.size = picker.fittingSize
                        picker.layoutSubtreeIfNeeded()
                        if let bitmap = picker.bitmapImageRepForCachingDisplay(in: picker.bounds) {
                            picker.cacheDisplay(in: picker.bounds, to: bitmap)
                            if let data = bitmap.representation(using: .png, properties: [:]) {
                                try? data.write(to: directory.appendingPathComponent("macro-picker-" + tagID + ".png"))
                            }
                        }
                    }
                }
                if voiceEditorPreview {
                    // Export the same content used by the popover, including a
                    // constrained height to inspect the fixed action row.
                    for (name, mode, height, shortcut) in [
                        ("voice-keys-hold", VoiceTriggerMode.hold, VoiceShortcutPopoverLayout.height, dashboardModel.voiceHoldShortcut),
                        ("voice-keys-tap", .tap, VoiceShortcutPopoverLayout.height, VoiceShortcutChoice.pairs[6].shortcut),
                        ("voice-keys-compact", .tap, CGFloat(220), VoiceShortcutChoice.pairs[6].shortcut)
                    ] {
                        let panel = previewHost(rootView: VoiceShortcutSelectionPanel(mode: mode, shortcut: shortcut,
                            height: height, onCancel: {}, onConfirm: { _ in })
                            .background(Color(nsColor: .windowBackgroundColor)))
                        panel.frame = NSRect(x: 0, y: 0, width: VoiceShortcutPopoverLayout.width, height: height)
                        panel.layoutSubtreeIfNeeded()
                        if let bitmap = panel.bitmapImageRepForCachingDisplay(in: panel.bounds) {
                            panel.cacheDisplay(in: panel.bounds, to: bitmap)
                            if let data = bitmap.representation(using: .png, properties: [:]) {
                                try? data.write(to: directory.appendingPathComponent(name + ".png"))
                            }
                        }
                    }
                }
                if index < pages.count, pages[index] == .connection, CommandLine.arguments.contains("--mouse-mode") {
                    // The mouse panel is below the fold on the connection page.
                    if CommandLine.arguments.contains("--tap-to-click") {
                        var settings = dashboardModel.mouseSettings
                        settings.leftTap = .global
                        settings.rightTap = .center
                        dashboardModel.setMouseSettings(settings)
                    }
                    let panel = previewHost(rootView: MouseModePanel(model: dashboardModel)
                        .padding(SettingsStyle.pagePadding)
                        .frame(width: (windowController.window?.contentView?.bounds.width ?? 1120)
                            - SettingsStyle.sidebarWidth - 1 - 224 - SettingsStyle.Spacing.groups)
                        .fixedSize(horizontal: false, vertical: true)
                        .background(SettingsStyle.pageBackground))
                    panel.frame.size = panel.fittingSize
                    panel.layoutSubtreeIfNeeded()
                    if let bitmap = panel.bitmapImageRepForCachingDisplay(in: panel.bounds) {
                        panel.cacheDisplay(in: panel.bounds, to: bitmap)
                        try? bitmap.representation(using: .png, properties: [:])?.write(
                            to: directory.appendingPathComponent("mouse-mode-panel.png"))
                    }
                }
                if index < pages.count, pages[index] == .about {
                    // The general preferences sit below the window's initial scroll position.
                    // Export the complete page as well so every preference can be inspected.
                    let content = previewHost(rootView: AboutPage(model: dashboardModel)
                        .padding(SettingsStyle.pagePadding)
                        .frame(width: (windowController.window?.contentView?.bounds.width ?? 1120) - SettingsStyle.sidebarWidth - 1)
                        .fixedSize(horizontal: false, vertical: true)
                        .background(SettingsStyle.pageBackground))
                    content.frame.size = content.fittingSize
                    content.layoutSubtreeIfNeeded()
                    if let bitmap = content.bitmapImageRepForCachingDisplay(in: content.bounds) {
                        content.cacheDisplay(in: content.bounds, to: bitmap)
                        if let data = bitmap.representation(using: .png, properties: [:]) {
                            try? data.write(to: directory.appendingPathComponent("about-content.png"))
                        }
                    }
                    let feedback = previewHost(rootView: FeedbackSheet(model: dashboardModel,
                        endpoint: dashboardModel.themeMode == .dark ? AppInfo.website.appending(path: "api/feedback") : nil,
                        showsDiagnosticsInitially: true)
                        .background(Color(nsColor: .windowBackgroundColor)))
                    feedback.frame.size = feedback.fittingSize
                    feedback.layoutSubtreeIfNeeded()
                    if let bitmap = feedback.bitmapImageRepForCachingDisplay(in: feedback.bounds) {
                        feedback.cacheDisplay(in: feedback.bounds, to: bitmap)
                        if let data = bitmap.representation(using: .png, properties: [:]) {
                            try? data.write(to: directory.appendingPathComponent("feedback.png"))
                        }
                    }
                }
                render(index + 1)
            }
        }
        render(0)
        return true
    }

    /// Fixtures use only the renderer's isolated defaults suite. No hardware,
    /// permission requests, installation or synthesized events are involved.
    private func renderSetupPreviews(in directory: URL) {
        let preview = RemoteDashboardModel(mapping: .defaults, defaults: settingsDefaults)
        preview.bluetoothGranted = true
        preview.inputGranted = true
        preview.accessibilityGranted = true
        preview.microphoneGranted = true
        preview.isConnected = true
        if preview.remoteProfile.adapter == .siriRemote {
            preview.setSiriMicrophoneStatus(.liveReady)
        } else if preview.remoteProfile.supportsBLEVoice {
            preview.setVoice(status: tr("语音服务已连接", "Voice service connected"), ready: true, battery: nil)
        }
        preview.microphoneInstalled = true
        preview.microphoneComponentPresent = true
        preview.microphoneUpdateAvailable = false
        preview.outputUID = RemoteMicrophoneOutput.deviceUID
        preview.outputDevices = [RemoteAudioDevice(id: preview.outputUID, name: RemoteMicrophoneOutput.deviceName)]
        preview.setup.present()
        for step in preview.setup.steps {
            let content = NSHostingView(rootView: SetupView(model: preview, setup: preview.setup))
            content.appearance = NSApp.appearance
            content.frame = NSRect(origin: .zero, size: windowController.window?.contentView?.bounds.size ?? SettingsStyle.minimumWindowSize)
            content.layoutSubtreeIfNeeded()
            if let bitmap = content.bitmapImageRepForCachingDisplay(in: content.bounds) {
                content.cacheDisplay(in: content.bounds, to: bitmap)
                if let data = bitmap.representation(using: .png, properties: [:]) {
                    try? data.write(to: directory.appendingPathComponent("setup-" + step.rawValue + ".png"))
                }
            }
            _ = preview.setup.consumes(.dpadUp, pressed: true)
            preview.setup.toolConfigured = true
            if step == .test {
                preview.setup.observeVoice(.started)
                preview.setup.observeSamples(1600)
                preview.setup.observeVoice(.ended)
                preview.setup.transcriptConfirmed = true
            }
            preview.setup.advance(preview.setupReadiness)
        }
    }

    private func updateStatusItem() {
        DispatchQueue.main.async {
            let connection = self.hid.isConnected ? tr("遥控器已连接", "Remote connected") : tr("遥控器未连接", "Remote disconnected")
            let voice = self.voice.isReady ? tr(" · 语音已就绪", " · Voice ready") : ""
            let mode = self.dashboardModel?.mouseModeEnabled == true ? tr("鼠标模式", "Mouse mode")
                : (self.mode == .mapping ? tr("映射模式", "Mapping mode") : tr("原生模式", "Native mode"))
            let description = "\(AppInfo.displayName) · \(connection)\(voice) · \(mode)"
            self.statusItem.button?.toolTip = description
            self.statusItem.button?.setAccessibilityHelp(description)
        }
    }
}

@MainActor
final class DashboardWindowController: NSWindowController, NSWindowDelegate {
    var onWindowClose: (() -> Void)?
    private let model: RemoteDashboardModel

    init(model: RemoteDashboardModel) {
        self.model = model
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1120, height: 820),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        window.title = AppInfo.displayName
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.titlebarSeparatorStyle = .none
        window.center()
        window.isReleasedWhenClosed = false
        window.contentMinSize = SettingsStyle.minimumWindowSize
        super.init(window: window)
        window.delegate = self
        // TextField and TextEditor use different AppKit editing notifications.
        for name in [NSControl.textDidEndEditingNotification, NSText.didEndEditingNotification] {
            NotificationCenter.default.addObserver(self, selector: #selector(editorDidEndEditing(_:)), name: name, object: nil)
        }
        let hostingView = NSHostingView(rootView: HarnessRootView(model: model, setup: model.setup))
        hostingView.translatesAutoresizingMaskIntoConstraints = false
        window.contentView = hostingView
        NSLayoutConstraint.activate([
            hostingView.leadingAnchor.constraint(equalTo: window.contentView!.leadingAnchor),
            hostingView.trailingAnchor.constraint(equalTo: window.contentView!.trailingAnchor),
            hostingView.topAnchor.constraint(equalTo: window.contentView!.topAnchor),
            hostingView.bottomAnchor.constraint(equalTo: window.contentView!.bottomAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    @objc private func editorDidEndEditing(_ notification: Notification) {
        guard let view = notification.object as? NSView, view.window === window else { return }
        model.flushPendingWrites()
    }

    func windowDidResignKey(_ notification: Notification) { model.flushPendingWrites() }

    func windowWillClose(_ notification: Notification) {
        model.setup.pause()
        model.flushPendingWrites()
        onWindowClose?()
    }
}
