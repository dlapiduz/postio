import Foundation
import NaturalLanguage
import PostioFFI

/// A text's meaning as numbers, by the sentence embedding macOS has for its language. Vectors are
/// comparable only within one `model`: each language has its own.
public enum SystemEmbedding {
    public struct Vector: Equatable, Sendable {
        public let values: [Float]
        /// `family` and the language: a new macOS recomputes what an older one wrote, and vectors
        /// are compared only within one language.
        public let model: String
    }

    /// Every model id begins with it, so another release's vectors are recomputed.
    public static var family: String {
        "macos\(ProcessInfo.processInfo.operatingSystemVersion.majorVersion)-sentence-"
    }

    /// `nil` when the text is empty, its language cannot be told, or macOS has no sentence
    /// embedding for it. Nothing is downloaded.
    public static func embed(_ text: String) -> Vector? {
        guard let language = NLLanguageRecognizer.dominantLanguage(for: text),
            let embedding = NLEmbedding.sentenceEmbedding(for: language),
            let vector = embedding.vector(for: text)
        else {
            return nil
        }
        return Vector(values: vector.map(Float.init), model: "\(family)\(language.rawValue)")
    }
}

final class AppleSystemEmbedder: SystemEmbedderFfi {
    func embed(text: String) -> EmbeddingFfi? {
        SystemEmbedding.embed(text).map { EmbeddingFfi(values: $0.values, model: $0.model) }
    }

    func family() -> String { SystemEmbedding.family }
}
