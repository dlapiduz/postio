import Foundation
import ImageIO
import PostioFFI

#if canImport(FoundationModels)
import FoundationModels
#endif

/// What `endpoint = "system"` asks: Apple's on-device model on macOS 26 and later, `nil` before.
/// Never Private Cloud Compute, which would take mail off the Mac, and never given a tool, since it
/// reads text an attacker wrote. `ask` waits on Rust's own thread, never Swift's cooperative pool.
public enum SystemModels {
    public static var offered: Bool { provided() != nil }

    /// Asks macOS, so only once the person has chosen the Mac's model.
    public static func state() -> SystemModelStateFfi {
        #if canImport(FoundationModels)
        if #available(macOS 26.0, *) {
            switch SystemLanguageModel.default.availability {
            case .available: return .ready
            case .unavailable(.appleIntelligenceNotEnabled): return .off
            case .unavailable(.modelNotReady): return .notReady
            default: return .unsupported
            }
        }
        #endif
        return .needsNewerMacOs
    }

    public static func provided() -> SystemModelFfi? {
        #if canImport(FoundationModels)
        if #available(macOS 26.0, *) {
            return AppleSystemModel()
        }
        #endif
        return nil
    }
}

#if canImport(FoundationModels)

@available(macOS 26.0, *)
final class AppleSystemModel: SystemModelFfi {
    private let model: SystemLanguageModel

    init(
        useCase: SystemLanguageModel.UseCase = .general,
        guardrails: SystemLanguageModel.Guardrails = .default
    ) {
        model = SystemLanguageModel(useCase: useCase, guardrails: guardrails)
    }

    func isAvailable() -> Bool {
        if case .available = SystemLanguageModel.default.availability {
            return true
        }
        return false
    }

    func identity() -> String {
        "macOS \(ProcessInfo.processInfo.operatingSystemVersion.majorVersion)"
    }

    func ask(instructions: String, data: String, schema: String, timeoutMs: UInt64) throws
        -> String
    {
        let generation = try SystemSchema.generation(fromJSON: schema)
        return try answered(instructions: instructions, timeoutMs: timeoutMs) { session in
            try await session.respond(to: data, schema: generation).content.jsonString
        }
    }

    func takesImages() -> Bool {
        #if compiler(>=6.4)
        if #available(macOS 27.0, *) {
            return model.capabilities.contains(.vision)
        }
        #endif
        return false
    }

    func askWithImage(
        instructions: String, data: String, schema: String, mimeType: String, image: Data,
        timeoutMs: UInt64
    ) throws -> String {
        #if compiler(>=6.4)
        if #available(macOS 27.0, *) {
            guard let source = CGImageSourceCreateWithData(image as CFData, nil),
                CGImageSourceGetCount(source) > 0
            else {
                throw SystemModelError.Malformed(message: "the image could not be read")
            }
            let generation = try SystemSchema.generation(fromJSON: schema)
            return try answered(instructions: instructions, timeoutMs: timeoutMs) { session in
                guard let source = CGImageSourceCreateWithData(image as CFData, nil),
                    let picture = CGImageSourceCreateImageAtIndex(source, 0, nil)
                else {
                    throw SystemModelError.Malformed(message: "the image could not be read")
                }
                return try await session.respond(
                    to: Prompt { data; Attachment(picture) }, schema: generation
                ).content.jsonString
            }
        }
        #endif
        throw SystemModelError.Unavailable
    }

    private func answered(
        instructions: String, timeoutMs: UInt64,
        _ asking: @escaping @Sendable (LanguageModelSession) async throws -> String
    ) throws -> String {
        let model = self.model
        let outcome = Outcome()
        let done = DispatchSemaphore(value: 0)
        let task = Task.detached {
            do {
                let session = LanguageModelSession(
                    model: model, tools: [], instructions: instructions)
                outcome.settle(.success(try await asking(session)))
            } catch {
                outcome.settle(.failure(SystemRefusals.refusal(for: error)))
            }
            done.signal()
        }
        let deadline = DispatchTime.now() + .milliseconds(Int(clamping: timeoutMs))
        if done.wait(timeout: deadline) == .timedOut {
            task.cancel()
            throw SystemModelError.Unavailable
        }
        return try outcome.result().get()
    }
}

private final class Outcome: @unchecked Sendable {
    private let lock = NSLock()
    private var settled: Result<String, SystemModelError> = .failure(.Unavailable)

    func settle(_ result: Result<String, SystemModelError>) {
        lock.withLock { settled = result }
    }

    func result() -> Result<String, SystemModelError> {
        lock.withLock { settled }
    }
}

@available(macOS 26.0, *)
enum SystemSchema {
    static func generation(fromJSON text: String) throws -> GenerationSchema {
        guard let data = text.data(using: .utf8),
            let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            throw SystemModelError.Malformed(message: "the schema is not a JSON object")
        }
        do {
            return try GenerationSchema(root: object(named: "answer", root), dependencies: [])
        } catch let error as SystemModelError {
            throw error
        } catch {
            throw SystemModelError.Malformed(message: "the schema was not accepted")
        }
    }

    private static func object(named name: String, _ json: [String: Any]) throws
        -> DynamicGenerationSchema
    {
        guard json["type"] as? String == "object",
            let properties = json["properties"] as? [String: Any]
        else {
            throw SystemModelError.Malformed(message: "`\(name)` is not an object")
        }
        let order = json["required"] as? [String] ?? properties.keys.sorted()
        return DynamicGenerationSchema(
            name: name,
            properties: try order.map { key in
                guard let property = properties[key] as? [String: Any] else {
                    throw SystemModelError.Malformed(message: "`\(key)` has no schema")
                }
                return DynamicGenerationSchema.Property(
                    name: key, schema: try value(named: "\(name)_\(key)", property))
            })
    }

    private static func value(named name: String, _ json: [String: Any]) throws
        -> DynamicGenerationSchema
    {
        switch json["type"] as? String {
        case "string":
            if let choices = json["enum"] as? [String] {
                return DynamicGenerationSchema(name: name, anyOf: choices)
            }
            return DynamicGenerationSchema(type: String.self)
        case "integer":
            guard let low = json["minimum"] as? Int, let high = json["maximum"] as? Int,
                low <= high
            else {
                return DynamicGenerationSchema(type: Int.self)
            }
            return DynamicGenerationSchema(type: Int.self, guides: [.range(low...high)])
        case "array":
            guard let items = json["items"] as? [String: Any] else {
                throw SystemModelError.Malformed(message: "`\(name)` has no items")
            }
            return DynamicGenerationSchema(
                arrayOf: try object(named: "\(name)_item", items),
                maximumElements: json["maxItems"] as? Int)
        default:
            throw SystemModelError.Malformed(message: "`\(name)` has a type Postio does not ask for")
        }
    }
}

@available(macOS 26.0, *)
enum SystemRefusals {
    static func refusal(for error: Error) -> SystemModelError {
        if let error = error as? SystemModelError {
            return error
        }
        #if compiler(>=6.4)
        if #available(macOS 27.0, *), let error = error as? LanguageModelError {
            switch error {
            case .guardrailViolation, .refusal, .unsupportedLanguageOrLocale, .contextSizeExceeded:
                return .Declined
            case .unsupportedGenerationGuide, .unsupportedTranscriptContent, .unsupportedCapability:
                return .Malformed(message: "the model could not keep to the question's shape")
            default:
                return .Unavailable
            }
        }
        #endif
        if let error = error as? LanguageModelSession.GenerationError {
            switch error {
            case .guardrailViolation, .refusal, .unsupportedLanguageOrLocale,
                .exceededContextWindowSize:
                return .Declined
            case .decodingFailure, .unsupportedGuide:
                return .Malformed(message: "the model could not keep to the question's shape")
            default:
                return .Unavailable
            }
        }
        return .Unavailable
    }
}

#endif
