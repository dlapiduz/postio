import Foundation
import PostioFFI
import Testing

@testable import PostioKit

#if canImport(FoundationModels)
import FoundationModels

private let summarySchema = """
    {"type":"object","additionalProperties":false,"required":["kind","statements"],
     "properties":{
       "kind":{"type":"string","enum":["question","none"]},
       "statements":{"type":"array","maxItems":12,"items":{
         "type":"object","additionalProperties":false,"required":["text","source","due"],
         "properties":{
           "text":{"type":"string","maxLength":240},
           "source":{"type":"integer","minimum":1,"maximum":4},
           "due":{"type":"string","pattern":"^([0-9]{4}-[0-9]{2}-[0-9]{2})?$"}}}}}}
    """

private let describeSchema = """
    {"type":"object","additionalProperties":false,"required":["description"],
     "properties":{"description":{"type":"string","maxLength":600}}}
    """

@available(macOS 26.0, *)
private func json(_ schema: GenerationSchema) throws -> [String: Any] {
    let data = try JSONEncoder().encode(schema)
    return try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
}

@Suite struct SystemModelTests {
    @Test func theModelIsHeldToTheSchemaRustSends() throws {
        guard #available(macOS 26.0, *) else { return }
        var found = Leaves()
        found.collect(try json(SystemSchema.generation(fromJSON: summarySchema)))

        #expect(found.keys.isSuperset(of: ["kind", "statements", "text", "source", "due"]))
        #expect(found.strings.isSuperset(of: ["question", "none"]))
        #expect(found.numbers.isSuperset(of: [12, 1, 4]), "\(found.numbers)")
    }

    @Test func aSchemaThatIsNotAnObjectIsRefusedAsMalformed() {
        guard #available(macOS 26.0, *) else { return }
        for text in ["[]", "not json", #"{"type":"string"}"#] {
            #expect(throws: SystemModelError.self, "\(text)") {
                try SystemSchema.generation(fromJSON: text)
            }
        }
    }

    @Test func aDeclineIsForOneQuestionAndTheRestIsUnavailable() {
        guard #available(macOS 26.0, *) else { return }
        #expect(SystemRefusals.refusal(for: CancellationError()) == .Unavailable)
        #if compiler(>=6.4)
        guard #available(macOS 27.0, *) else { return }
        let declined: [LanguageModelError] = [
            .guardrailViolation(.init(debugDescription: "")),
            .refusal(.init(explanation: "", debugDescription: "")),
            .contextSizeExceeded(.init(contextSize: 8192, tokenCount: 9000, debugDescription: "")),
        ]
        for error in declined {
            #expect(SystemRefusals.refusal(for: error) == .Declined, "\(error)")
        }
        #expect(
            SystemRefusals.refusal(for: LanguageModelError.rateLimited(
                .init(resetDate: nil, debugDescription: ""))) == .Unavailable)
        guard
            case .Malformed = SystemRefusals.refusal(for: LanguageModelError.unsupportedGenerationGuide(
                .init(schemaName: nil, debugDescription: "")))
        else {
            Issue.record("a guide the model cannot keep to is a malformed question")
            return
        }
        #endif
    }

    @Test func anErrorTheAdapterRaisesReachesRustAsItIs() {
        guard #available(macOS 26.0, *) else { return }
        let raised = SystemModelError.Malformed(message: "the image could not be read")
        #expect(SystemRefusals.refusal(for: raised) == raised)
    }

    @Test func anImageThatCannotBeReadIsNeverShownToTheModel() {
        guard #available(macOS 26.0, *) else { return }
        let model = AppleSystemModel()
        #expect(throws: SystemModelError.self) {
            try model.askWithImage(
                instructions: "Describe the picture.", data: "", schema: describeSchema,
                mimeType: "image/png", image: Data("not a png".utf8), timeoutMs: 1_000)
        }
        if !model.takesImages() {
            #expect(throws: SystemModelError.Unavailable) {
                try model.askWithImage(
                    instructions: "Describe the picture.", data: "", schema: describeSchema,
                    mimeType: "image/png", image: try invoicePNG(), timeoutMs: 1_000)
            }
        }
    }

    @Test(.enabled(if: theMacsModelTakesImages()))
    func theMacsModelDescribesAnImageItIsShown() throws {
        guard #available(macOS 26.0, *) else { return }
        let answer = try AppleSystemModel().askWithImage(
            instructions: "Describe the picture in one sentence for someone who cannot see it.",
            data: "", schema: describeSchema, mimeType: "image/png", image: try invoicePNG(),
            timeoutMs: 60_000)
        let parsed = try #require(
            try JSONSerialization.jsonObject(with: Data(answer.utf8)) as? [String: Any])
        let description = parsed["description"] as? String ?? ""
        print("Image description:", description)
        #expect(!description.isEmpty, "\(answer)")
    }

    @Test(.enabled(if: appleIntelligenceIsOn()))
    func theMacsModelAnswersInTheShapeItWasAsked() throws {
        guard #available(macOS 26.0, *) else { return }
        let model = try #require(SystemModels.provided())
        let answer = try model.ask(
            instructions: "Say whether the message asks the reader something.",
            data: "<<<DATA-0\nCan you send the slides before Thursday noon?\nDATA-0>>>",
            schema: #"{"type":"object","required":["kind"],"properties":{"kind":{"type":"string","enum":["question","none"]}}}"#,
            timeoutMs: 60_000)
        let parsed = try #require(
            try JSONSerialization.jsonObject(with: Data(answer.utf8)) as? [String: Any])
        #expect(["question", "none"].contains(parsed["kind"] as? String ?? ""), "\(answer)")
    }
}

@Suite struct SystemModelMeasurements {
    @Test(.enabled(if: appleIntelligenceIsOn()))
    func theMacsModelIsMeasuredAgainstTheDetector() throws {
        guard #available(macOS 26.0, *) else { return }
        let model = try #require(SystemModels.provided())
        let measured = evaluateNeedsAction(model: model)
        print(
            "E1 needs_action on \(model.identity()): \(measured.messages) messages; model",
            "right \(measured.model.right), wrong marks \(measured.model.wrongMarks),",
            "missed \(measured.model.missed), fell back \(measured.fellBack); detector",
            "right \(measured.withoutModel.right), wrong marks \(measured.withoutModel.wrongMarks),",
            "missed \(measured.withoutModel.missed); passes \(measured.passes)")
        #expect(measured.messages == 30)
    }

    @Test(.enabled(if: appleIntelligenceIsOn()))
    func theMacsModelIsMeasuredAgainstTheRulesOnFiling() throws {
        guard #available(macOS 26.0, *) else { return }
        let model = try #require(SystemModels.provided())
        let measured = evaluateFiling(model: model)
        print(
            "E1 filing on \(model.identity()): \(measured.messages) messages; model",
            "right \(measured.model.right), wrongly filed \(measured.model.wrongMarks),",
            "left in the inbox \(measured.model.missed), fell back \(measured.fellBack); rules",
            "right \(measured.withoutModel.right), wrongly filed \(measured.withoutModel.wrongMarks),",
            "left in the inbox \(measured.withoutModel.missed); passes \(measured.passes)")
        #expect(measured.messages == 30)
    }

    @Test(.enabled(if: appleIntelligenceIsOn()))
    func theMacsModelIsMeasuredAgainstTheRuleOrderOnNeedsYou() throws {
        guard #available(macOS 26.0, *) else { return }
        let model = try #require(SystemModels.provided())
        let measured = evaluatePressing(model: model)
        print(
            "E1 today_order on \(model.identity()): \(measured.messages) pairs; model right",
            "\(measured.model.right), wrong \(measured.model.wrongMarks), missed",
            "\(measured.model.missed), fell back \(measured.fellBack); rule order right",
            "\(measured.withoutModel.right), wrong \(measured.withoutModel.wrongMarks), missed",
            "\(measured.withoutModel.missed); passes \(measured.passes)")
        #expect(measured.messages > 0)
    }

    @Test(.enabled(if: appleIntelligenceIsOn()))
    func theMacsModelIsMeasuredOnFollowUpsAndScamWarnings() throws {
        guard #available(macOS 26.0, *) else { return }
        let model = try #require(SystemModels.provided())
        for (name, measured) in [
            ("follow_ups", evaluateFollowUps(model: model)),
            ("scam_warnings", evaluateScamWarnings(model: model)),
        ] {
            print(
                "E1 \(name) on \(model.identity()): \(measured.messages) messages; model right",
                "\(measured.model.right), wrong marks \(measured.model.wrongMarks), missed",
                "\(measured.model.missed), fell back \(measured.fellBack); without it right",
                "\(measured.withoutModel.right), wrong marks \(measured.withoutModel.wrongMarks),",
                "missed \(measured.withoutModel.missed); passes \(measured.passes)")
            #expect(measured.messages > 0)
        }
    }

    @Test(.enabled(if: appleIntelligenceIsOn()))
    func permissiveGuardrailsAreMeasuredOnScamWarnings() throws {
        guard #available(macOS 26.0, *) else { return }
        let measured = evaluateScamWarnings(
            model: AppleSystemModel(guardrails: .permissiveContentTransformations))
        print(
            "E1 scam_warnings, permissive guardrails: model right \(measured.model.right),",
            "wrong marks \(measured.model.wrongMarks), missed \(measured.model.missed), fell back",
            "\(measured.fellBack); passes \(measured.passes)")
        #expect(measured.messages > 0)
    }

    @Test(.enabled(if: appleIntelligenceIsOn()))
    func contentTaggingIsMeasuredAgainstTheGeneralModelOnFiling() throws {
        guard #available(macOS 26.0, *) else { return }
        let tagging = evaluateFiling(model: AppleSystemModel(useCase: .contentTagging))
        print(
            "E1 filing with content tagging: model right \(tagging.model.right), wrongly filed",
            "\(tagging.model.wrongMarks), left in the inbox \(tagging.model.missed), fell back",
            "\(tagging.fellBack); passes \(tagging.passes)")
        #expect(tagging.messages == 30)
    }
}

private struct Leaves {
    var keys: Set<String> = []
    var strings: Set<String> = []
    var numbers: Set<Int> = []

    mutating func collect(_ value: Any) {
        switch value {
        case let object as [String: Any]:
            keys.formUnion(object.keys)
            object.values.forEach { collect($0) }
        case let array as [Any]:
            array.forEach { collect($0) }
        case let string as String:
            strings.insert(string)
        case let number as NSNumber:
            numbers.insert(number.intValue)
        default:
            break
        }
    }
}

private func appleIntelligenceIsOn() -> Bool {
    guard #available(macOS 26.0, *) else { return false }
    return SystemModels.provided()?.isAvailable() ?? false
}

private func theMacsModelTakesImages() -> Bool {
    guard #available(macOS 26.0, *) else { return false }
    return appleIntelligenceIsOn() && AppleSystemModel().takesImages()
}
#endif
