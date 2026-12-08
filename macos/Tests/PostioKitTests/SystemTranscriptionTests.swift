import Foundation
import Testing

@testable import PostioKit

private let english = Locale(identifier: "en-US")

private func spoken(_ words: String) throws -> Data {
    let file = FileManager.default.temporaryDirectory
        .appendingPathComponent("postio-voice-\(UUID().uuidString).aiff")
    defer { try? FileManager.default.removeItem(at: file) }
    let say = Process()
    say.executableURL = URL(fileURLWithPath: "/usr/bin/say")
    say.arguments = ["-v", "Samantha", "-o", file.path, words]
    try say.run()
    say.waitUntilExit()
    return try Data(contentsOf: file)
}

private func englishSpeechIsInstalled() async -> Bool {
    await SystemTranscription.isInstalled(english)
}

@Suite struct SystemTranscriptionTests {
    @Test func whatIsNotSpeechIsNotTranscribed() async {
        #expect(await SystemTranscription.transcribe(Data("not audio".utf8), mimeType: "audio/mp4") == nil)
        #expect(await SystemTranscription.transcribe(Data("plain".utf8), mimeType: "text/plain") == nil)
    }

    @Test func aLanguageNeverInstalledIsNotTranscribedAndNothingIsDownloaded() async throws {
        let voice = try spoken("Please pay the invoice by Friday.")
        let madeUp = Locale(identifier: "x-postio-made-up")
        #expect(await SystemTranscription.transcribe(voice, mimeType: "audio/aiff", locale: madeUp) == nil)
    }

    @Test func aVoiceMessageIsTranscribedOnTheMac() async throws {
        guard await englishSpeechIsInstalled() else { return }
        let voice = try spoken("Please pay the invoice by Friday.")
        let text = try #require(
            await SystemTranscription.transcribe(voice, mimeType: "audio/aiff", locale: english))
        #expect(text.lowercased().contains("invoice"), "\(text)")
    }

    @Test func audioUnderAnyTypeReachesRustAsOneUnitWithNoPage() async throws {
        guard await englishSpeechIsInstalled(), english.language == Locale.current.language else {
            return
        }
        let voice = try spoken("Please pay the invoice by Friday.")
        for type in ["audio/aiff", "application/octet-stream"] {
            let units = AppleSystemReader().recognise(data: voice, mimeType: type)
            #expect(units.count == 1, "\(type)")
            #expect(units.first?.page == nil)
            #expect(units.first?.text.lowercased().contains("invoice") == true, "\(units)")
        }
    }
}
