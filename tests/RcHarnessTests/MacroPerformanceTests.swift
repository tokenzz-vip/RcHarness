import XCTest
@testable import RcHarness

@MainActor
final class MacroPerformanceTests: XCTestCase {
    /// Opt-in Release benchmark. Each sample traverses the whole library in order.
    func testMacroLibraryBenchmark() throws {
        guard let output = ProcessInfo.processInfo.environment["RC_HARNESS_LIBRARY_BENCHMARK"] else {
            throw XCTSkip("Set RC_HARNESS_LIBRARY_BENCHMARK to a result JSON path")
        }
        let suite = "RcHarness.MacroPerformance." + UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        var samples: [String: [Double]] = [:]

        func record(_ name: String, expected: Int, _ work: () throws -> Int) rethrows {
            for _ in 0..<7 {
                let start = ContinuousClock.now
                let result = try work()
                let elapsed = start.duration(to: .now).components
                samples[name, default: []].append(Double(elapsed.seconds) * 1_000 + Double(elapsed.attoseconds) / 1e15)
                XCTAssertEqual(result, expected)
            }
        }

        let presets = model.macros
        for count in [presets.count, 1_000] {
            if count > presets.count {
                var backup = model.configurationBackup()
                backup.macros += (presets.count..<count).map { SavedMacro(name: "Action \($0)") }
                backup.phrases = (0..<count).map { SavedPhrase(title: "Phrase \($0)", text: "Content \($0)") }
                try model.applyConfiguration(backup)
            }
            let macros = model.macros
            let buttons = macros.map { ButtonMapping(action: .macro, referenceID: $0.id.uuidString) }
            let phrases = model.phrases.map { ButtonMapping(action: .phrase, referenceID: $0.id.uuidString) }
            XCTAssertEqual(macros.count, count)
            record("normalize-\(count)", expected: count) {
                SavedMacro.normalizingNames(in: macros).count
            }
            try record("plans-\(count)", expected: macros.reduce(0) { $0 + $1.steps.count }) {
                var events = 0
                for button in buttons {
                    guard let macro = model.macro(for: button.referenceID) else { continue }
                    let plan = try model.executionPlan(for: macro)
                    events += plan.events.count
                }
                return events
            }
            record("titles-\(count)", expected: macros.reduce(0) { $0 + $1.name.utf8.count }) {
                buttons.reduce(0) { $0 + model.mappingTitle($1).utf8.count }
            }
            record("phrases-\(phrases.count)", expected: model.phrases.reduce(0) { $0 + $1.title.utf8.count }) {
                phrases.reduce(0) { $0 + model.mappingTitle($1).utf8.count }
            }
            var parent = 0
            record("nesting-\(count)", expected: count - 1) {
                defer { parent += 1 }
                return macros.reduce(0) { $0 + (model.canNestMacro($1.id, in: macros[parent].id) ? 1 : 0) }
            }
        }
        var imported = model.configurationBackup()
        for index in imported.phrases.indices {
            imported.phrases[index].text = String(repeating: "a", count: 8_192)
        }
        try model.applyConfiguration(imported)
        record("restore-1000", expected: imported.phrases.count) {
            RemoteDashboardModel(mapping: .defaults, defaults: defaults).phrases.count
        }
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try encoder.encode(samples).write(to: URL(fileURLWithPath: output))
    }
}
