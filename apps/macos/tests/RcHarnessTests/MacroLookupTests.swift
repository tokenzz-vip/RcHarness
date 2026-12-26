import XCTest
@testable import RcHarness

@MainActor
final class MacroLookupTests: XCTestCase {
    private let suite = "RcHarness.MacroLookup." + UUID().uuidString
    private var defaults: UserDefaults!

    override func setUp() async throws {
        defaults = UserDefaults(suiteName: suite)!
    }

    override func tearDown() async throws {
        defaults.removePersistentDomain(forName: suite)
    }

    private func call(_ id: UUID) -> MacroStep {
        MacroStep(mapping: ButtonMapping(action: .macro, referenceID: id.uuidString))
    }

    func testEditsRefreshNestedPlansAndKeepAlreadyScheduledValues() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let child = model.addMacro()
        let root = SavedMacro(name: "父", steps: [call(child), call(child)])
        let phrase = model.phrases[0]
        let step = MacroStep(mapping: ButtonMapping(action: .phrase, referenceID: phrase.id.uuidString), delay: 0.5)
        XCTAssertTrue(model.updateMacroSteps([step], for: child))
        let original = try model.executionPlan(for: root)
        model.phrases[0].text = "改写正文"
        model.phrases[0].title = "改写标题"
        XCTAssertEqual(model.mappingTitle(step.mapping), "改写标题")
        XCTAssertEqual(try model.executionPlan(for: root).events.map(\.text), ["改写正文", "改写正文"])
        XCTAssertTrue(model.renameMacro(child, name: "已修改"))
        XCTAssertEqual(model.mappingTitle(call(child).mapping), "已修改")
        XCTAssertTrue(model.updateMacroSteps([MacroStep(mapping: ButtonMapping(action: .copy))], for: child))
        XCTAssertEqual(try model.executionPlan(for: root).events.map(\.mapping.action), [.copy, .copy])
        XCTAssertEqual(original.events.map(\.text), [phrase.text, phrase.text])
        XCTAssertEqual(original.events.map(\.offset), [0, 0.65])
    }

    func testReplacementDeletionAndUndoRefreshLookupsBeforeCallbacks() throws {
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        let phrase = model.phrases[0]
        let child = model.macros[0]
        let root = model.macros[1]
        XCTAssertEqual(model.macro(for: child.id.uuidString), child)
        XCTAssertEqual(model.phrase(for: phrase.id.uuidString), phrase)
        XCTAssertTrue(model.canNestMacro(root.id, in: child.id))
        var backup = model.configurationBackup()
        backup.macros[0].name = "导入动作"
        backup.macros[1].steps = [call(child.id)]
        backup.phrases[0].text = "导入正文"
        var callbackRan = false
        model.onMappingChange = { _ in
            callbackRan = true
            XCTAssertEqual(model.macro(for: child.id.uuidString)?.name, "导入动作")
            XCTAssertEqual(model.phrase(for: phrase.id.uuidString)?.text, "导入正文")
            XCTAssertFalse(model.canNestMacro(root.id, in: child.id))
        }
        try model.applyConfiguration(backup)
        model.onMappingChange = nil
        XCTAssertTrue(callbackRan)
        let parent = try XCTUnwrap(model.macro(for: root.id.uuidString))
        XCTAssertTrue(model.deleteConfigurationObject(.macro(child.id)))
        XCTAssertNil(model.macro(for: child.id.uuidString))
        XCTAssertThrowsError(try model.executionPlan(for: parent)) {
            XCTAssertEqual($0 as? MacroExecutionError, .missingReference)
        }
        model.undoDeletion()
        XCTAssertEqual(try model.executionPlan(for: parent).events.first?.mapping, child.steps.first?.mapping)
        XCTAssertTrue(model.deleteConfigurationObject(.phrase(phrase.id)))
        XCTAssertNil(model.phrase(for: phrase.id.uuidString))
        model.undoDeletion()
        XCTAssertEqual(model.phrase(for: phrase.id.uuidString)?.text, "导入正文")
    }

    func testLegacyDuplicateIDsAndReferenceCaseKeepOriginalResolutionRules() throws {
        let id = try XCTUnwrap(UUID(uuidString: "ABCDEF01-0000-0000-0000-000000000001"))
        let first = SavedMacro(id: id, name: "首个", steps: [MacroStep(mapping: ButtonMapping(action: .copy))])
        let other = SavedMacro(name: "另一个")
        let duplicate = SavedMacro(id: id, name: "重复", steps: [call(other.id)])
        SettingsStorage.save([first, duplicate, other], SettingsKeys.Stored.macros, defaults: defaults)
        let model = RemoteDashboardModel(mapping: .defaults, defaults: defaults)
        model.phrases = [SavedPhrase(id: id, title: "一", text: "原文"), SavedPhrase(id: id, title: "二", text: "重复")]
        XCTAssertEqual(model.macro(for: id.uuidString), first)
        XCTAssertEqual(model.phrase(for: id.uuidString)?.text, "原文")
        XCTAssertTrue(model.canNestMacro(id, in: other.id))
        let lowercase = id.uuidString.lowercased()
        for reference in [nil, "", "bad", lowercase] as [String?] {
            XCTAssertNil(model.macro(for: reference))
            XCTAssertNil(model.phrase(for: reference))
        }
        let nested = SavedMacro(name: "子引用", steps: [MacroStep(mapping: ButtonMapping(action: .macro, referenceID: lowercase))])
        XCTAssertEqual(try model.executionPlan(for: nested).events.first?.mapping.action, .copy)
        let missing = SavedMacro(name: "文本", steps: [MacroStep(mapping: ButtonMapping(action: .phrase, referenceID: lowercase))])
        XCTAssertThrowsError(try model.executionPlan(for: missing))
    }

    func testReverseTraversalIncludesCyclesAndBranchesWithoutCrossingNamespaces() {
        let root = SavedMacro(name: "起点")
        var left = SavedMacro(name: "左", steps: [call(root.id)])
        let right = SavedMacro(name: "右", steps: [call(root.id)])
        let top = SavedMacro(name: "顶部", steps: [call(left.id), call(right.id), call(right.id)])
        left.steps.append(call(top.id))
        let phrase = SavedMacro(name: "文本", steps: [MacroStep(mapping: ButtonMapping(action: .phrase, referenceID: root.id.uuidString))])
        let dependencies = MacroDependencies([top, left, right, root, phrase])
        XCTAssertEqual(dependencies.includingCallers(of: [root.id]), [root.id, left.id, right.id, top.id])
        XCTAssertEqual(dependencies.includingCallers(of: [left.id]), [left.id, top.id])
        XCTAssertEqual(dependencies.includingCallers(of: [phrase.id]), [phrase.id])
    }

    func testNameRepairPreservesCaseComparisonSuffixReservationsAndArrayOrder() {
        let names = ["  ", "新组合动作", "Build", "BUILD", "build 2", " build ", "É", "e\u{301}", "Codex", "ChatGPT"]
        let macros = names.map { SavedMacro(name: $0) }
        let result = SavedMacro.normalizingNames(in: macros)
        XCTAssertEqual(result.map(\.name), ["新组合动作 2", "新组合动作", "Build", "BUILD 3", "build 2",
                                           "build 4", "É", "e\u{301} 2", "ChatGPT", "ChatGPT 2"])
        XCTAssertEqual(result.map(\.id), macros.map(\.id))
        XCTAssertEqual(SavedMacro.normalizingNames(in: result), result)
    }
}
