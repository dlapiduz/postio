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

@available(macOS 26.0, *)
private func json(_ schema: GenerationSchema) throws -> [String: Any] {
    let data = try JSONEncoder().encode(schema)
    return try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
}

@Suite struct SystemModelTests {
    @Test func theModelIsHeldToTheSchemaRustSends() throws {
        guard #available(macOS 26.0, *) else { return }
        let schema = try json(SystemSchema.generation(fromJSON: summarySchema))

        #expect(schema["required"] as? [String] == ["kind", "statements"])
        let properties = try #require(schema["properties"] as? [String: Any])
        let kind = try #require(properties["kind"] as? [String: Any])
        #expect(kind["enum"] as? [String] == ["question", "none"])
        let statements = try #require(properties["statements"] as? [String: Any])
        #expect(statements["maxItems"] as? Int == 12)

        let rows = try #require(schema["$defs"] as? [String: Any])
        let row = try #require(rows.values.first as? [String: Any])
        #expect(row["required"] as? [String] == ["text", "source", "due"])
        let source = try #require((row["properties"] as? [String: Any])?["source"] as? [String: Any])
        #expect(source["minimum"] as? Int == 1)
        #expect(source["maximum"] as? Int == 4)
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

private func appleIntelligenceIsOn() -> Bool {
    guard #available(macOS 26.0, *) else { return false }
    return SystemModels.provided()?.isAvailable() ?? false
}
#endif
