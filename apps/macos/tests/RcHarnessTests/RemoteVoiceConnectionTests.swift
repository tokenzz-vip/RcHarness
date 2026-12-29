import XCTest
@testable import RcHarness

@MainActor
final class RemoteVoiceConnectionTests: XCTestCase {
    private final class Radio {
        var candidates: [RemoteVoiceConnectionController.Candidate] = []
        var remembered: Set<UUID> = []
        var connections: [UUID] = []
        var disconnections: [UUID] = []
        var lookups = 0
        var scans = 0
        var transport: RemoteVoiceConnectionController.Transport {
            .init(retrieve: { self.remembered.contains($0) }, connected: { self.lookups += 1; return self.candidates },
                  scan: { self.scans += 1 }, stopScan: {},
                  connect: { self.connections.append($0) }, disconnect: { self.disconnections.append($0) })
        }
    }

    func testG10DoesNotAttachVoiceBeforeButtonsAreAvailable() {
        let clock = TestClock(), radio = Radio()
        let id = UUID()
        radio.candidates = [.init(id: id, name: "G10_REMOTE")]
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.g10sProBT, defaults: .standard,
            transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        connection.start()
        connection.setPoweredOn(true)
        clock.advance(5)
        XCTAssertTrue(radio.connections.isEmpty, "A system BLE candidate can precede the actual HID interface")
        XCTAssertEqual(radio.lookups, 0)
        connection.setG10Sources(.single("remote-a"))
        connection.handshakeSucceeded(id)
        XCTAssertEqual(radio.connections, [id])

        // Replay the ordering observed on G10. BLE drops before HID, then the
        // system lists the BLE peripheral while it is still restoring HID.
        connection.failed(id)
        clock.advance(0.06)
        connection.setG10Sources(.disconnected)
        clock.advance(4.09)
        XCTAssertEqual(radio.lookups, 1)
        XCTAssertNil(connection.remoteID)
        connection.setG10Sources(.single("remote-a"))
        XCTAssertEqual(radio.connections, [id, id])
        connection.handshakeSucceeded(id)
        connection.setG10Sources(.disconnected)
        connection.setG10Sources(.single("remote-a"))
        clock.advance(20)
        XCTAssertEqual(radio.connections, [id, id], "HID alone must not recycle a healthy voice link")
        XCTAssertEqual(radio.disconnections, [id])
        connection.stop()
    }

    func testG10FailedHandshakeDoesNotBindHIDToAStalePeripheral() {
        let clock = TestClock(), radio = Radio()
        let stale = UUID(), current = UUID()
        radio.candidates = [.init(id: stale, name: "G10_REMOTE")]
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.g10sProBT, defaults: .standard,
            transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        connection.setG10Sources(.single("remote-b"))
        connection.start()
        connection.setPoweredOn(true)
        XCTAssertEqual(radio.connections, [stale], "An unambiguous startup should still connect immediately")
        connection.failed(stale)
        radio.candidates = [.init(id: current, name: "G10_REMOTE")]
        clock.advance(1)
        XCTAssertEqual(radio.connections, [stale, current])
        connection.handshakeSucceeded(current)
        XCTAssertTrue(connection.validateG10Capture())

        // A failed reconnect must retain the now-confirmed association.
        connection.failed(current)
        radio.candidates = [.init(id: stale, name: "G10_REMOTE")]
        clock.advance(5)
        XCTAssertNil(connection.remoteID)
        radio.candidates = [.init(id: current, name: "G10_REMOTE")]
        clock.advance(2)
        XCTAssertEqual(radio.connections, [stale, current, current])
        connection.stop()
    }

    func testG10WaitsForAStablePairAfterStartingWithMultipleHIDRemotes() {
        let clock = TestClock(), radio = Radio()
        let stale = UUID(), current = UUID()
        radio.candidates = [.init(id: stale, name: "G10_REMOTE")]
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.g10sProBT, defaults: .standard,
            transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        connection.setG10Sources(.ambiguous)
        connection.start()
        connection.setPoweredOn(true)
        connection.setG10Sources(.single("remote-b"))
        XCTAssertTrue(radio.connections.isEmpty)
        radio.candidates = [.init(id: current, name: "G10_REMOTE")]
        clock.advance(2)
        XCTAssertTrue(radio.connections.isEmpty, "The first single BLE entry belonged to another remote")
        clock.advance(2)
        XCTAssertEqual(radio.connections, [current])
        connection.handshakeSucceeded(current)
        XCTAssertTrue(connection.validateG10Capture())
        connection.stop()
    }

    func testG10RejectsAmbiguousHIDAndWaitsForTheRemainingRemotesBLE() {
        let clock = TestClock(), radio = Radio()
        let a = RemoteVoiceConnectionController.Candidate(id: UUID(), name: "G10_REMOTE")
        let b = RemoteVoiceConnectionController.Candidate(id: UUID(), name: "G10_REMOTE")
        radio.candidates = [a, a]
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.g10sProBT, defaults: .standard,
            transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        var commands: [[UInt8]] = [], buttons: [Bool] = []
        let voice = XiaomiRemoteVoice(profile: RemoteProfiles.g10sProBT,
            schedule: clock.schedule, now: { clock.time }, connection: connection,
            commandWriter: { commands.append($0) })
        voice.onVoiceButtonInput = { buttons.append($0) }
        func ready() {
            voice.requestCapabilities()
            voice.receiveControl(Data([0x0B, 1, 0, 2, 3, 0, 128]))
        }
        voice.setG10Sources(.init(physicalIDs: ["remote-A"]))
        voice.start()
        connection.setPoweredOn(true)
        ready()
        voice.receiveControl(Data([0x04, 3, 2, 5]))
        voice.setG10Sources(.init(physicalIDs: ["remote-A", "remote-a"]))
        XCTAssertEqual(commands.count, 1)
        XCTAssertTrue(voice.isReady)
        XCTAssertEqual(buttons, [true, false])

        // The HID callback for B precedes any change in CoreBluetooth's list.
        voice.setG10Sources(.init(physicalIDs: ["remote-A", "remote-B"]))
        XCTAssertEqual(commands.last, [0x0D, 5])
        XCTAssertEqual(radio.disconnections, [a.id])
        XCTAssertFalse(voice.isReady)
        voice.receiveTapButton(pressed: true)
        voice.receiveControl(Data([0x08]))
        voice.receiveControl(Data([0x04, 3, 2, 6]))
        XCTAssertEqual(commands.last, [0x0D, 6])
        XCTAssertEqual(buttons, [true, false])
        clock.advance(3)
        voice.setG10Sources(.init(physicalIDs: ["remote-B"]))
        clock.advance(2)
        XCTAssertNil(connection.remoteID)
        XCTAssertEqual(radio.connections, [a.id])
        radio.candidates = [b]
        clock.advance(2)
        XCTAssertEqual(radio.connections, [a.id, b.id])
        ready()
        voice.receiveTapButton(pressed: true)
        XCTAssertEqual(commands.last, [0x0C, 0])
        XCTAssertEqual(buttons, [true, false, true, false])
        voice.stop()
    }

    func testG10ChecksForAnotherBLECandidateBeforeCaptureAndRecoversAfterRemoval() {
        let clock = TestClock(), radio = Radio()
        let id = UUID()
        radio.candidates = [.init(id: id, name: "G10_REMOTE")]
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.g10sProBT, defaults: .standard,
            transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        connection.setG10Sources(.single("remote-a"))
        connection.start()
        connection.setPoweredOn(true)
        connection.handshakeSucceeded(id)
        radio.candidates.append(.init(id: UUID(), name: "G10_REMOTE"))
        XCTAssertFalse(connection.validateG10Capture())
        XCTAssertNil(connection.remoteID)
        radio.candidates.removeLast()
        clock.advance(2)
        XCTAssertEqual(radio.connections, [id, id])
        connection.handshakeSucceeded(id)
        XCTAssertTrue(connection.validateG10Capture())
        connection.stop()
    }

    func testG10HIDChangesRespectVoiceBackoffAndStop() {
        let clock = TestClock(), radio = Radio()
        let id = UUID()
        radio.candidates = [.init(id: id, name: "G10_REMOTE")]
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.g10sProBT, defaults: .standard,
            transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        connection.setG10Sources(.single("remote-a"))
        connection.start()
        connection.setPoweredOn(true)
        connection.failed(id)
        connection.setG10Sources(.disconnected)
        connection.setG10Sources(.single("remote-a"))
        XCTAssertEqual(radio.connections, [id])
        clock.advance(1)
        XCTAssertEqual(radio.connections, [id, id])
        connection.rejected(id, message: "身份不匹配")
        connection.setG10Sources(.disconnected)
        clock.advance(5)
        connection.setG10Sources(.single("remote-a"))
        XCTAssertEqual(radio.connections, [id, id])
        connection.stop()
        connection.setG10Sources(.disconnected)
        connection.setG10Sources(.single("remote-a"))
        clock.advance(40)
        XCTAssertEqual(radio.connections, [id, id])
    }

    func testG10UsesTapFromStartupAndIgnoresLegacyHoldWithoutReconnecting() {
        let clock = TestClock(), radio = Radio()
        let id = UUID()
        radio.candidates = [.init(id: id, name: "G10_REMOTE")]
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.g10sProBT, defaults: .standard,
            transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        var commands: [[UInt8]] = []
        let voice = XiaomiRemoteVoice(profile: RemoteProfiles.g10sProBT,
            schedule: clock.schedule, now: { clock.time }, connection: connection,
            commandWriter: { commands.append($0) })
        XCTAssertEqual(voice.voiceMode, .tap)
        voice.setG10Sources(.single("remote-a"))
        voice.start()
        connection.setPoweredOn(true)
        voice.requestCapabilities()
        voice.receiveControl(Data([0x0B, 1, 0, 2, 3, 0, 128]))
        for mode in [VoiceTriggerMode.hold, .tap] {
            voice.setVoiceMode(mode)
            XCTAssertTrue(voice.isReady)
            XCTAssertEqual(voice.voiceMode, .tap)
            XCTAssertEqual(RemoteProfiles.g10sProBT.voiceCapabilitiesRequest(mode: mode), [0x0A, 1, 0, 0, 3, 3])
        }
        XCTAssertEqual(radio.connections, [id])
        XCTAssertTrue(radio.disconnections.isEmpty)
        XCTAssertEqual(commands, [[0x0A, 1, 0, 0, 3, 3]])
        voice.stop()
    }

    func testG10HostMicrophoneNeedsOnlyHIDAndReenablingRestoresVoice() {
        let clock = TestClock(), radio = Radio()
        let id = UUID()
        radio.candidates = [.init(id: id, name: "G10_REMOTE")]
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.g10sProBT, defaults: .standard,
            transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        let voice = XiaomiRemoteVoice(profile: RemoteProfiles.g10sProBT,
            schedule: clock.schedule, now: { clock.time }, connection: connection,
            commandWriter: { _ in XCTFail("No remote microphone command expected") })
        var keys: [Bool] = []
        voice.onVoiceButtonInput = { keys.append($0) }
        voice.setRemoteAudioEnabled(false)
        voice.setVoiceMode(.hold, allowTap: true)
        XCTAssertEqual(voice.voiceMode, .tap)
        voice.setG10Sources(.single("remote-a"))
        voice.start()
        connection.setPoweredOn(true)
        voice.receiveTapButton(pressed: true)
        voice.receiveTapButton(pressed: false)
        clock.advance(1)
        voice.receiveTapButton(pressed: true)
        voice.receiveTapButton(pressed: false)
        XCTAssertEqual(keys, [true, false, true, false])
        XCTAssertEqual(radio.lookups, 0)
        voice.setRemoteAudioEnabled(true)
        connection.setPoweredOn(true)
        XCTAssertEqual(radio.connections, [id])
        voice.setRemoteAudioEnabled(false)
        XCTAssertEqual(radio.disconnections, [id])
        voice.setG10Sources(.disconnected)
        voice.setG10Sources(.single("remote-a"))
        clock.advance(30)
        XCTAssertEqual(radio.lookups, 1)
        voice.stop()
        voice.setRemoteAudioEnabled(true)
        connection.setPoweredOn(true)
        XCTAssertEqual(radio.connections, [id], "A suspended voice service must stay suspended")
    }

    func testG10WaitsForOneNamedConnectedPeripheralEvenWithACachedUUID() {
        let profile = RemoteProfiles.g10sProBT
        let clock = TestClock(), radio = Radio()
        let suite = "RcHarness.VoiceConnection." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let first = UUID(), second = UUID()
        defaults.set(first.uuidString, forKey: SettingsKeys.voicePeripheralUUID(profileID: profile.id))
        defaults.set(second.uuidString, forKey: SettingsKeys.voicePeripheralUUID)
        radio.remembered = [first, second]
        radio.candidates = [.init(id: UUID(), name: "T1-Remote"), .init(id: UUID(), name: nil),
                            .init(id: UUID(), name: "hid_mouse"), .init(id: UUID(), name: "Chromecast Remote")]
        let connection = RemoteVoiceConnectionController(profile: profile, defaults: defaults,
            transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        var statuses: [String] = []
        connection.onStatus = { statuses.append($0) }
        connection.setG10Sources(.single("remote-a"))
        connection.start()
        connection.setPoweredOn(true)
        connection.discovered(.init(id: second, name: nil), hasVoiceService: true)
        connection.discovered(.init(id: first, name: "G10_REMOTE"), hasVoiceService: true)
        XCTAssertTrue(radio.connections.isEmpty, "An advertisement or cached ID cannot establish a live G10")
        XCTAssertEqual(radio.scans, 0)
        radio.candidates.append(.init(id: first, name: "G10_REMOTE"))
        radio.candidates.append(.init(id: second, name: "G10_REMOTE"))
        clock.advance(10)
        XCTAssertTrue(radio.connections.isEmpty, "A remembered UUID cannot resolve two matching G10s")
        XCTAssertEqual(statuses.count, 2, "Do not repeat the same status while waiting")
        radio.candidates.removeLast()
        clock.advance(2)
        XCTAssertTrue(radio.connections.isEmpty, "No confirmed pair yet; recheck the remaining candidate")
        clock.advance(2)
        XCTAssertEqual(radio.connections, [first])
        connection.handshakeSucceeded(first)
        clock.advance(30)
        XCTAssertEqual(connection.remoteID, first)
        XCTAssertEqual(defaults.string(forKey: SettingsKeys.voicePeripheralUUID), second.uuidString)
        connection.stop()
    }

    func testConnectedGoogleRemoteBypassesStaleScopedAndLegacyCache() {
        for key in [SettingsKeys.voicePeripheralUUID(profileID: RemoteProfiles.googleG9N9N.id),
                    SettingsKeys.voicePeripheralUUID] {
            let clock = TestClock(), radio = Radio()
            let suite = "RcHarness.VoiceConnection." + UUID().uuidString
            let defaults = UserDefaults(suiteName: suite)!
            defer { defaults.removePersistentDomain(forName: suite) }
            let stale = UUID(), current = UUID()
            defaults.set(stale.uuidString, forKey: key)
            radio.remembered = [stale]
            radio.candidates = [.init(id: current, name: "Chromecast Remote")]
            let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.googleG9N9N, defaults: defaults,
                                                            transport: radio.transport, schedule: clock.schedule, now: { clock.time })
            connection.start()
            connection.setPoweredOn(true)
            XCTAssertEqual(radio.connections, [current], "The connected remote must be tried without waiting for cache timeouts")
            connection.handshakeSucceeded(current)
            clock.advance(60)
            XCTAssertEqual(radio.connections, [current])
            XCTAssertEqual(defaults.string(forKey: SettingsKeys.voicePeripheralUUID(profileID: RemoteProfiles.googleG9N9N.id)),
                           current.uuidString)
            XCTAssertNil(defaults.string(forKey: SettingsKeys.voicePeripheralUUID))
            connection.stop()
        }
    }

    func testConnectedGoogleRemoteAppearingAfterTimeoutBypassesSecondCacheAttempt() {
        let clock = TestClock(), radio = Radio()
        let suite = "RcHarness.VoiceConnection." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let stale = UUID(), current = UUID()
        defaults.set(stale.uuidString, forKey: SettingsKeys.voicePeripheralUUID(profileID: RemoteProfiles.googleG9N9N.id))
        radio.remembered = [stale]
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.googleG9N9N, defaults: defaults,
                                                        transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        connection.start()
        connection.setPoweredOn(true)
        XCTAssertEqual(radio.connections, [stale], "The cache still works when no connected candidate exists")
        radio.candidates = [.init(id: current, name: "Chromecast Remote")]
        clock.advance(21)
        XCTAssertEqual(radio.connections, [stale, current])
        connection.stop()
    }

    func testMultipleGoogleCandidatesOnlyUseCacheWhenItIsAmongConnectedCandidates() {
        let clock = TestClock(), radio = Radio()
        let suite = "RcHarness.VoiceConnection." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let stale = UUID(), first = UUID(), second = UUID()
        let key = SettingsKeys.voicePeripheralUUID(profileID: RemoteProfiles.googleG9N9N.id)
        defaults.set(stale.uuidString, forKey: key)
        radio.remembered = [stale, second]
        radio.candidates = [.init(id: first, name: "Chromecast Remote"), .init(id: second, name: "Chromecast Remote")]
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.googleG9N9N, defaults: defaults,
                                                        transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        connection.start()
        connection.setPoweredOn(true)
        XCTAssertTrue(radio.connections.isEmpty, "A stale cache must not bypass ambiguity between connected remotes")
        defaults.set(second.uuidString, forKey: key)
        clock.advance(10)
        XCTAssertEqual(radio.connections, [second], "A connected remembered remote can resolve multiple candidates")
        connection.stop()
    }

    func testUnresponsiveRememberedXiaomiRotatesToOtherConnectedCandidates() {
        let clock = TestClock(), radio = Radio()
        let suite = "RcHarness.VoiceConnection." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let remembered = UUID(), other = UUID()
        defaults.set(remembered.uuidString, forKey: SettingsKeys.voicePeripheralUUID(profileID: RemoteProfiles.xiaomiRC001.id))
        radio.remembered = [remembered]
        radio.candidates = [.init(id: other, name: "MI RC"), .init(id: remembered, name: "MI RC")]
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.xiaomiRC001, defaults: defaults,
                                                        transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        connection.start()
        connection.setPoweredOn(true)
        XCTAssertEqual(radio.connections, [remembered])
        clock.advance(21)
        XCTAssertEqual(radio.connections, [remembered, other], "A remembered candidate must not delay probing the remaining model")
        connection.stop()
    }

    func testWrongRememberedModelIsReleasedAndCorrectCandidateConnects() {
        let clock = TestClock()
        let radio = Radio()
        let suite = "RcHarness.VoiceConnection." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let wrong = UUID(), correct = UUID()
        let profile = RemoteProfiles.xiaomiRC003
        defaults.set(wrong.uuidString, forKey: SettingsKeys.voicePeripheralUUID(profileID: profile.id))
        radio.remembered = [wrong]
        radio.candidates = [.init(id: wrong, name: "MI RC"), .init(id: correct, name: "MI RC")]
        let connection = RemoteVoiceConnectionController(profile: profile, defaults: defaults, transport: radio.transport,
                                                        schedule: clock.schedule, now: { clock.time })
        connection.start()
        connection.setPoweredOn(true)
        XCTAssertEqual(radio.connections, [wrong])
        var resets = 0
        connection.onReset = { resets += 1 }
        connection.rejected(wrong, message: "型号不符")
        XCTAssertNil(connection.remoteID)
        XCTAssertEqual(radio.disconnections, [wrong])
        XCTAssertEqual(resets, 1)
        clock.advance(1)
        XCTAssertEqual(radio.connections, [wrong, correct])
        // A late disconnect from the rejected peripheral cannot reset the new one.
        connection.failed(wrong)
        XCTAssertEqual(connection.remoteID, correct)
        connection.handshakeSucceeded(correct)
        clock.advance(60)
        XCTAssertEqual(connection.remoteID, correct, "The stale deadline must be cancelled")
        XCTAssertEqual(defaults.string(forKey: SettingsKeys.voicePeripheralUUID(profileID: profile.id)), correct.uuidString)
        connection.stop()
    }

    func testMultipleCandidatesAutomaticallyRecoverWhenOnlyOneRemains() {
        let clock = TestClock(), radio = Radio()
        let suite = "RcHarness.VoiceConnection." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let first = UUID(), second = UUID()
        radio.candidates = [.init(id: first, name: "Chromecast Remote"), .init(id: second, name: "Chromecast Remote")]
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.googleG9N9N, defaults: defaults,
                                                        transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        connection.start()
        connection.setPoweredOn(true)
        XCTAssertTrue(radio.connections.isEmpty)
        radio.candidates.removeLast()
        clock.advance(10)
        XCTAssertEqual(radio.connections, [first])
        connection.stop()
        clock.advance(100)
        XCTAssertEqual(radio.connections, [first], "Stopping cancels both fallback and connection deadlines")
    }

    func testTwoConnectedXiaomiModelsAreProbedUntilSelectedModelIsFound() {
        let clock = TestClock(), radio = Radio()
        let suite = "RcHarness.VoiceConnection." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let pro = UUID(), standard = UUID()
        radio.candidates = [.init(id: pro, name: "小米蓝牙语音遥控器"),
                            .init(id: standard, name: "小米蓝牙语音遥控器")]
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.xiaomiRC001, defaults: defaults,
                                                        transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        connection.start()
        connection.setPoweredOn(true)
        XCTAssertEqual(radio.connections, [pro], "Read the candidate's model instead of waiting for one remote to disconnect")
        connection.rejected(pro, message: "检测到 RC003，与 RC001 不符")
        clock.advance(1)
        XCTAssertEqual(radio.connections, [pro, standard])
        connection.handshakeSucceeded(standard)
        clock.advance(60)
        XCTAssertEqual(connection.remoteID, standard)
        XCTAssertEqual(defaults.string(forKey: SettingsKeys.voicePeripheralUUID(profileID: RemoteProfiles.xiaomiRC001.id)), standard.uuidString)
        connection.stop()
    }

    func testUnresponsiveXiaomiCandidatesDoNotStarveTheRemainingRemote() {
        let clock = TestClock(), radio = Radio()
        let suite = "RcHarness.VoiceConnection." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let ids = [UUID(), UUID(), UUID()]
        radio.candidates = ids.map { .init(id: $0, name: "MI RC") }
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.xiaomiRC001, defaults: defaults,
                                                        transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        connection.start()
        connection.setPoweredOn(true)
        clock.advance(21)
        XCTAssertEqual(radio.connections, Array(ids.prefix(2)))
        clock.advance(22)
        XCTAssertEqual(radio.connections, ids)
        connection.handshakeSucceeded(ids[2])
        clock.advance(60)
        XCTAssertEqual(connection.remoteID, ids[2])
        connection.stop()
    }

    func testConnectionTimeoutRetriesAndRejectedIdentityExpires() {
        let clock = TestClock(), radio = Radio()
        let suite = "RcHarness.VoiceConnection." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let id = UUID()
        radio.candidates = [.init(id: id, name: "MI RC")]
        let connection = RemoteVoiceConnectionController(profile: RemoteProfiles.xiaomiRC001, defaults: defaults,
                                                        transport: radio.transport, schedule: clock.schedule, now: { clock.time })
        connection.start()
        connection.setPoweredOn(true)
        clock.advance(20)
        XCTAssertNil(connection.remoteID)
        clock.advance(1)
        XCTAssertEqual(radio.connections, [id, id])
        connection.rejected(id, message: "型号不符")
        clock.advance(2)
        XCTAssertNil(connection.remoteID)
        XCTAssertGreaterThan(radio.scans, 0)
        connection.discovered(.init(id: id, name: "MI RC"), hasVoiceService: true)
        XCTAssertNil(connection.remoteID, "Rejected advertisements must respect the cooldown")
        clock.advance(30)
        XCTAssertEqual(connection.remoteID, id, "A cooldown must not blacklist a device forever")
        connection.stop()
    }

    func testRememberedDevicesAreScopedAndPowerOffCancelsWork() {
        let clock = TestClock(), radio = Radio()
        let suite = "RcHarness.VoiceConnection." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let firstID = UUID(), secondID = UUID()
        let first = RemoteProfiles.xiaomiRC001, second = RemoteProfiles.googleG9N9N
        defaults.set(firstID.uuidString, forKey: SettingsKeys.voicePeripheralUUID(profileID: first.id))
        defaults.set(secondID.uuidString, forKey: SettingsKeys.voicePeripheralUUID(profileID: second.id))
        radio.remembered = [firstID, secondID]
        let connection = RemoteVoiceConnectionController(profile: second, defaults: defaults, transport: radio.transport,
                                                        schedule: clock.schedule, now: { clock.time })
        connection.start()
        connection.setPoweredOn(true)
        XCTAssertEqual(radio.connections, [secondID])
        connection.setPoweredOn(false)
        clock.advance(100)
        XCTAssertEqual(radio.connections, [secondID])
        connection.setPoweredOn(true)
        XCTAssertEqual(radio.connections, [secondID, secondID])
        XCTAssertEqual(defaults.string(forKey: SettingsKeys.voicePeripheralUUID(profileID: first.id)), firstID.uuidString)
        connection.stop()
    }
}

final class RemoteVoiceIdentityTests: XCTestCase {
    func testG10RequiresBothTheConnectedNameAndCapturedPnPIdentity() {
        let profile = RemoteProfiles.g10sProBT
        let pnp = Data([1, 0x0A, 0x62, 0x07, 0x04, 0, 0])
        for pnpFirst in [false, true] {
            var identity = RemoteVoiceIdentity(profile: profile)
            identity.receiveModel("hid_mouse")
            XCTAssertFalse(identity.confirmed)
            XCTAssertFalse(identity.rejected)
            if pnpFirst { identity.receivePnP(pnp) }
            else { identity.receiveName(" G10_REMOTE ") }
            XCTAssertFalse(identity.confirmed)
            XCTAssertFalse(identity.rejected)
            if pnpFirst { identity.receiveName("G10_REMOTE") }
            else { identity.receivePnP(pnp) }
            XCTAssertTrue(identity.confirmed)
            XCTAssertFalse(identity.rejected)
        }

        for name in [nil, "T1-Remote", "hid_mouse", "G10_REMOTE Keyboard"] as [String?] {
            var identity = RemoteVoiceIdentity(profile: profile)
            identity.receiveName(name)
            identity.receiveModel("hid_mouse")
            identity.receivePnP(pnp)
            XCTAssertFalse(identity.confirmed)
            XCTAssertTrue(identity.rejected)
        }
        for invalid in [pnp.dropLast(), Data([0, 0x0A, 0x62, 0x07, 0x04, 0, 0]),
                        Data([1, 0x0B, 0x62, 0x07, 0x04, 0, 0]), Data([1, 0x0A, 0x62, 0x08, 0x04, 0, 0])] {
            var identity = RemoteVoiceIdentity(profile: profile)
            identity.receiveName("G10_REMOTE")
            identity.receiveModel("hid_mouse")
            identity.receivePnP(invalid)
            XCTAssertFalse(identity.confirmed)
            XCTAssertTrue(identity.rejected)
        }
    }

    func testChromecastPnPAndModelRepliesMayCompleteInEitherOrder() {
        let pnp = Data([2, 0xD1, 0x18, 0x50, 0x94, 0, 1])
        for pnpFirst in [false, true] {
            var identity = RemoteVoiceIdentity(profile: RemoteProfiles.googleG9N9N)
            if pnpFirst { identity.receivePnP(pnp) }
            identity.receiveModel("firmware-specific model")
            XCTAssertFalse(identity.rejected)
            if !pnpFirst { identity.receivePnP(pnp) }
            XCTAssertTrue(identity.confirmed)
            XCTAssertFalse(identity.rejected)
        }
        var unknown = RemoteVoiceIdentity(profile: RemoteProfiles.googleG9N9N)
        unknown.receiveModel("unknown")
        XCTAssertFalse(unknown.rejected)
        unknown.receivePnP(Data())
        XCTAssertTrue(unknown.rejected)
    }

    func testPnPCannotBypassStrictXiaomiModelValidation() {
        for profile in [RemoteProfiles.xiaomiRC001, RemoteProfiles.xiaomiRC003] {
            var identity = RemoteVoiceIdentity(profile: profile)
            identity.receivePnP(Data([2, 0xD1, 0x18, 0x50, 0x94, 0, 1]))
            XCTAssertFalse(identity.confirmed)
            identity.receiveModel("incorrect")
            XCTAssertTrue(identity.rejected)
            identity.receiveModel(" \(profile.model)\u{0}\n")
            XCTAssertTrue(identity.confirmed)
        }
    }

    func testCapturedChromecastA0IdentityAcceptsPnPInEitherReplyOrder() {
        let pnp = Data([1, 0xD1, 0x18, 0x50, 0x94, 0x10, 1])
        for pnpFirst in [false, true] {
            var identity = RemoteVoiceIdentity(profile: RemoteProfiles.googleG9N9N)
            if pnpFirst { identity.receivePnP(pnp) }
            identity.receiveModel("A0")
            XCTAssertFalse(identity.rejected)
            if !pnpFirst { identity.receivePnP(pnp) }
            XCTAssertTrue(identity.confirmed)
            XCTAssertEqual(identity.model, "A0")
        }
        // A0 alone is not a model identity: still require the exact PnP match.
        var unknown = RemoteVoiceIdentity(profile: RemoteProfiles.googleG9N9N)
        unknown.receiveModel("A0")
        unknown.receivePnP(Data([1, 0xD1, 0x18, 0x51, 0x94, 0x10, 1]))
        XCTAssertFalse(unknown.confirmed)
        XCTAssertTrue(unknown.rejected)
    }
}
