import AppKit
import XCTest
@testable import RcHarness

@MainActor
final class SiriRemoteTests: XCTestCase {
    private let remotes = [RemoteProfiles.siriRemote2, RemoteProfiles.siriRemote3, RemoteProfiles.siriRemote4]

    func testOnlyMatchingGenerationClaimsTheButtonInterfaceWithoutBLEConfirmation() {
        XCTAssertEqual(remotes.map(\.model), ["A2540", "A2854", "A3592"])
        for (remote, product) in zip(remotes, [0x0314, 0x0315, 0x0316]) {
            XCTAssertEqual(remote.hidMatching as? [[String: Int]], [[
                "VendorID": 0x004C, "ProductID": product, "PrimaryUsagePage": 12, "PrimaryUsage": 1
            ]])
            let device = RemoteHIDPresence.Device(vendorID: 0x004C, productID: product, name: "serial", physicalID: "1")
            XCTAssertEqual(RemoteHIDPresence.connectedProfiles(devices: [device], profiles: RemoteProfiles.all,
                                                              confirmedModelNumber: nil), [remote.id])
            XCTAssertTrue(remote.matchesHIDDevice(vendorID: device.vendorID, productID: product, name: nil,
                confirmedModelNumber: nil, deviceModelNumber: nil, isOnlyCandidate: false))
            XCTAssertFalse(remote.matchesHID(vendorID: 0x004C, productID: 0x026D, name: "Siri Remote"))
            XCTAssertFalse(remote.matchesHID(vendorID: 0x05AC, productID: product, name: "Apple TV Remote"))
            XCTAssertEqual(remote.pairingButtons, [.buttonB, .rightShoulder])
            XCTAssertEqual(remote.validation, .awaitingHardware)
            XCTAssertFalse(remote.supportsBLEVoice)
            XCTAssertFalse(remote.adapter.usesATVVVoiceButton)
        }
    }

    func testAllThirteenButtonsIncludingSideKeyUseIndependentDownAndUpEvents() {
        let buttons: [(UInt32, UInt32, ControllerInput)] = [
            (1, 0x86, .buttonB), (12, 0x30, .power), (12, 0x80, .buttonA), (12, 0x60, .home),
            (12, 0x42, .dpadUp), (12, 0x43, .dpadDown), (12, 0x44, .dpadLeft), (12, 0x45, .dpadRight),
            (12, 0x04, .options), (12, 0xCD, .playPause), (12, 0xE2, .mute),
            (12, 0xE9, .rightShoulder), (12, 0xEA, .leftShoulder)
        ]
        for remote in remotes {
            XCTAssertEqual(Set(remote.inputs), Set(buttons.map { $0.2 }))
            let parser = XiaomiRemoteHIDParser(profile: remote)
            for mode: VoiceTriggerMode in [.hold, .tap] {
                parser.voiceMode = mode
                for value in [1, 0] {
                    for (page, usage, input) in buttons {
                        XCTAssertEqual(parser.parse(usagePage: page, usage: usage, value: value),
                                       [.init(input: input, isPressed: value == 1)], remote.id)
                    }
                }
                XCTAssertTrue(parser.reset().isEmpty)
                XCTAssertTrue(parser.parse(usagePage: 12, usage: 0xCF, value: 1).isEmpty)
                XCTAssertTrue(parser.parse(usagePage: 7, usage: 0x3E, value: 1).isEmpty)
            }
            let sources = RemoteVolumeSuppression.sources(for: remote)
            XCTAssertTrue(sources.contains(0xC00000004))
            XCTAssertFalse(sources.contains(0x70000003E))
            XCTAssertTrue(RemoteVolumeSuppression.inactiveVoiceSources(for: remote).isEmpty)
        }
        XCTAssertFalse(RemoteVolumeSuppression.sources.contains(0xC00000004))
    }

    func testHostVoiceNeedsNoBLEOrAudioAndPreservesTheUsersMicrophoneSetting() {
        let suite = "RcHarness.SiriRemoteTests." + UUID().uuidString
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.bluetoothGranted = false
        model.microphoneGranted = false
        model.inputGranted = true
        model.accessibilityGranted = true
        model.outputDevices = []
        model.audioOutputState = .failed("previous receiver")
        for remote in remotes {
            model.selectRemoteProfile(remote.id)
            XCTAssertFalse(model.setupReadiness.remote)
            model.setConnected(true)
            model.useRemoteMicrophone = true
            XCTAssertFalse(model.useRemoteMicrophone)
            XCTAssertFalse(model.setup.usesRemoteMicrophone)
            XCTAssertTrue(model.setupReadiness.ready)
            XCTAssertTrue(model.setupReadiness.outputHealthy)
            XCTAssertEqual(model.voiceMode, .hold)
            XCTAssertEqual(model.effectiveMapping[.options].action, .fn)
            model.voiceMode = .tap
            XCTAssertEqual(model.effectiveMapping[.options].shortcut, model.voiceTapShortcut)
        }
        model.flushPendingWrites()
        let restored = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        XCTAssertEqual(restored.remoteProfile, remotes.last)
        XCTAssertFalse(restored.useRemoteMicrophone)
        XCTAssertFalse(restored.setup.usesRemoteMicrophone)
        XCTAssertEqual(restored.voiceMode, .tap)
        restored.inputGranted = true
        restored.accessibilityGranted = true
        restored.bluetoothGranted = false
        restored.microphoneGranted = false
        XCTAssertTrue(restored.setupReadiness.permissions)
        restored.selectRemoteProfile(RemoteProfiles.xiaomiRC003.id)
        XCTAssertTrue(restored.useRemoteMicrophone)
        XCTAssertTrue(restored.setup.usesRemoteMicrophone)
        XCTAssertFalse(restored.setupReadiness.permissions)
        restored.useRemoteMicrophone = false
        restored.selectRemoteProfile(RemoteProfiles.siriRemote2.id)
        restored.selectRemoteProfile(RemoteProfiles.googleG9N9N.id)
        XCTAssertFalse(restored.useRemoteMicrophone)
    }

    func testEachGenerationPackagesOnlyTheFrontViewAndRetainsItsConnectorCaption() throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let script = try String(contentsOf: root.appendingPathComponent("scripts/build_app.sh"))
        XCTAssertEqual(remotes.map(\.modelCaption), ["A2540 · Lightning", "A2854 · USB-C", "A3592 · USB-C"])
        var images = Set<Data>()
        for (generation, remote) in zip(2...4, remotes) {
            let name = remote.artwork.assetName
            XCTAssertEqual(name, "controller-dashboard-siri-remote-\(generation).png")
            XCTAssertTrue(script.contains(name))
            let data = try Data(contentsOf: root.appendingPathComponent("assets/app/" + name))
            XCTAssertTrue(images.insert(data).inserted)
            let image = try XCTUnwrap(NSBitmapImageRep(data: data))
            let bounds = CGRect(x: 0, y: 0, width: image.pixelsWide, height: image.pixelsHigh)
            XCTAssertEqual(bounds.size, CGSize(width: 248, height: 945))
            XCTAssertEqual(RemoteArtworkView.artworkAspectRatio(for: remote.artwork), bounds.width / bounds.height)
            func hit(_ x: CGFloat, _ y: CGFloat) -> ControllerInput? {
                RemoteArtworkView.input(at: CGPoint(x: x, y: y), in: bounds, artwork: remote.artwork)
            }
            XCTAssertEqual(hit(218, 198), .dpadRight)
            XCTAssertEqual(hit(245, 198), .options)
            XCTAssertEqual(hit(174, 507), .rightShoulder)
            XCTAssertEqual(hit(174, 514), .leftShoulder)
            XCTAssertNil(hit(122, 920))
        }
    }

    func testDiagramCoversEveryControlOnceAndConnectorsHitTheirButtons() throws {
        for profile in remotes {
            let layout = MappingLayout(size: CGSize(width: 728, height: 532), profile: profile)
            let inputs = layout.leftInputs + layout.rightInputs + MappingLayout.directionInputs
            XCTAssertEqual(Set(inputs), Set(profile.inputs))
            XCTAssertEqual(inputs.count, 13)
            let bounds = RemoteArtworkView.artworkBounds(in: CGSize(width: 100, height: 400), artwork: profile.artwork)
            let connectors = RemoteArtworkView.connectorPositions(for: profile.artwork)
            for column in [layout.leftInputs, layout.rightInputs] {
                let heights = try column.map { try XCTUnwrap(connectors[$0]).y }
                XCTAssertEqual(heights, heights.sorted())
            }
            for positions in [connectors, RemoteArtworkView.markerPositions(for: profile.artwork)] {
                for input in inputs {
                    let marker = try XCTUnwrap(positions[input])
                    let p = CGPoint(x: bounds.minX + marker.x * bounds.width, y: bounds.minY + marker.y * bounds.height)
                    XCTAssertEqual(RemoteArtworkView.input(at: p, in: bounds, artwork: profile.artwork), input)
                }
            }
        }
    }
}
