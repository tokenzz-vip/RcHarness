import SiriRemoteSupport
import XCTest
@preconcurrency import XPC

final class SiriSessionDirectoryTests: XCTestCase {
    private typealias Directory = SiriSessionDirectory

    private func listener() -> xpc_connection_t {
        let listener = xpc_connection_create(nil, .main)
        xpc_connection_set_event_handler(listener) { _ in }
        xpc_connection_activate(listener)
        return listener
    }

    private func assertDenied(_ reply: xpc_object_t, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertFalse(Directory.published(reply), file: file, line: line)
        XCTAssertFalse(Directory.isAbsent(reply), file: file, line: line)
        XCTAssertNil(Directory.resolve(reply), file: file, line: line)
    }

    func testLookupOnlyResolvesTheCurrentPublisherAndStaleClosureCannotRemoveItsReplacement() throws {
        let first = listener(), second = listener()
        defer { xpc_connection_cancel(first); xpc_connection_cancel(second) }
        let a = xpc_endpoint_create(first), b = xpc_endpoint_create(second)
        let owner = UUID(), other = UUID()
        let lookup = try XCTUnwrap(Directory.Request(Directory.lookup()))
        let publishA = try XCTUnwrap(Directory.Request(Directory.publish(a)))
        let publishB = try XCTUnwrap(Directory.Request(Directory.publish(b)))
        var registry = Directory.Registry()
        func find() -> xpc_object_t {
            registry.reply(to: lookup, owner: UUID(), user: 501, consoleUser: 501)
        }
        XCTAssertTrue(Directory.isAbsent(find()))
        let acknowledgement = registry.reply(to: publishA, owner: owner, user: 501, consoleUser: 501)
        XCTAssertTrue(Directory.published(acknowledgement))
        XCTAssertNil(Directory.Request(acknowledgement))
        assertDenied(registry.reply(to: publishB, owner: other, user: 501, consoleUser: 501))
        registry.remove(owner: other)
        XCTAssertTrue(Directory.resolve(find()) === a)
        registry.remove(owner: owner)
        XCTAssertTrue(Directory.isAbsent(find()))
        XCTAssertTrue(Directory.published(registry.reply(to: publishB, owner: other, user: 501, consoleUser: 501)))
        registry.remove(owner: owner)
        XCTAssertTrue(Directory.resolve(find()) === b)
        registry.remove(owner: other)
        XCTAssertTrue(Directory.isAbsent(find()))
    }

    func testBothRolesRequireTheSameNonRootConsoleUser() {
        let owner = UUID(), listener = listener()
        defer { xpc_connection_cancel(listener) }
        let publish = Directory.Request.publish(xpc_endpoint_create(listener))
        var registry = Directory.Registry()
        let invalid: [(uid_t, uid_t?)] = [(0, 0), (.max, .max), (501, nil), (501, 502)]
        for (user, console) in invalid {
            assertDenied(registry.reply(to: publish, owner: owner, user: user, consoleUser: console))
            assertDenied(registry.reply(to: .lookup, owner: UUID(), user: user, consoleUser: console))
        }
        XCTAssertTrue(Directory.published(registry.reply(to: publish, owner: owner, user: 501, consoleUser: 501)))
        assertDenied(registry.reply(to: .lookup, owner: UUID(), user: 502, consoleUser: 502))
        assertDenied(registry.reply(to: .lookup, owner: UUID(), user: 501, consoleUser: 502))
        assertDenied(registry.reply(to: publish, owner: UUID(), user: 502, consoleUser: 502))
        XCTAssertNotNil(Directory.resolve(registry.reply(to: .lookup, owner: UUID(), user: 501, consoleUser: 501)))
    }

    func testDirectoryRejectsMixedProtocolsAndInvalidTypes() throws {
        let command = try XCTUnwrap(SiriMicrophoneIPC.encode(SiriLiveCommand.seal))
        XCTAssertNil(Directory.Request(command))
        let lookup = Directory.lookup()
        XCTAssertNil(SiriMicrophoneIPC.decode(lookup, as: SiriServiceRequest.self))
        XCTAssertNil(SiriMicrophoneIPC.decode(lookup, as: SiriLiveCommand.self))
        xpc_dictionary_set_bool(lookup, "grant", true)
        XCTAssertNil(Directory.Request(lookup))
        XCTAssertNil(Directory.Request(Directory.publish(xpc_bool_create(true))))
        XCTAssertNil(Directory.Request(xpc_bool_create(true)))
        let malformed = xpc_dictionary_create_empty()
        xpc_dictionary_set_bool(malformed, "session.v1.lookup", false)
        XCTAssertNil(Directory.Request(malformed))
        xpc_dictionary_set_bool(malformed, "session.v1.absent", true)
        assertDenied(malformed)
        let badEndpoint = xpc_dictionary_create_empty()
        xpc_dictionary_set_string(badEndpoint, "session.v1.endpoint", "invalid")
        assertDenied(badEndpoint)
    }
}
