import Foundation
import UniformTypeIdentifiers

#if canImport(Speech)
import AVFAudio
import Speech
#endif

/// Speech on this Mac, only in a language whose model is already installed: never a download.
public enum SystemTranscription {
    public static func isInstalled(_ locale: Locale) async -> Bool {
        await installed(equivalentTo: locale) != nil
    }

    /// `nil` unless macOS 26 or later reads the audio and has `locale`'s model installed, within
    /// `deadline`.
    public static func transcribe(
        _ data: Data, mimeType: String, locale: Locale = .current,
        deadline: Duration = .seconds(120)
    ) async -> String? {
        await within(deadline) { await transcribeNow(data, mimeType: mimeType, locale: locale) }
    }

    /// `nil` when `work` has not answered by `limit`; the work is cancelled and left behind, since
    /// Speech can wait on a service that never answers.
    public static func within<Value: Sendable>(
        _ limit: Duration, _ work: @escaping @Sendable () async -> Value?
    ) async -> Value? {
        await withCheckedContinuation { continuation in
            let first = FirstAnswer(continuation)
            let task = Task { first.give(await work()) }
            Task {
                try? await Task.sleep(for: limit)
                task.cancel()
                first.give(nil)
            }
        }
    }

    private static func transcribeNow(_ data: Data, mimeType: String, locale: Locale) async
        -> String?
    {
        let type = mimeType.lowercased()
        guard type.hasPrefix("audio/") || type == "application/octet-stream" else {
            return nil
        }
        #if canImport(Speech)
        if #available(macOS 26.0, *) {
            guard let locale = await installed(equivalentTo: locale) else {
                return nil
            }
            let pathExtension = UTType(mimeType: type)?.preferredFilenameExtension ?? "m4a"
            return try? await whileOnDisk(data, pathExtension: pathExtension) { file in
                try await heard(in: AVAudioFile(forReading: file), locale: locale)
            }
        }
        #endif
        return nil
    }

    private static func whileOnDisk<Value>(
        _ data: Data, pathExtension: String, _ use: (URL) async throws -> Value
    ) async throws -> Value {
        let file = FileManager.default.temporaryDirectory
            .appendingPathComponent("postio-audio-\(UUID().uuidString)")
            .appendingPathExtension(pathExtension)
        defer { try? FileManager.default.removeItem(at: file) }
        try data.write(to: file)
        return try await use(file)
    }

    #if canImport(Speech)
    @available(macOS 26.0, *)
    private static func heard(in audio: AVAudioFile, locale: Locale) async throws -> String? {
        let transcriber = SpeechTranscriber(locale: locale, preset: .transcription)
        let analyzer = SpeechAnalyzer(modules: [transcriber])
        async let said = transcriber.results.reduce(into: [String]()) { said, result in
            said.append(String(result.text.characters).trimmingCharacters(in: .whitespaces))
        }
        if let end = try await analyzer.analyzeSequence(from: audio) {
            try await analyzer.finalizeAndFinish(through: end)
        } else {
            await analyzer.cancelAndFinishNow()
        }
        let text = try await said.filter { !$0.isEmpty }.joined(separator: " ")
        return text.isEmpty ? nil : text
    }
    #endif

    private static func installed(equivalentTo locale: Locale) async -> Locale? {
        await within(.seconds(5)) { await installedNow(equivalentTo: locale) }
    }

    private static func installedNow(equivalentTo locale: Locale) async -> Locale? {
        #if canImport(Speech)
        if #available(macOS 26.0, *) {
            guard let supported = await SpeechTranscriber.supportedLocale(equivalentTo: locale)
            else {
                return nil
            }
            let installed = await SpeechTranscriber.installedLocales
            return installed.contains { $0.identifier(.bcp47) == supported.identifier(.bcp47) }
                ? supported : nil
        }
        #endif
        return nil
    }
}

private final class FirstAnswer<Value: Sendable>: @unchecked Sendable {
    private let lock = NSLock()
    private var continuation: CheckedContinuation<Value?, Never>?

    init(_ continuation: CheckedContinuation<Value?, Never>) {
        self.continuation = continuation
    }

    func give(_ value: Value?) {
        let waiting = lock.withLock { () -> CheckedContinuation<Value?, Never>? in
            defer { continuation = nil }
            return continuation
        }
        waiting?.resume(returning: value)
    }
}
