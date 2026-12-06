import Foundation
import Testing

@testable import PostioKit

private func spoken(_ words: String) throws -> URL? {
    let say = URL(fileURLWithPath: "/usr/bin/say")
    guard FileManager.default.isExecutableFile(atPath: say.path) else { return nil }
    let file = FileManager.default.temporaryDirectory
        .appendingPathComponent("postio-voice-\(UUID().uuidString).aiff")
    let process = Process()
    process.executableURL = say
    process.arguments = ["-o", file.path, words]
    try process.run()
    process.waitUntilExit()
    return process.terminationStatus == 0 ? file : nil
}

@Suite struct SystemTranscriptionTests {
    @Test func aVoiceMessageBecomesItsWordsWhereTheLanguageIsInstalled() async throws {
        guard let file = try spoken("Please call me back about the invoice before Friday.") else {
            return
        }
        defer { try? FileManager.default.removeItem(at: file) }
        guard let text = await SystemTranscription.transcribe(
            fileAt: file, locale: Locale(identifier: "en_US"))
        else {
            return
        }
        #expect(text.lowercased().contains("invoice"), "\(text)")
        #expect(text.lowercased().contains("friday"), "\(text)")
    }

    @Test func whatIsNotAudioIsNotTranscribed() async throws {
        let file = FileManager.default.temporaryDirectory
            .appendingPathComponent("postio-not-audio-\(UUID().uuidString).aiff")
        try Data("not audio".utf8).write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }
        #expect(await SystemTranscription.transcribe(
            fileAt: file, locale: Locale(identifier: "en_US")) == nil)
    }
}
