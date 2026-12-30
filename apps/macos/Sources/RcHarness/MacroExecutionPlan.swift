import Foundation

enum MacroExecutionError: LocalizedError, Equatable {
    case circularReference(String)
    case missingReference
    case tooManySteps
    case unsupportedAction

    var errorDescription: String? {
        switch self {
        case .circularReference(let name): tr("组合动作「\(name)」存在循环引用，请修改后重试。", "“\(name)” contains a circular reference. Edit the macro and try again.")
        case .missingReference: tr("组合动作中的引用未设置或已删除，请重新选择。", "A macro reference is missing or was deleted. Select another item.")
        case .tooManySteps: tr("组合动作展开后超过 100 个步骤，请减少步骤或嵌套调用。", "This macro expands to over 100 steps. Remove steps or nested macros.")
        case .unsupportedAction: tr("组合动作不支持模式切换、切换应用、打开应用列表、唤出常用语或查看快捷键，请移除该步骤后重试。", "Macros can’t switch modes or apps, open the app list or phrases, or show shortcuts. Remove this step and try again.")
        }
    }
}

/// Expand a snapshot before scheduling so nested calls never restart the runner.
struct MacroExecutionPlan {
    struct Event: Equatable {
        let mapping: ButtonMapping
        let offset: TimeInterval
        let text: String?
    }

    let events: [Event]
    let duration: TimeInterval

    init(_ macro: SavedMacro, macros: [SavedMacro], phrases: [SavedPhrase] = []) throws {
        lazy var byID = Dictionary(macros.lazy.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        lazy var phrasesByID = Dictionary(phrases.lazy.map { ($0.id.uuidString, $0.text) }, uniquingKeysWith: { first, _ in first })
        try self.init(macro, resolveMacro: { byID[$0] }, phraseText: { phrasesByID[$0] })
    }

    /// Resolve synchronously. The scheduled events retain only the values captured here.
    init(_ macro: SavedMacro, resolveMacro: (UUID) -> SavedMacro?, phraseText: (String) -> String?) throws {
        var events: [Event] = []
        var offset: TimeInterval = 0
        var remainingSteps = 100
        var path = Set<UUID>()

        func expand(_ macro: SavedMacro) throws {
            for step in macro.steps {
                guard remainingSteps > 0 else { throw MacroExecutionError.tooManySteps }
                remainingSteps -= 1
                guard !RemoteAction.interactiveActions.contains(step.mapping.action) else {
                    throw MacroExecutionError.unsupportedAction
                }
                if step.mapping.action == .macro {
                    guard let reference = step.mapping.referenceID.flatMap(UUID.init(uuidString:)),
                          let child = resolveMacro(reference) else { throw MacroExecutionError.missingReference }
                    path.insert(macro.id)
                    guard !path.contains(child.id) else { throw MacroExecutionError.circularReference(child.name) }
                    try expand(child)
                    path.remove(macro.id)
                } else {
                    var text: String?
                    if step.mapping.action == .phrase {
                        guard let id = step.mapping.referenceID, let phrase = phraseText(id) else {
                            throw MacroExecutionError.missingReference
                        }
                        text = phrase
                    }
                    events.append(Event(mapping: step.mapping, offset: offset, text: text))
                }
                offset += min(10, max(0, step.delay.isFinite ? step.delay : 0))
            }
        }

        try expand(macro)
        self.events = events
        duration = offset
    }
}

/// Walk from a referenced action to its callers, including indirect callers.
/// These are exactly the choices that would create a cycle in the editor.
struct MacroDependencies {
    private var callers: [UUID: [UUID]] = [:]

    init(_ macros: some Sequence<SavedMacro>) {
        for macro in macros {
            for step in macro.steps where step.mapping.action == .macro {
                if let id = step.mapping.referenceID.flatMap(UUID.init(uuidString:)) {
                    callers[id, default: []].append(macro.id)
                }
            }
        }
    }

    func includingCallers(of roots: Set<UUID>) -> Set<UUID> {
        var pending = Array(roots)
        var visited = roots
        while let id = pending.popLast() {
            for caller in callers[id] ?? [] where visited.insert(caller).inserted {
                pending.append(caller)
            }
        }
        return visited
    }
}
