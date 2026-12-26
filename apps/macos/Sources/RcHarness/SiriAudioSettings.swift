import Foundation

/// The non-Apple path keeps its existing keys. Each Siri Remote generation
/// inherits them once, then owns its receiver and gain independently.
struct SiriAudioSettings: Codable, Equatable {
    struct Values: Codable, Equatable {
        var outputUID: String
        var gain: Double

        init(outputUID: String, gain: Double) {
            self.outputUID = outputUID
            self.gain = gain.isFinite ? min(24, max(0, gain)) : 0
        }
    }

    var current: Values
    private(set) var backup: Values?
    private(set) var active = false

    static func load(for profile: RemoteProfile, defaults: UserDefaults) -> Self {
        let inherited = Values(outputUID: defaults.string(forKey: SettingsKeys.outputUID) ?? RemoteMicrophoneOutput.deviceUID,
                               gain: defaults.double(forKey: SettingsKeys.gain))
        let initial = Self(current: inherited)
        guard profile.adapter == .siriRemote else { return initial }
        let key = SettingsKeys.Stored.siriAudio(profile.id)
        var settings = SettingsStorage.load(Self.self, key, defaults: defaults) ?? initial
        // Normal quit commits audio settings even when diagnostics stay active.
        // If the GUI crashed, recover the unfinished local edit independently.
        if settings.active { settings.restore() }
        settings.persist(for: profile, defaults: defaults)
        return settings
    }

    mutating func begin() {
        guard !active else { return }
        backup = current
        active = true
    }

    mutating func commit() { active = false }

    mutating func restore() {
        if let backup { current = backup }
        active = false
        backup = nil
    }

    func persist(for profile: RemoteProfile, defaults: UserDefaults) {
        guard profile.adapter == .siriRemote else { return }
        SettingsStorage.save(self, SettingsKeys.Stored.siriAudio(profile.id), defaults: defaults)
    }
}
