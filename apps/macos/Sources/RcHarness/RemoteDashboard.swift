import AppKit
import ApplicationServices
import AVFoundation
import CoreBluetooth
import ServiceManagement
import SwiftUI

/// Settings and dashboard state. Profiles own their mappings; shared buttons
/// are overlaid only when resolving the effective mapping for the device.
/// High-frequency state lives in `live` and `usageStore`, so a button press
/// re-renders only the views that show it.
@MainActor
final class RemoteDashboardModel: ObservableObject {
    let updates: AppUpdateModel
    let setup: SetupFlow
    @Published var page: SettingsPage = .mapping {
        didSet {
            guard page != oldValue else { return }
            if oldValue == .connection { siriService.cancelInstallation() }
            flushPendingWrites()
        }
    }
    @Published private(set) var permissionsNavigationRequest: UUID?
    @Published private(set) var noticeNavigationRequest: ActionNotice.NavigationRequest?
    @Published var isConnected = false {
        didSet {
            guard oldValue && !isConnected else { return }
            setup.resetEvidence()
            setup.goBack(to: .remote)
        }
    }
    @Published private(set) var connectedRemoteProfileIDs: Set<String> = []
    @Published var operationMode: ControllerOperationMode = .mapping
    @Published var mouseModeEnabled = false
    @Published private(set) var mouseSettings = RemoteMouseSettings()
    @Published private var voiceStatusMessage = "遥控器麦克风未连接"
    var voiceStatus: String {
        remoteProfile.adapter == .siriRemote ? siriMicrophoneStatus.detail : localizedVoiceStatus(voiceStatusMessage)
    }
    @Published private(set) var siriMicrophoneStatus = SiriMicrophoneStatus.disabled
    @Published var pausedSiriProfile: RemoteProfile?
    private var siriAudio: SiriAudioSettings
    private var applyingAudioSettings = false
    var canRestoreSiriAudio: Bool {
        remoteProfile.adapter == .siriRemote && siriAudio.backup != nil && siriAudio.backup != siriAudio.current
    }
    lazy var siriService = SiriServiceRegistration()
    var siriMicrophoneAuthorizing: Bool { siriMicrophoneStatus.authorizing }
    @Published var voiceReady = false {
        didSet { if oldValue && !voiceReady { setup.resetVoiceTest() } }
    }
    var voiceDiagnostics = ""
    @Published var isStreaming = false
    @Published var audioOutputState: RemoteAudioOutputState = .idle {
        didSet {
            switch audioOutputState {
            case .failed(let message):
                setup.resetVoiceTest()
                postNotice(message, level: .error, recoveryAction: .connection, source: .audioOutput)
            case .streaming:
                resolveNotices(from: .audioOutput)
            default: break // Cancellation/idle does not prove that the fault is fixed.
            }
        }
    }
    // BLE may report the battery before HID connects or while HID is reconnecting.
    @Published private var reportedBatteryLevel: Float?
    var batteryLevel: Float? { isConnected ? reportedBatteryLevel : nil }
    @Published var microphoneInstalled = false
    /// The HAL plug-in exists on disk (it may not be loaded until coreaudiod restarts).
    @Published var microphoneComponentPresent = false
    @Published var microphoneUpdateAvailable = false
    // The installed HAL plug-in is shared by all remote profiles.
    var shouldSynchronizeMicrophoneOnLaunch: Bool {
        microphoneComponentPresent && microphoneUpdateAvailable
    }
    @Published var microphoneOperationInProgress = false
    @Published private(set) var globalButtons: GlobalButtonSettings {
        didSet {
            guard !isCommittingConfiguration else { return }
            if !isRestoringRemoteConfiguration {
                let normalized = mouseSettings.normalized(for: remoteProfile, globals: globalButtons)
                if normalized != mouseSettings { mouseSettings = normalized }
            }
            settingsWrites.save(globalButtons, SettingsKeys.Stored.globalButtons)
            persistRemoteKeyConfiguration()
            if !isRestoringRemoteConfiguration { onMappingChange?(runtimeMapping) }
        }
    }
    @Published var mapping: RemoteMapping
    @Published private(set) var actionNotices: [ActionNotice] = []
    var actionMessage: String { actionNotices.first?.message ?? "" }
    var actionOpensPermissions: Bool { actionNotices.first?.recoveryAction == .permissions }
    private let settingsWrites: SettingsWriteBuffer
    private let noticeSchedule: RemoteVoiceSessionController.Scheduler
    private var noticeDismissals: [UUID: DispatchWorkItem] = [:]
    @Published var pendingConfigurationImport: ConfigurationImportPreview?
    @Published private(set) var configurationRecoveryDate: Date?
    @Published var pendingDeletion: PendingDeletion?
    @Published var deletionUndoStack: [DeletedConfigurationObject] = []
    @Published var selectedInput: ControllerInput = .buttonA
    @Published var selectedTrigger: ButtonTrigger = .single
    @Published var editorVisible = false
    @Published var feedbackVisible = false
    var hasPendingMacroEdit = false
    var macroBindingRequest: UUID?
    /// Only the selected remote's schemes are exposed to editors and pickers.
    @Published private(set) var profiles: [SavedKeyProfile] {
        didSet {
            guard !isCommittingConfiguration else { return }
            settingsWrites.save(profiles, SettingsKeys.Stored.profiles)
            persistRemoteKeyConfiguration()
        }
    }
    @Published private(set) var macros: [SavedMacro] {
        didSet {
            macroIndex = nil
            nestingExclusions = nil
            guard !isCommittingConfiguration else { return }
            settingsWrites.debounce(SettingsKeys.Stored.macros) { [weak self] in self?.macros ?? [] }
        }
    }
    @Published private(set) var customMacroTags: [MacroTag]
    var macroTags: [MacroTag] { MacroTag.all + customMacroTags }
    @Published var phrases: [SavedPhrase] {
        didSet {
            phraseIndex = nil
            guard !isCommittingConfiguration else { return }
            settingsWrites.debounce(SettingsKeys.Stored.phrases) { [weak self] in self?.phrases ?? [] }
        }
    }
    @Published var phraseAssignments: PhraseAssignments {
        didSet { if !isCommittingConfiguration { settingsWrites.save(phraseAssignments, SettingsKeys.Stored.phraseAssignments) } }
    }
    @Published private(set) var harnesses: [HarnessConfiguration] {
        didSet {
            guard !isCommittingConfiguration else { return }
            settingsWrites.save(harnesses, SettingsKeys.Stored.harnesses)
            persistRemoteKeyConfiguration()
            if !isRestoringRemoteConfiguration {
                resolveRuntimeProfile()
                onHarnessesChange?()
            }
        }
    }
    // The persisted selection belongs to the editor. Foreground matching must
    // never change the target of an open draft or restore a previous session's focus.
    @Published private(set) var selectedHarnessID: String? {
        didSet {
            guard !isCommittingConfiguration, selectedHarnessID != oldValue else { return }
            defaults.set(selectedHarnessID, forKey: SettingsKeys.selectedHarnessID)
            persistRemoteKeyConfiguration()
        }
    }
    @Published private(set) var selectedProfileID: UUID? {
        didSet {
            guard !isCommittingConfiguration, selectedProfileID != oldValue else { return }
            defaults.set(selectedProfileID?.uuidString, forKey: SettingsKeys.selectedProfileID)
            persistRemoteKeyConfiguration()
        }
    }
    @Published private(set) var defaultProfileID = SavedKeyProfile.defaultID
    private struct RuntimeSelection: Equatable {
        let harnessID: String?
        let profileID: UUID
    }
    private var foregroundPath: String?
    private var foregroundBundleID: String?
    @Published private var runtimeSelection: RuntimeSelection?
    var runtimeHarnessID: String? { runtimeSelection?.harnessID }
    var runtimeProfileID: UUID? { runtimeSelection?.profileID }
    @Published var outputDevices: [RemoteAudioDevice] = []
    @Published var outputUID: String {
        didSet {
            if outputUID != oldValue { setup.resetVoiceTest() }
            stopTestTone()
            guard !applyingAudioSettings else { return }
            if remoteProfile.adapter == .siriRemote {
                siriAudio.current.outputUID = outputUID
                siriAudio.persist(for: remoteProfile, defaults: defaults)
            } else {
                defaults.set(outputUID, forKey: SettingsKeys.outputUID)
            }
            onAudioChange?()
        }
    }
    @Published var gain: Double {
        didSet {
            let normalized = gain.isFinite ? min(24, max(0, gain)) : 0
            // Only write back when normalization is needed. An unconditional
            // self-assignment here re-enters didSet forever and exhausts the
            // main thread stack when the slider changes.
            if gain != normalized {
                gain = normalized
                return
            }
            guard !applyingAudioSettings else { return }
            if remoteProfile.adapter == .siriRemote {
                siriAudio.current.gain = gain
                siriAudio.persist(for: remoteProfile, defaults: defaults)
            } else {
                defaults.set(gain, forKey: SettingsKeys.gain)
            }
            onGainChange?(gain)
        }
    }
    /// When enabled, the target voice tool uses the remote's virtual microphone.
    /// Disabling it leaves microphone capture to the target tool.
    @Published private var prefersRemoteMicrophone: Bool
    var useRemoteMicrophone: Bool {
        get { remoteProfile.adapter == .siriRemote || (remoteProfile.supportsBLEVoice && prefersRemoteMicrophone) }
        set {
            guard updateMicrophonePreference(newValue) else { return }
            let normalized = globalButtons.normalized(for: remoteProfile, voiceTapAvailable: voiceTapAvailable)
            if normalized != globalButtons { globalButtons = normalized }
            onVoiceTriggerChange?()
        }
    }
    private func updateMicrophonePreference(_ enabled: Bool) -> Bool {
        guard remoteProfile.supportsBLEVoice, enabled != prefersRemoteMicrophone else { return false }
        prefersRemoteMicrophone = enabled
        defaults.set(enabled, forKey: SettingsKeys.useRemoteMicrophone)
        setup.usesRemoteMicrophone = enabled
        return true
    }
    var requiresBluetoothPermission: Bool {
        // G10 sends the voice key over HID. Only its microphone needs CoreBluetooth.
        remoteProfile.supportsBLEVoice && (remoteProfile.adapter != .g10sProBT || useRemoteMicrophone)
    }
    var voiceTapAvailable: Bool {
        remoteProfile.voiceTapAvailable(usingRemoteMicrophone: useRemoteMicrophone)
    }
    var voiceTarget: VoiceKeyTarget {
        get { globalButtons.voiceTarget }
        set {
            var settings = globalButtons
            settings.voiceTarget = newValue
            setGlobalButtons(settings)
        }
    }
    var voiceFnTap: Bool {
        get { remoteProfile.supportsVoiceTap && globalButtons.voiceFnTap }
        set {
            var settings = globalButtons
            settings.voiceFnTap = newValue
            let normalized = settings.normalized(for: remoteProfile, voiceTapAvailable: voiceTapAvailable)
            guard normalized != globalButtons else { return }
            globalButtons = normalized
            onVoiceTriggerChange?()
        }
    }
    var voiceMode: VoiceTriggerMode {
        get { voiceTapAvailable ? (globalButtons.voiceMode ?? .hold) : .hold }
        set {
            var settings = globalButtons
            settings.voiceMode = newValue
            setGlobalButtons(settings.normalized(for: remoteProfile, voiceTapAvailable: voiceTapAvailable))
        }
    }
    var voiceHoldShortcut: RecordedShortcut {
        get { globalButtons.holdShortcut }
        set { update(ButtonMapping(action: .recordedShortcut, shortcut: newValue), for: .options, trigger: .single) }
    }
    var voiceTapShortcut: RecordedShortcut {
        get { globalButtons.voiceTapShortcut ?? .voiceTapDefault }
        set {
            var settings = globalButtons
            settings.voiceTapShortcut = newValue
            setGlobalButtons(settings)
        }
    }
    @Published var showDockIcon: Bool { didSet { defaults.set(showDockIcon, forKey: SettingsKeys.showDockIcon); NSApp.setActivationPolicy(showDockIcon ? .regular : .accessory) } }
    @Published var showKeyProfilePrefix: Bool { didSet { defaults.set(showKeyProfilePrefix, forKey: SettingsKeys.showKeyProfilePrefix) } }
    @Published var openAtLaunch: Bool { didSet { defaults.set(openAtLaunch, forKey: SettingsKeys.openAtLaunch) } }
    @Published var appLanguage: AppLanguage {
        didSet {
            defaults.set(appLanguage.rawValue, forKey: SettingsKeys.appLanguage)
            appLanguage.apply()
            onLanguageChange?()
        }
    }
    @Published var themeMode: AppThemeMode {
        didSet {
            defaults.set(themeMode.rawValue, forKey: SettingsKeys.themeMode)
            onThemeModeChange?(themeMode)
        }
    }
    @Published var colorMode: AppColorMode {
        didSet { defaults.set(colorMode.rawValue, forKey: SettingsKeys.colorMode) }
    }
    @Published private(set) var loginEnabled = false
    @Published var inputGranted = false {
        didSet { if !inputGranted { setup.resetVoiceTest() } }
    }
    @Published var accessibilityGranted = false {
        didSet { if !accessibilityGranted { setup.resetVoiceTest() } }
    }
    @Published var microphoneGranted = false {
        didSet { if useRemoteMicrophone && !microphoneGranted { setup.resetVoiceTest() } }
    }
    @Published var bluetoothGranted = false {
        didSet { if requiresBluetoothPermission && !bluetoothGranted { setup.resetVoiceTest() } }
    }

    let live = RemoteLiveStatus()
    let usageStore: UsageStore
    var pressedInputs: Set<ControllerInput> { live.pressedInputs }

    private var voiceStartedAt: TimeInterval?
    private let monotonicTime: () -> TimeInterval
    private var testOutput: RemoteMicrophoneOutput?
    let defaults: UserDefaults
    @Published private(set) var remoteProfile: RemoteProfile
    let availableRemoteProfiles: [RemoteProfile]
    private var deviceObserver: NSObjectProtocol?
    private var remoteKeyConfigurations: [String: RemoteKeyConfiguration] = [:]
    private var isRestoringRemoteConfiguration = true
    private var isCommittingConfiguration = false
    private var isUpdatingKeySelection = false

    var onMappingChange: ((RemoteMapping) -> Void)?
    var onHarnessesChange: (() -> Void)?
    var onInstallMicrophone: (() -> Void)?
    var onUninstallMicrophone: (() -> Void)?
    var onRescan: (() -> Void)?
    var onToggleMode: (() -> Void)?
    var onSetMouseMode: ((Bool) -> Void)?
    var onAudioChange: (() -> Void)?
    var onGainChange: ((Double) -> Void)?
    var onSiriMicrophoneDisable: (() -> Void)?
    var onSiriLiveEnable: (() -> Void)?
    var onSiriVoicePermissionLoss: (() -> Void)?
    var onEndPausedSiriLive: (() -> Void)?
    var onVoiceTriggerChange: (() -> Void)?
    var onRemoteProfileChange: ((RemoteProfile) -> Void)?
    var onLanguageChange: (() -> Void)?
    var onThemeModeChange: ((AppThemeMode) -> Void)?

    /// - Parameter mapping: used only on first launch, as the default profile's mapping.
    init(mapping: RemoteMapping, defaults: UserDefaults = .standard, remoteProfile: RemoteProfile = RemoteProfiles.xiaomiRC003,
         availableRemoteProfiles: [RemoteProfile] = RemoteProfiles.all,
         monotonicTime: @escaping () -> TimeInterval = { ProcessInfo.processInfo.systemUptime },
         noticeSchedule: @escaping RemoteVoiceSessionController.Scheduler = RemoteVoiceSessionController.mainQueue,
         settingsSchedule: @escaping RemoteVoiceSessionController.Scheduler = RemoteVoiceSessionController.mainQueue) {
        self.defaults = defaults
        self.updates = AppUpdateModel(defaults: defaults)
        self.setup = SetupFlow(defaults: defaults)
        self.monotonicTime = monotonicTime
        self.noticeSchedule = noticeSchedule
        self.settingsWrites = SettingsWriteBuffer(defaults: defaults, schedule: settingsSchedule)
        self.availableRemoteProfiles = availableRemoteProfiles.contains(where: { $0.id == remoteProfile.id })
            ? availableRemoteProfiles : [remoteProfile] + availableRemoteProfiles
        let remoteProfile = self.availableRemoteProfiles.first { $0.id == defaults.string(forKey: SettingsKeys.selectedRemoteProfileID) } ?? remoteProfile
        self.remoteProfile = remoteProfile
        self.mapping = mapping
        globalButtons = .defaults(for: remoteProfile)
        // Configurations saved before profiles owned the default mapping kept it separately.
        let reader = SettingsStorage.Reader(defaults: defaults)
        let legacyDefaultMapping = reader.load(RemoteMapping.self, SettingsKeys.Stored.legacyBaseMapping) ?? mapping
        profiles = reader.load([SavedKeyProfile].self, SettingsKeys.Stored.profiles) ?? []
        customMacroTags = reader.load([MacroTag].self, SettingsKeys.Stored.customMacroTags) ?? []
        macros = SavedMacro.normalizingNames(in: reader.load([SavedMacro].self, SettingsKeys.Stored.macros) ?? [])
        phrases = reader.load([SavedPhrase].self, SettingsKeys.Stored.phrases) ?? []
        phraseAssignments = reader.load(PhraseAssignments.self, SettingsKeys.Stored.phraseAssignments) ?? PhraseAssignments()
        usageStore = UsageStore(defaults: defaults)
        harnesses = reader.load([HarnessConfiguration].self, SettingsKeys.Stored.harnesses) ?? HarnessConfiguration.defaults
        selectedHarnessID = defaults.string(forKey: SettingsKeys.selectedHarnessID)
        let audio = SiriAudioSettings.load(for: remoteProfile, defaults: defaults)
        siriAudio = audio
        gain = audio.current.gain
        prefersRemoteMicrophone = defaults.object(forKey: SettingsKeys.useRemoteMicrophone) as? Bool ?? true
        outputUID = audio.current.outputUID
        showDockIcon = defaults.object(forKey: SettingsKeys.showDockIcon) as? Bool ?? true
        showKeyProfilePrefix = defaults.bool(forKey: SettingsKeys.showKeyProfilePrefix)
        openAtLaunch = defaults.object(forKey: SettingsKeys.openAtLaunch) as? Bool ?? true
        appLanguage = AppLanguage(preference: defaults.string(forKey: SettingsKeys.appLanguage))
        themeMode = defaults.string(forKey: SettingsKeys.themeMode).flatMap(AppThemeMode.init(rawValue:)) ?? .system
        colorMode = AppColorMode.resolve(defaults.string(forKey: SettingsKeys.colorMode))
        selectedProfileID = defaults.string(forKey: SettingsKeys.selectedProfileID).flatMap(UUID.init(uuidString:))
        setup.configure(for: remoteProfile, useRemoteMicrophone: useRemoteMicrophone)
        defaults.set(prefersRemoteMicrophone, forKey: SettingsKeys.useRemoteMicrophone)
        let legacyBindings = defaults.integer(forKey: SettingsKeys.profileBindingsVersion) < 2
        let hasSavedConfiguration = reader.contains(SettingsKeys.Stored.harnesses)
            || reader.contains(SettingsKeys.Stored.profiles)
        // Detect legacy settings before normalization writes the initial profiles.
        let hasLegacyGlobalSettings = hasSavedConfiguration || legacyDefaultMapping != .defaults
            || reader.contains(SettingsKeys.Stored.legacyBaseMapping)
            || RemoteProfiles.all.contains { reader.contains(SettingsKeys.Stored.legacyMapping(profileID: $0.id)) }
            || defaults.object(forKey: SettingsKeys.voiceFnTap) != nil
        settingsWrites.batch {
            let version = reader.load(Int.self, SettingsKeys.Stored.macroPresetsVersion)
                ?? defaults.integer(forKey: SettingsKeys.macroPresetsVersion)
            initializeDefaultMacros(version: version)
            initializeDefaultPhrases()
            let saved = reader.load([String: RemoteKeyConfiguration].self, SettingsKeys.Stored.remoteKeyConfigurations)
            remoteKeyConfigurations = RemoteKeyConfiguration.normalized(saved ?? [:])
            let remoteConfiguration = remoteKeyConfigurations[remoteProfile.id]
            if remoteConfiguration != nil || !remoteKeyConfigurations.isEmpty {
                restoreRemoteKeyConfiguration(remoteConfiguration)
            }
            normalizeProfiles(migrateLegacy: remoteKeyConfigurations.isEmpty && legacyBindings && hasSavedConfiguration,
                              defaultMapping: remoteKeyConfigurations.isEmpty && hasLegacyGlobalSettings
                                  ? legacyDefaultMapping : .defaults(for: remoteProfile, macros: macros))
            var savedGlobals = remoteConfiguration?.globalButtons
                ?? (!remoteKeyConfigurations.isEmpty ? .defaults(for: remoteProfile) : reader.load(GlobalButtonSettings.self, SettingsKeys.Stored.globalButtons))
            if remoteKeyConfigurations.isEmpty && remoteProfile.adapter == .g10sProBT {
                savedGlobals?.migrateG10Home(for: remoteProfile, profiles: &profiles)
            }
            restoreKeySelection()
            let globals = savedGlobals
                ?? (hasLegacyGlobalSettings
                    ? .migrating(self.mapping, voiceFnTap: defaults.bool(forKey: SettingsKeys.voiceFnTap))
                    : .defaults(for: remoteProfile))
            globalButtons = globals.normalized(for: remoteProfile, voiceTapAvailable: voiceTapAvailable)
            mouseSettings = mouseSettings.normalized(for: remoteProfile, globals: globalButtons)
            isRestoringRemoteConfiguration = false
            settingsWrites.save(globalButtons, SettingsKeys.Stored.globalButtons)
            persistProfileConfiguration()
            settingsWrites.save(macros, SettingsKeys.Stored.macros)
        }
        configurationRecoveryDate = SettingsStorage.configurationRecovery(defaults: defaults)?.date
    }

    /// Only the live dashboard reads host permissions and tracks CoreAudio changes.
    /// Previews and isolated settings models supply their own state.
    func startMonitoringSystemState() {
        guard deviceObserver == nil else { return }
        refreshPermissions()
        deviceObserver = NotificationCenter.default.addObserver(
            forName: .rcHarnessAudioDevicesChanged, object: nil, queue: .main
        ) { [weak self] _ in MainActor.assumeIsolated { self?.refreshDevices() } }
    }

    deinit {
        noticeDismissals.values.forEach { $0.cancel() }
        if let deviceObserver { NotificationCenter.default.removeObserver(deviceObserver) }
    }

    /// Flush before editor focus loss, window close, application exit or sleep.
    func flushPendingWrites() {
        settingsWrites.flush()
        usageStore.flush()
    }

    func setConnected(_ connected: Bool) {
        isConnected = connected
        if !connected {
            if remoteProfile.adapter == .siriRemote { siriService.cancelInstallation() }
            if remoteProfile.usesAccessoryBattery { reportedBatteryLevel = nil }
            live.pressedInputs.removeAll()
            setStreaming(false)
        }
    }

    func setConnectedRemoteProfiles(_ ids: Set<String>) {
        let supported = ids.intersection(availableRemoteProfiles.map(\.id))
        if connectedRemoteProfileIDs != supported { connectedRemoteProfileIDs = supported }
    }

    func isRemoteConnected(_ profile: RemoteProfile) -> Bool {
        profile.id == remoteProfile.id ? isConnected : connectedRemoteProfileIDs.contains(profile.id)
    }

    func selectRemoteProfile(_ id: String) {
        guard let profile = availableRemoteProfiles.first(where: { $0.id == id }),
              profile.id != remoteProfile.id else { return }
        let switchingAudio = remoteProfile.adapter == .siriRemote || profile.adapter == .siriRemote
        if remoteProfile.adapter == .siriRemote {
            siriService.reset()
            if siriAudio.active { finishSiriAudio(restore: siriMicrophoneAuthorizing) }
        }
        setup.resetEvidence()
        cancelConfigurationImport()
        stopTestTone()
        editorVisible = false
        setConnected(false)
        siriMicrophoneStatus = .disabled
        setVoice(status: "遥控器麦克风未连接", ready: false, battery: nil)
        voiceDiagnostics = ""
        settingsWrites.batch {
            persistRemoteKeyConfiguration()
            isRestoringRemoteConfiguration = true
            remoteProfile = profile
            if switchingAudio {
                siriAudio = SiriAudioSettings.load(for: profile, defaults: defaults)
                applySiriAudio()
            }
            setup.configure(for: profile, useRemoteMicrophone: useRemoteMicrophone)
            restoreRemoteKeyConfiguration(remoteKeyConfigurations[profile.id])
            normalizeProfiles(migrateLegacy: false, defaultMapping: .defaults(for: profile, macros: macros))
            restoreKeySelection()
            globalButtons = globalButtons.normalized(for: profile, voiceTapAvailable: voiceTapAvailable)
            isRestoringRemoteConfiguration = false
            if !profile.macOSInputs.contains(selectedInput) { selectedInput = .buttonA }
            defaults.set(profile.id, forKey: SettingsKeys.selectedRemoteProfileID)
            // The legacy unscoped key must not be reused after a profile switch;
            // profile-scoped keys retain each model's remembered peripheral.
            defaults.removeObject(forKey: SettingsKeys.voicePeripheralUUID)
            persistProfileConfiguration()
        }
        resolveRuntimeProfile(forceNotification: true)
        onRemoteProfileChange?(profile)
        onHarnessesChange?()
    }
    func setInput(_ input: ControllerInput, pressed: Bool) {
        if pressed {
            if live.pressedInputs.insert(input).inserted { usageStore.record(input) }
            // Assign only on change: every @Published write re-renders the dashboard.
            if !editorVisible, selectedInput != input { selectedInput = input }
        } else {
            live.pressedInputs.remove(input)
        }
    }
    private func applySiriAudio() {
        applyingAudioSettings = true
        defer { applyingAudioSettings = false }
        if outputUID != siriAudio.current.outputUID { outputUID = siriAudio.current.outputUID }
        if gain != siriAudio.current.gain { gain = siriAudio.current.gain }
    }

    private func finishSiriAudio(restore: Bool) {
        if restore {
            siriAudio.restore()
            applySiriAudio()
        } else {
            siriAudio.commit()
        }
        siriAudio.persist(for: remoteProfile, defaults: defaults)
    }

    func restoreSiriAudio() {
        guard canRestoreSiriAudio, !siriMicrophoneAuthorizing, !voiceReady, !siriService.clearing else { return }
        objectWillChange.send()
        finishSiriAudio(restore: true)
    }

    func removeSiriService() {
        guard remoteProfile.adapter == .siriRemote else { return }
        siriService.cancel()
        if siriMicrophoneAuthorizing || voiceReady { onSiriMicrophoneDisable?() }
        guard !siriMicrophoneAuthorizing, !voiceReady else { return }
        siriService.changeRegistration(for: remoteProfile, install: false)
    }

    func setSiriMicrophoneStatus(_ status: SiriMicrophoneStatus) {
        guard remoteProfile.adapter == .siriRemote else { return }
        switch status {
        case .checking, .liveReady:
            siriAudio.begin()
            siriAudio.persist(for: remoteProfile, defaults: defaults)
        case .disabled:
            if siriAudio.active { finishSiriAudio(restore: siriMicrophoneAuthorizing) }
        case .needsConfirmation, .authorizationFailed, .audioFailed, .cancelled:
            if siriMicrophoneAuthorizing || siriMicrophoneStatus == .liveReady {
                siriService.waitForLiveRestore(ifPending: true)
            }
            if siriAudio.active { finishSiriAudio(restore: true) }
        default: break
        }
        siriMicrophoneStatus = status
        setVoiceReady(status == .liveReady)
    }

    func setAccessoryBatteryLevel(_ level: Float?, for profile: RemoteProfile) {
        guard profile.id == remoteProfile.id, remoteProfile.usesAccessoryBattery,
              isConnected, reportedBatteryLevel != level else { return }
        reportedBatteryLevel = level
    }

    func setVoice(status: String, ready: Bool, battery: Float?) {
        if voiceStatusMessage != status { voiceStatusMessage = status }
        setVoiceReady(ready)
        // A G10 voice status change must not overwrite the accessory battery.
        if !remoteProfile.usesAccessoryBattery, reportedBatteryLevel != battery { reportedBatteryLevel = battery }
    }

    private func setVoiceReady(_ ready: Bool) {
        if voiceReady != ready { voiceReady = ready }
        if ready { resolveNotices(from: .voiceConnection) }
    }
    func observeSiriRemoteSamples(_ count: Int) {
        guard remoteProfile.adapter == .siriRemote, count > 0 else { return }
        resolveNotices(from: .voiceConnection)
        setup.observeSamples(count)
    }
    func setStreaming(_ active: Bool) {
        if active, !isStreaming { voiceStartedAt = monotonicTime() }
        if !active, let start = voiceStartedAt {
            usageStore.recordVoice(seconds: monotonicTime() - start)
            voiceStartedAt = nil
        }
        if isStreaming != active { isStreaming = active }
    }
    var audioBusy: Bool {
        if isStreaming || microphoneOperationInProgress { return true }
        return audioOutputState == .preparing || audioOutputState == .streaming || audioOutputState == .draining
    }
    var selectedOutputAvailable: Bool {
        outputDevices.contains { $0.id == outputUID }
    }
    var audioOutputDescription: String {
        switch audioOutputState {
        case .preparing: tr("正在准备音频设备", "Preparing audio device")
        case .streaming: tr("正在传输语音", "Streaming audio")
        case .draining: tr("正在输出尾音", "Finishing playback")
        case .failed: tr("输出失败", "Output failed")
        case .idle: selectedOutputAvailable ? tr("设备可用", "Device available") : tr("等待音频设备", "Waiting for audio device")
        }
    }
    /// Preview the editor's target with global and voice overrides.
    var effectiveMapping: RemoteMapping { globalButtons.applying(to: mapping, profile: remoteProfile, voiceTapAvailable: voiceTapAvailable) }

    private var runtimeProfile: SavedKeyProfile? {
        profiles.first { $0.id == runtimeProfileID }
    }

    /// Unknown foreground keeps only global buttons and voice available.
    var runtimeMapping: RemoteMapping {
        globalButtons.applying(to: runtimeProfile?.mapping ?? RemoteMapping(buttons: [:]),
                               profile: remoteProfile, voiceTapAvailable: voiceTapAvailable)
    }

    var runtimeMappingName: String {
        runtimeProfile.map(profileDisplayName) ?? tr("未识别前台应用", "Foreground app unknown")
    }

    func isGlobalInput(_ input: ControllerInput) -> Bool {
        let key = remoteProfile.physicalInput(for: input)
        return globalButtons.buttons.contains { $0.input == key }
    }

    func setMouseSettings(_ settings: RemoteMouseSettings) {
        let normalized = settings.normalized(for: remoteProfile, globals: globalButtons)
        guard mouseSettings != normalized else { return }
        mouseSettings = normalized
        persistRemoteKeyConfiguration()
    }

    func setGlobalInput(_ input: ControllerInput) {
        setGlobalInput(input, at: 0)
    }

    func globalInputChoices(at index: Int) -> [ControllerInput] {
        let assignedElsewhere = Set(globalButtons.buttons.enumerated().compactMap { offset, button in
            offset == index ? nil : button.input
        })
        return remoteProfile.physicalInputs.filter { $0 != .options && !assignedElsewhere.contains($0) }
    }

    func setGlobalInput(_ input: ControllerInput?, at index: Int) {
        guard globalButtons.buttons.indices.contains(index) else { return }
        guard index > 0 || input != nil else { return }
        if let input {
            guard input != .options, remoteProfile.physicalInputs.contains(input),
                  !globalButtons.buttons.enumerated().contains(where: { $0.offset != index && $0.element.input == input }) else { return }
        }
        var settings = globalButtons
        settings.buttons[index].input = input
        globalButtons = settings.normalized(for: remoteProfile, voiceTapAvailable: voiceTapAvailable)
    }

    func addGlobalButton() {
        var settings = globalButtons
        settings.buttons.append(GlobalButtonEntry())
        globalButtons = settings
    }

    func removeGlobalButton(at index: Int) {
        guard index >= GlobalButtonSettings.requiredButtonCount,
              globalButtons.buttons.indices.contains(index) else { return }
        var settings = globalButtons
        settings.buttons.remove(at: index)
        globalButtons = settings.normalized(for: remoteProfile, voiceTapAvailable: voiceTapAvailable)
    }

    func setGlobalButtons(_ settings: GlobalButtonSettings, useRemoteMicrophone: Bool? = nil) {
        // Normalize for the chosen source and notify the audio pipeline once.
        let sourceChanged = useRemoteMicrophone.map(updateMicrophonePreference) ?? false
        let normalized = settings.normalized(for: remoteProfile, voiceTapAvailable: voiceTapAvailable)
        if normalized != globalButtons {
            setup.resetEvidence()
            globalButtons = normalized
        } else if !sourceChanged { return }
        onVoiceTriggerChange?()
    }

    func update(_ value: ButtonMapping, for input: ControllerInput, trigger: ButtonTrigger) {
        guard remoteProfile.supportedTriggers(for: input).contains(trigger) else { return }
        let key = remoteProfile.physicalInput(for: input)
        if input == .options {
            guard remoteProfile.supportsVoiceInput, trigger == .single, value.shortcutForVoice != nil else { return }
            if globalButtons.voice != value { setup.resetEvidence() }
            globalButtons.voice = value
        } else if let index = globalButtons.buttons.firstIndex(where: { $0.input == key }) {
            let target = MappingTarget(input: input, trigger: trigger)
            globalButtons.buttons[index][remoteProfile.physicalTrigger(for: target)] = value
        } else {
            mapping[input, trigger] = value
            persistMapping()
        }
    }
    func requestMacroBinding(_ id: UUID) {
        guard macros.contains(where: { $0.id == id && !$0.steps.isEmpty }) else { return }
        macroBindingRequest = id
        page = .mapping
    }

    func openMacroBindingEditor() {
        guard let input = remoteProfile.inputs.first(where: { $0 == .buttonA })
            ?? remoteProfile.inputs.first(where: { $0 != .options }) else {
            macroBindingRequest = nil
            return
        }
        openButtonEditor(input)
    }

    func openButtonEditor(_ input: ControllerInput, trigger: ButtonTrigger = .single) {
        guard remoteProfile.macOSInputs.contains(input) else { return }
        selectedInput = input
        let target = MappingTarget(input: input, trigger: trigger)
        selectedTrigger = remoteProfile.displayedTargets(for: input).contains(target) ? trigger : .single
        editorVisible = true
    }
    func saveMappingEditor(_ draft: MappingEditorDraft) -> Bool {
        guard draft.remoteProfile.id == remoteProfile.id,
              draft.isGlobal == isGlobalInput(draft.input),
              draft.input == .options || draft.isGlobal || draft.profileID == selectedProfileID else {
            postNotice(tr("当前遥控器或按键方案已切换，请取消后重新编辑。", "The remote or profile changed. Cancel and edit again."), level: .warning)
            return false
        }
        if draft.hasIncompleteShortcut {
            postNotice(tr("请为选择了「录制的快捷键」的触发方式设置快捷键。", "Assign a shortcut to each trigger set to Recorded shortcut."), level: .warning)
            return false
        }
        settingsWrites.batch {
            if draft.input == .options {
                var settings = globalButtons
                if draft.voiceTarget != draft.originalVoiceTarget { settings.voiceTarget = draft.voiceTarget }
                if draft.voiceMode != draft.originalVoiceMode { settings.voiceMode = draft.voiceMode }
                if draft.voiceHoldShortcut != draft.originalVoiceHoldShortcut {
                    settings.voice = ButtonMapping(action: .recordedShortcut, shortcut: draft.voiceHoldShortcut)
                }
                if draft.voiceTapShortcut != draft.originalVoiceTapShortcut {
                    settings.voiceTapShortcut = draft.voiceTapShortcut
                }
                let source: Bool? = draft.useRemoteMicrophone == draft.originalUseRemoteMicrophone
                    ? nil : draft.useRemoteMicrophone
                setGlobalButtons(settings, useRemoteMicrophone: source)
            } else {
                for target in draft.changedTargets {
                    update(draft.mapping[target.input, target.trigger], for: target.input, trigger: target.trigger)
                }
            }
        }
        return true
    }
    func persistMapping() {
        guard let index = profiles.firstIndex(where: { $0.id == selectedProfileID }) else { return }
        profiles[index].mapping = mapping
        if selectedProfileID == runtimeProfileID { onMappingChange?(runtimeMapping) }
    }
    func resetMapping() {
        if let profile = profiles.first(where: { $0.id == selectedProfileID }),
           profile.id != SavedKeyProfile.defaultID,
           let harness = profile.builtInHarness
                ?? harnesses.first(where: { $0.id == "chatgpt" && $0.profileID == profile.id }) {
            mapping = harness.defaultMapping(macros: macros, remoteProfile: remoteProfile)
        } else {
            mapping = .defaults(for: remoteProfile, macros: macros)
        }
        persistMapping()
        postNotice(tr("已恢复所选方案的默认映射", "Restored default mappings for the selected profile."), level: .success)
    }

    // MARK: Key profiles

    /// Only the suffix is editable and stored; the remote owns the prefix.
    var profileDisplayPrefix: String {
        showKeyProfilePrefix ? remoteProfile.keyProfilePrefix : ""
    }

    func profileDisplayName(_ profile: SavedKeyProfile) -> String {
        profileDisplayPrefix + profile.displayName
    }

    /// Profile names must be non-empty and unique, ignoring surrounding
    /// whitespace and letter case.
    func profileNameError(_ name: String, excluding id: UUID? = nil) -> String? {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return tr("方案名称不能为空", "Enter a profile name.") }
        if profiles.contains(where: { profile in
            profile.id != id && (profile.name.trimmingCharacters(in: .whitespacesAndNewlines).caseInsensitiveCompare(trimmed) == .orderedSame
                || profile.displayName.caseInsensitiveCompare(trimmed) == .orderedSame)
        }) {
            return tr("已存在同名方案，请使用其他名称", "That profile name is already in use.")
        }
        return nil
    }
    @discardableResult
    func saveProfile(name: String) -> Bool {
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        if let error = profileNameError(name) {
            if !name.isEmpty { postNotice(error, level: .error) }
            return false
        }
        let profile = SavedKeyProfile(name: name, mapping: mapping)
        profiles.append(profile)
        activateProfile(profile.id)
        postNotice(tr("已创建按键方案「\(profileDisplayName(profile))」", "Created profile “\(profileDisplayName(profile))”"), level: .success)
        return true
    }
    @discardableResult
    func duplicateProfile(_ id: UUID) -> UUID? {
        guard let source = profiles.first(where: { $0.id == id }) else { return nil }
        let name = uniqueName(source.displayName + tr("的复制", " copy"),
                              existingNames: profiles.flatMap { [$0.name, $0.displayName] },
                              fallback: tr("新方案", "New profile"))
        let copy = SavedKeyProfile(name: name, mapping: source.mapping)
        profiles.append(copy)
        activateProfile(copy.id)
        postNotice(tr("已复制按键方案「\(profileDisplayName(copy))」", "Duplicated profile “\(profileDisplayName(copy))”"), level: .success)
        return copy.id
    }
    @discardableResult
    func renameProfile(_ id: UUID, name: String) -> Bool {
        guard canRenameProfile(id), let index = profiles.firstIndex(where: { $0.id == id }) else { return false }
        if let error = profileNameError(name, excluding: id) {
            postNotice(error, level: .error)
            return false
        }
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        if profiles[index].displayName == trimmed { return true }
        if profiles[index].name != trimmed { profiles[index].protectedBuiltInID = nil }
        profiles[index].name = trimmed
        return true
    }
    func canRenameProfile(_ id: UUID) -> Bool {
        id != SavedKeyProfile.defaultID || id != defaultProfileID
    }
    func setDefaultProfile(_ id: UUID) {
        guard id != defaultProfileID, let profile = profiles.first(where: { $0.id == id }) else { return }
        let wasUsingDefault = selectedHarnessID == nil && selectedProfileID == defaultProfileID
        defaultProfileID = id
        if wasUsingDefault {
            selectKeyProfile(profile, harnessID: nil)
        } else {
            persistRemoteKeyConfiguration()
        }
        resolveRuntimeProfile()
        postNotice(tr("已将「\(profileDisplayName(profile))」设为当前型号的默认方案", "“\(profileDisplayName(profile))” is now the default for this remote."), level: .success)
    }
    func activateProfile(_ id: UUID?) {
        let id = id ?? defaultProfileID
        guard let profile = profiles.first(where: { $0.id == id }) else { return }
        selectKeyProfile(profile, harnessID: nil)
    }
    func matchApplication(_ path: String?, bundleIdentifier: String? = nil) {
        foregroundPath = path
        foregroundBundleID = bundleIdentifier ?? path.flatMap { Bundle(path: $0)?.bundleIdentifier }
        resolveRuntimeProfile()
    }

    private func resolveRuntimeProfile(forceNotification: Bool = false) {
        var selection: RuntimeSelection?
        if foregroundPath != nil || foregroundBundleID != nil {
            let harness = harnesses.first { app in
                guard app.isEnabled, let id = app.profileID,
                      app.matches(applicationPath: foregroundPath, bundleIdentifier: foregroundBundleID) else { return false }
                return profiles.contains { $0.id == id }
            }
            selection = RuntimeSelection(harnessID: harness?.id, profileID: harness?.profileID ?? defaultProfileID)
        }
        if selection != runtimeSelection {
            runtimeSelection = selection
        } else if !forceNotification {
            return
        }
        onMappingChange?(runtimeMapping)
    }
    var editingMappingName: String {
        profileDisplayPrefix + editingProfileName
    }
    var editingProfileName: String {
        profiles.first(where: { $0.id == selectedProfileID })?.displayName ?? tr("默认方案", "Default profile")
    }
    func boundHarnesses(for profileID: UUID) -> [HarnessConfiguration] {
        harnesses.filter { $0.profileID == profileID }
    }
    @discardableResult
    func bindProfile(_ profileID: UUID?, to harnessID: String) -> Bool {
        guard let index = harnesses.firstIndex(where: { $0.id == harnessID }) else { return false }
        if let profileID {
            guard profiles.contains(where: { $0.id == profileID }) else { return false }
        }
        harnesses[index].profileID = profileID
        if selectedHarnessID == harnessID {
            if profileID != nil { activateHarness(harnessID) }
            else { activateProfile(nil) }
        }
        postNotice(profileID == nil
                   ? tr("已解除 \(harnesses[index].name) 的方案绑定", "Unlinked the profile for \(harnesses[index].name)")
                   : tr("已更新 \(harnesses[index].name) 的按键方案", "Updated the profile for \(harnesses[index].name)"), level: .success)
        return true
    }
    func activateHarness(_ id: String?) {
        guard let id else { activateProfile(nil); return }
        guard let harness = harnesses.first(where: { $0.id == id && $0.isEnabled }),
              let profile = profiles.first(where: { $0.id == harness.profileID }) else { return }
        selectKeyProfile(profile, harnessID: id)
    }

    private func selectKeyProfile(_ profile: SavedKeyProfile, harnessID: String?) {
        guard selectedHarnessID != harnessID || selectedProfileID != profile.id || mapping != profile.mapping else { return }
        // Commit the two selection IDs together, so the saved remote snapshot
        // never contains a new Harness with the previous profile.
        isUpdatingKeySelection = true
        if selectedHarnessID != harnessID { selectedHarnessID = harnessID }
        if selectedProfileID != profile.id { selectedProfileID = profile.id }
        if mapping != profile.mapping { mapping = profile.mapping }
        isUpdatingKeySelection = false
        persistRemoteKeyConfiguration()
    }
    func editHarnessProfile(_ id: String) {
        guard let harness = harnesses.first(where: { $0.id == id }),
              let profileID = harness.profileID,
              profiles.contains(where: { $0.id == profileID }) else { return }
        activateProfile(profileID)
        page = .mapping
    }
    func setHarnessEnabled(_ id: String, enabled: Bool) {
        guard let index = harnesses.firstIndex(where: { $0.id == id }) else { return }
        harnesses[index].isEnabled = enabled
        if !enabled, selectedHarnessID == id { activateProfile(nil) }
    }
    @discardableResult
    func addHarness(applicationURL: URL) -> String {
        let url = applicationURL.standardizedFileURL
        let bundle = Bundle(url: url)
        let identifier = bundle?.bundleIdentifier
        if let index = harnesses.firstIndex(where: { $0.matches(applicationPath: url.path, bundleIdentifier: identifier) }) {
            harnesses[index].applicationPath = url.path
            harnesses[index].isEnabled = true
            postNotice(tr("「\(harnesses[index].name)」已在应用列表中", "“\(harnesses[index].name)” is already in the app list."), level: .warning)
            return harnesses[index].id
        }
        let name = bundle?.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String
            ?? bundle?.object(forInfoDictionaryKey: "CFBundleName") as? String
            ?? url.deletingPathExtension().lastPathComponent
        let harness = HarnessConfiguration(id: UUID().uuidString, name: name, bundleIdentifier: identifier, applicationPath: url.path)
        harnesses.append(harness)
        postNotice(tr("已添加 \(name)，请选择要绑定的按键方案", "Added \(name). Choose a profile for it."), level: .warning)
        return harness.id
    }
    func removeHarness(_ id: String) {
        guard let harness = harnesses.first(where: { $0.id == id }), !harness.isBuiltIn else { return }
        if selectedHarnessID == id { activateProfile(nil) }
        harnesses.removeAll { $0.id == id }
        postNotice(tr("已移除「\(harness.name)」的应用绑定", "Removed the binding for “\(harness.name)”"), level: .success)
    }
    func canDeleteProfile(_ id: UUID) -> Bool {
        guard id != SavedKeyProfile.defaultID,
              id != defaultProfileID,
              let profile = profiles.first(where: { $0.id == id }),
              !harnesses.contains(where: { $0.profileID == id }) else { return false }
        return profile.builtInHarness == nil
    }
    func deleteProfile(_ id: UUID) {
        deleteConfigurationObject(.profile(id, remoteID: remoteProfile.id))
    }

    /// Mapping of the default profile, used when no Harness matches.
    var defaultMapping: RemoteMapping {
        profiles.first(where: { $0.id == defaultProfileID })?.mapping ?? .defaults
    }

    /// Deduplicate, ensure the default profile exists, and drop dangling
    /// bindings. With `migrateLegacy`, move mappings stored on old Harnesses
    /// and app paths stored on old profiles into profile bindings.
    func normalizeProfiles(migrateLegacy: Bool, defaultMapping: RemoteMapping) {
        settingsWrites.batch {
            let normalized = NormalizedKeyProfiles(profiles: profiles, harnesses: harnesses,
                selectedHarnessID: selectedHarnessID, macros: macros,
                migrateLegacy: migrateLegacy, defaultMapping: defaultMapping, remoteProfile: remoteProfile,
                defaultProfileID: defaultProfileID)
            defaultProfileID = normalized.defaultProfileID
            profiles = normalized.profiles
            harnesses = normalized.harnesses
            selectedHarnessID = normalized.selectedHarnessID
        }
    }

    func persistProfileConfiguration() {
        settingsWrites.save(profiles, SettingsKeys.Stored.profiles)
        settingsWrites.save(harnesses, SettingsKeys.Stored.harnesses)
        defaults.set(selectedProfileID?.uuidString, forKey: SettingsKeys.selectedProfileID)
        defaults.set(selectedHarnessID, forKey: SettingsKeys.selectedHarnessID)
        defaults.set(2, forKey: SettingsKeys.profileBindingsVersion)
        persistRemoteKeyConfiguration()
    }

    func keyConfigurationsForBackup() -> [String: RemoteKeyConfiguration] {
        var configurations = remoteKeyConfigurations
        configurations[remoteProfile.id] = currentRemoteKeyConfiguration
        return configurations
    }

    private var currentRemoteKeyConfiguration: RemoteKeyConfiguration {
        RemoteKeyConfiguration(profiles: profiles,
                               harnessProfileIDs: Dictionary(uniqueKeysWithValues: harnesses.compactMap { harness in
                                   harness.profileID.map { (harness.id, $0) }
                               }),
                               initializedHarnessIDs: harnesses.filter(\.didInitializeDefaultProfile).map(\.id),
                               globalButtons: globalButtons, selectedProfileID: selectedProfileID,
                               selectedHarnessID: selectedHarnessID, mouseSettings: mouseSettings,
                               defaultProfileID: defaultProfileID)
    }

    private func persistRemoteKeyConfiguration() {
        guard !isRestoringRemoteConfiguration, !isUpdatingKeySelection else { return }
        let configuration = currentRemoteKeyConfiguration
        remoteKeyConfigurations[remoteProfile.id] = configuration
        settingsWrites.save(remoteKeyConfigurations, SettingsKeys.Stored.remoteKeyConfigurations)
    }

    private func restoreRemoteKeyConfiguration(_ configuration: RemoteKeyConfiguration?) {
        profiles = configuration?.profiles ?? []
        defaultProfileID = configuration?.defaultProfileID ?? SavedKeyProfile.defaultID
        selectedProfileID = configuration?.selectedProfileID
        selectedHarnessID = configuration?.selectedHarnessID
        globalButtons = configuration?.globalButtons ?? .defaults(for: remoteProfile)
        mouseSettings = (configuration?.mouseSettings ?? RemoteMouseSettings())
            .normalized(for: remoteProfile, globals: globalButtons.normalized(for: remoteProfile, voiceTapAvailable: voiceTapAvailable))
        harnesses = harnesses.map { harness in
            // Configuration IDs have already been migrated. Migrate the app
            // metadata before looking up bindings and initialization intent.
            var harness = harness.migratingRenamedBuiltIn()
            harness.profileID = configuration?.harnessProfileIDs[harness.id]
            harness.didInitializeDefaultProfile = configuration?.initializedHarnessIDs.contains(harness.id) ?? false
            harness.legacyMapping = .defaults
            harness.hasLegacyMapping = false
            return harness
        }
    }

    private func restoreKeySelection() {
        if let harness = harnesses.first(where: { $0.id == selectedHarnessID && $0.isEnabled }),
           let profile = profiles.first(where: { $0.id == harness.profileID }) {
            selectedProfileID = profile.id
            mapping = profile.mapping
        } else {
            selectedHarnessID = nil
            let profile = profiles.first(where: { $0.id == selectedProfileID })
                ?? profiles.first(where: { $0.id == defaultProfileID })
            selectedProfileID = profile?.id
            mapping = profile?.mapping ?? .defaults
        }
    }

    /// The already encoded snapshot is committed before installing these values.
    /// Runtime consumers receive one notification after every field is consistent.
    func installConfiguration(_ backup: SettingsBackup, recoveryDate: Date?,
                              resetDeletionState: Bool = true, notifyVoiceChange: Bool = true) {
        settingsWrites.discard()
        isCommittingConfiguration = true
        isRestoringRemoteConfiguration = true
        editorVisible = false
        remoteKeyConfigurations = backup.remoteKeyConfigurations ?? [:]
        profiles = backup.profiles
        customMacroTags = backup.customMacroTags ?? []
        macros = backup.macros
        phrases = backup.phrases
        phraseAssignments = backup.phraseAssignments ?? PhraseAssignments()
        harnesses = backup.harnesses ?? HarnessConfiguration.defaults
        globalButtons = (backup.globalButtons ?? .defaults(for: remoteProfile))
            .normalized(for: remoteProfile, voiceTapAvailable: voiceTapAvailable)
        let current = remoteKeyConfigurations[remoteProfile.id]
        mouseSettings = (current?.mouseSettings ?? RemoteMouseSettings())
            .normalized(for: remoteProfile, globals: globalButtons)
        defaultProfileID = current?.defaultProfileID ?? SavedKeyProfile.defaultID
        selectedProfileID = current?.selectedProfileID ?? defaultProfileID
        selectedHarnessID = current?.selectedHarnessID
        mapping = profiles.first { $0.id == selectedProfileID }?.mapping ?? backup.mapping
        configurationRecoveryDate = recoveryDate
        if resetDeletionState {
            pendingDeletion = nil
            deletionUndoStack.removeAll()
        }
        isRestoringRemoteConfiguration = false
        isCommittingConfiguration = false
        resolveRuntimeProfile(forceNotification: true)
        if notifyVoiceChange { onVoiceTriggerChange?() }
        onHarnessesChange?()
    }

    var configurationMacroPresetsVersion: Int {
        SettingsStorage.load(Int.self, SettingsKeys.Stored.macroPresetsVersion, defaults: defaults)
            ?? defaults.integer(forKey: SettingsKeys.macroPresetsVersion)
    }

    // MARK: Macros

    // Build only on demand. Imports, deletion and undo bypass autosave but must
    // invalidate the same lookups as ordinary edits. Legacy duplicate IDs use the first entry.
    private var macroIndex: [String: SavedMacro]?
    private var phraseIndex: [String: SavedPhrase]?
    private var nestingExclusions: (parent: UUID, ids: Set<UUID>)?

    private var macrosByReference: [String: SavedMacro] {
        if let macroIndex { return macroIndex }
        let index = Dictionary(macros.lazy.map { ($0.id.uuidString, $0) }, uniquingKeysWith: { first, _ in first })
        macroIndex = index
        return index
    }

    func macro(for referenceID: String?) -> SavedMacro? {
        guard let referenceID, !referenceID.isEmpty else { return nil }
        return macrosByReference[referenceID]
    }

    func phrase(for referenceID: String?) -> SavedPhrase? {
        guard let referenceID, !referenceID.isEmpty else { return nil }
        if phraseIndex == nil {
            phraseIndex = Dictionary(phrases.lazy.map { ($0.id.uuidString, $0) }, uniquingKeysWith: { first, _ in first })
        }
        return phraseIndex?[referenceID]
    }

    func executionPlan(for macro: SavedMacro) throws -> MacroExecutionPlan {
        try MacroExecutionPlan(macro, resolveMacro: { self.macro(for: $0.uuidString) },
                              phraseText: { self.phrase(for: $0)?.text })
    }

    func saveCustomMacroTag(name: String, id: String? = nil) throws {
        let name = try MacroTag.validatedName(name, in: macroTags, excluding: id)
        if MacroTag.general.displayName.compare(name, options: [.caseInsensitive, .widthInsensitive]) == .orderedSame {
            throw MacroTagError.duplicateName
        }
        var tags = customMacroTags
        if let id {
            let index = try customMacroTagIndex(id)
            tags[index] = MacroTag(id: id, name: name)
        } else {
            tags.append(MacroTag(id: UUID().uuidString, name: name))
        }
        try SettingsStorage.saveValues([SettingsKeys.Stored.customMacroTags: { try JSONEncoder().encode(tags) }], defaults: defaults)
        customMacroTags = tags
    }

    func deleteCustomMacroTag(_ id: String) throws {
        let index = try customMacroTagIndex(id)
        var backup = configurationBackup()
        var tags = customMacroTags
        tags.remove(at: index)
        backup.customMacroTags = tags
        for index in backup.macros.indices {
            backup.macros[index].tagIDs.remove(id)
        }
        let recovery = SettingsStorage.configurationRecovery(defaults: defaults)
        try SettingsStorage.commitConfiguration(backup, recovery: recovery, defaults: defaults)
        isCommittingConfiguration = true
        macros = backup.macros
        customMacroTags = tags
        isCommittingConfiguration = false
    }

    private func customMacroTagIndex(_ id: String) throws -> Int {
        guard !MacroTag.all.contains(where: { $0.id == id }) else { throw MacroTagError.builtIn }
        guard let index = customMacroTags.firstIndex(where: { $0.id == id }) else { throw MacroTagError.missing }
        return index
    }

    func initializeDefaultMacros(version: Int) {
        if version < DefaultMacros.version {
            macros = DefaultMacros.addingMissing(to: macros, since: version)
        }
        let currentVersion = max(version, DefaultMacros.version)
        if SettingsStorage.contains(SettingsKeys.Stored.configurationSnapshot, defaults: defaults) {
            settingsWrites.save(currentVersion, SettingsKeys.Stored.macroPresetsVersion)
        } else {
            defaults.set(currentVersion, forKey: SettingsKeys.macroPresetsVersion)
        }
    }

    @discardableResult
    func addMacro(tagIDs: Set<String> = [MacroTag.general.id]) -> UUID {
        let macro = SavedMacro(name: SavedMacro.uniqueName(tr("新组合动作", "New macro"), existingNames: macros.map(\.name)),
                               tagIDs: tagIDs.intersection(macroTags.map(\.id)))
        macros.append(macro)
        return macro.id
    }

    func updateMacroTags(_ tagIDs: Set<String>, for id: UUID) {
        let tagIDs = tagIDs.intersection(macroTags.map(\.id))
        guard let index = macros.firstIndex(where: { $0.id == id }), macros[index].tagIDs != tagIDs else { return }
        macros[index].tagIDs = tagIDs
    }

    func macroNameError(_ name: String, excluding id: UUID) -> String? {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return tr("组合动作名称不能为空", "Enter a macro name.") }
        if macros.contains(where: { macro in
            macro.id != id && (macro.name.caseInsensitiveCompare(trimmed) == .orderedSame
                || macro.displayName.caseInsensitiveCompare(trimmed) == .orderedSame)
        }) {
            return tr("已存在同名组合动作，请使用其他名称", "That macro name is already in use.")
        }
        return nil
    }

    @discardableResult
    func renameMacro(_ id: UUID, name: String) -> Bool {
        guard let index = macros.firstIndex(where: { $0.id == id }) else { return false }
        if let error = macroNameError(name, excluding: id) {
            postNotice(error, level: .error)
            return false
        }
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        if macros[index].displayName != trimmed { macros[index].name = trimmed }
        return true
    }

    func canNestMacro(_ childID: UUID, in parentID: UUID) -> Bool {
        if let nestingExclusions, nestingExclusions.parent == parentID {
            return !nestingExclusions.ids.contains(childID)
        }
        let excluded = MacroDependencies(macrosByReference.values).includingCallers(of: [parentID])
        nestingExclusions = (parentID, excluded)
        return !excluded.contains(childID)
    }

    @discardableResult
    func updateMacroSteps(_ steps: [MacroStep], for id: UUID) -> Bool {
        guard let index = macros.firstIndex(where: { $0.id == id }) else { return false }
        for step in steps where step.mapping.action == .macro {
            if let childID = step.mapping.referenceID.flatMap(UUID.init(uuidString:)), !canNestMacro(childID, in: id) {
                postNotice(tr("组合动作不能引用自身或形成循环引用", "A macro can’t refer to itself or create a cycle."), level: .error)
                return false
            }
        }
        macros[index].steps = steps
        return true
    }

    func deleteMacro(_ id: UUID) {
        deleteConfigurationObject(.macro(id))
    }

    func mappingTitle(_ value: ButtonMapping) -> String {
        if value.action == .recordedShortcut { return value.shortcut?.localizedLabel ?? tr("选择快捷键", "Choose shortcut") }
        if value.action == .openApplication { return value.applicationPath.map { URL(fileURLWithPath: $0).deletingPathExtension().lastPathComponent } ?? tr("选择应用", "Choose app") }
        if value.action == .phrase { return phrase(for: value.referenceID)?.displayTitle ?? tr("选择常用语", "Choose phrase") }
        if value.action == .macro { return macro(for: value.referenceID)?.displayName ?? tr("选择组合动作", "Choose macro") }
        return value.action.label
    }

    // MARK: Phrases

    private func initializeDefaultPhrases() {
        if !defaults.bool(forKey: SettingsKeys.aiPhrasePresetsInitialized) {
            phrases = DefaultPhrases.addingMissing(to: phrases)
            defaults.set(true, forKey: SettingsKeys.aiPhrasePresetsInitialized)
        }
        guard !defaults.bool(forKey: SettingsKeys.aiPhraseAssignmentsInitialized) else { return }
        if phraseAssignments.slots.isEmpty {
            phraseAssignments = DefaultPhrases.assignments(for: phrases)
        }
        defaults.set(true, forKey: SettingsKeys.aiPhraseAssignmentsInitialized)
    }

    /// Binding priority is a presentation order; keep the user's manual order intact.
    var boundPhrases: [SavedPhrase] {
        let byID = Dictionary(phrases.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        var included = Set<UUID>()
        return PhraseAssignments.inputs.compactMap { input in
            guard let id = phraseAssignments[input], included.insert(id).inserted else { return nil }
            return byID[id]
        }
    }

    var unboundPhrases: [SavedPhrase] {
        let boundIDs = Set(PhraseAssignments.inputs.compactMap { phraseAssignments[$0] })
        return phrases.filter { !boundIDs.contains($0.id) }
    }

    var orderedPhrases: [SavedPhrase] { boundPhrases + unboundPhrases }

    func moveUnboundPhrases(fromOffsets offsets: IndexSet, toOffset destination: Int) {
        let boundIDs = Set(PhraseAssignments.inputs.compactMap { phraseAssignments[$0] })
        let indices = phrases.indices.filter { !boundIDs.contains(phrases[$0].id) }
        guard !offsets.isEmpty, offsets.allSatisfy({ indices.indices.contains($0) }),
              (0...indices.count).contains(destination) else { return }
        var reordered = indices.map { phrases[$0] }
        reordered.move(fromOffsets: offsets, toOffset: destination)
        var updated = phrases
        for (index, phrase) in zip(indices, reordered) { updated[index] = phrase }
        if updated != phrases { phrases = updated }
    }

    // MARK: Device, permissions and app settings

    @discardableResult
    func postNotice(_ message: String, level: ActionNotice.Level,
                    recoveryAction: ActionNotice.RecoveryAction? = nil,
                    source: ActionNotice.Source? = nil) -> UUID {
        // Repeated reports update one fault, while unrelated failures stay available.
        let replaced = actionNotices.filter {
            if let source { return $0.source == source }
            return $0.source == nil && $0.message == message && $0.level == level && $0.recoveryAction == recoveryAction
        }
        for notice in replaced { dismissNotice(notice.id) }
        let notice = ActionNotice(level: level, message: message, recoveryAction: recoveryAction, source: source)
        actionNotices.insert(notice, at: 0)
        if let delay = level.dismissalDelay {
            noticeDismissals[notice.id] = noticeSchedule(delay) { [weak self] in
                self?.dismissNotice(notice.id)
            }
        }
        return notice.id
    }

    func dismissNotice(_ id: UUID) {
        noticeDismissals.removeValue(forKey: id)?.cancel()
        actionNotices.removeAll { $0.id == id }
    }

    func resolveNotices(from source: ActionNotice.Source) {
        for notice in actionNotices.filter({ $0.source == source }) { dismissNotice(notice.id) }
    }

    func showNextNotice() {
        guard actionNotices.count > 1 else { return }
        actionNotices.append(actionNotices.removeFirst())
    }

    func performNoticeRecovery(_ action: ActionNotice.RecoveryAction) {
        switch action {
        case .permissions: openPermissions()
        case .connection, .siriMicrophone:
            page = .connection
            noticeNavigationRequest = ActionNotice.NavigationRequest(action: .connection)
        case .configuration:
            page = .about
            noticeNavigationRequest = ActionNotice.NavigationRequest(action: action)
        case .macros: page = .macros
        case .loginItems: SMAppService.openSystemSettingsLoginItems()
        }
    }

    func finishNoticeNavigation(_ id: UUID) {
        guard noticeNavigationRequest?.id == id else { return }
        noticeNavigationRequest = nil
    }

    func installMicrophone() { onInstallMicrophone?() }
    func uninstallMicrophone() { onUninstallMicrophone?() }
    func rescan() { postNotice(tr("正在重新连接遥控器", "Reconnecting to remote"), level: .information); onRescan?() }
    func toggleMode() { onToggleMode?() }
    func toggleMouseMode() { onSetMouseMode?(!mouseModeEnabled) }
    func refreshDevices(forceReload: Bool = false) {
        let devices = (forceReload ? AudioDeviceCatalog.shared.reload() : AudioDeviceCatalog.shared.devices())
            .filter(\.isLoopback)
            .map { RemoteAudioDevice(id: $0.uid, name: $0.name) }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        if outputDevices != devices { outputDevices = devices }
        microphoneInstalled = RemoteMicrophoneOutput.installed
        microphoneComponentPresent = RemoteMicrophoneInstallation.isInstalledOnDisk
        microphoneUpdateAvailable = RemoteMicrophoneInstallation.updateRequired
        if !microphoneUpdateAvailable { resolveNotices(from: .microphoneUpdate) }
    }
    func refreshVoicePermissions(input: Bool = CGPreflightListenEventAccess(),
                                 accessibility: Bool = AXIsProcessTrusted(),
                                 microphone: Bool = AVCaptureDevice.authorizationStatus(for: .audio) == .authorized) {
        let wasReady = inputGranted && accessibilityGranted && microphoneGranted
        if inputGranted != input { inputGranted = input }
        if accessibilityGranted != accessibility { accessibilityGranted = accessibility }
        if microphoneGranted != microphone { microphoneGranted = microphone }
        if remoteProfile.adapter == .siriRemote, wasReady, !input || !accessibility || !microphone {
            onSiriVoicePermissionLoss?()
        }
    }

    func refreshPermissions() {
        refreshVoicePermissions()
        bluetoothGranted = CBManager.authorization == .allowedAlways
        loginEnabled = SMAppService.mainApp.status == .enabled
        if inputGranted && accessibilityGranted { resolveNotices(from: .voicePermissions) }
        refreshDevices()
    }
    func setLoginEnabled(_ enabled: Bool) {
        do {
            if enabled { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
            if SMAppService.mainApp.status == .requiresApproval { postNotice(tr("请在系统设置 → 通用 → 登录项中允许「\(AppInfo.displayName)」。", "Allow “\(AppInfo.displayName)” in System Settings → General → Login Items."), level: .warning, recoveryAction: .loginItems) }
        } catch {
            postNotice(tr("无法更改登录项：", "Couldn’t change login items: ") + error.localizedDescription, level: .error, recoveryAction: .loginItems)
        }
        loginEnabled = SMAppService.mainApp.status == .enabled
    }
    func showVoicePermissionNotice() {
        postNotice(VoiceSetupGuidance.permissions, level: .warning,
                   recoveryAction: .permissions, source: .voicePermissions)
    }

    func openPermissions() {
        page = .about
        // Repeated requests must also scroll when Settings is already open.
        permissionsNavigationRequest = UUID()
    }

    func finishPermissionsNavigation(_ request: UUID) {
        guard permissionsNavigationRequest == request else { return }
        permissionsNavigationRequest = nil
    }

    func playTestTone() {
        guard !audioBusy, testOutput == nil else { return }
        let output = RemoteMicrophoneOutput(outputUID: { [weak self] in self?.outputUID ?? RemoteMicrophoneOutput.deviceUID })
        testOutput = output
        output.onStateChange = { [weak self, weak output] state in
            guard let self, let output, self.testOutput === output else { return }
            self.audioOutputState = state
            switch state {
            case .failed:
                self.resolveNotices(from: .testTone)
                self.testOutput = nil
            case .idle:
                self.resolveNotices(from: .testTone)
                self.postNotice(tr("测试音发送完成，请在目标语音应用中检查麦克风输入电平。", "Test tone sent. Check the microphone level in your dictation app."), level: .success)
                self.testOutput = nil
            default: break
            }
        }
        postNotice(tr("正在向接收设备发送 1 秒测试音，请在目标语音应用中观察麦克风输入电平。", "Sending a one-second test tone. Watch the microphone level in your dictation app."), level: .information, source: .testTone)
        output.begin()
        guard output.failure == nil else { return }
        // Less than the bounded live queue; four blocks deliver exactly one second.
        for block in 0..<4 {
            DispatchQueue.main.asyncAfter(deadline: .now() + Double(block) * 0.25) { [weak self] in
                guard let self, self.testOutput === output, !self.isStreaming else { return }
                let samples = (0..<4000).map { Int16(sin(Double($0 + block * 4000) * 2 * .pi * 440 / 16000) * 3200) }
                output.append(samples)
                if block == 3 { output.end() }
            }
        }
    }
    func stopTestTone() {
        guard let output = testOutput else { return }
        testOutput = nil
        output.onStateChange = nil
        output.stop()
        audioOutputState = .idle
        resolveNotices(from: .testTone)
    }
    func copyDiagnostics() {
        copy(diagnosticsText)
        postNotice(tr("诊断信息已复制", "Diagnostics copied"), level: .success)
    }
    var diagnosticsText: String {
        [
            "\(AppInfo.fullName) \(AppInfo.version) (\(AppInfo.build))",
            "RemoteModel=\(remoteProfile.model)",
            "Bluetooth=\(bluetoothGranted)",
            "InputMonitoring=\(inputGranted)",
            "Accessibility=\(accessibilityGranted)",
            "Microphone=\(microphoneGranted)",
            "RemoteConnected=\(isConnected)",
            "VoiceReady=\(voiceReady)",
            "UseRemoteMicrophone=\(useRemoteMicrophone)",
            "OutputUID=\(outputUID)",
            "AudioOutput=\(audioOutputState)",
            "MicrophoneComponent=\(microphoneInstalled)\(microphoneUpdateAvailable ? " (update available)" : "")",
            voiceDiagnostics
        ].joined(separator: "\n")
    }
    func copy(_ text: String) { NSPasteboard.general.clearContents(); NSPasteboard.general.setString(text, forType: .string) }
}

/// State that changes on every button press, observed only by the views that
/// draw pressed keys.
@MainActor
final class RemoteLiveStatus: ObservableObject {
    @Published var pressedInputs: Set<ControllerInput> = []
}
