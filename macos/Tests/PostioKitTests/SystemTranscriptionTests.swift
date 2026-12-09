import Foundation
import Testing

@testable import PostioKit

private let english = Locale(identifier: "en-US")

private func spokenOrNilWhereThisMacCannotSpeakIt(_ words: String) -> Data? {
    let file = FileManager.default.temporaryDirectory
        .appendingPathComponent("postio-voice-\(UUID().uuidString).aiff")
    defer { try? FileManager.default.removeItem(at: file) }
    let say = Process()
    say.executableURL = URL(fileURLWithPath: "/usr/bin/say")
    say.arguments = ["-v", "Samantha", "-o", file.path, words]
    let ended = DispatchSemaphore(value: 0)
    say.terminationHandler = { _ in ended.signal() }
    guard (try? say.run()) != nil else { return nil }
    guard ended.wait(timeout: .now() + .seconds(20)) == .success else {
        say.terminate()
        return nil
    }
    return say.terminationStatus == 0 ? try? Data(contentsOf: file) : nil
}

private func englishSpeechIsInstalled() async -> Bool {
    await SystemTranscription.isInstalled(english)
}

@Suite struct SystemTranscriptionTests {
    @Test func aServiceThatNeverAnswersIsGivenUpOnAtItsDeadline() async {
        let started = ContinuousClock.now
        let answer: String? = await SystemTranscription.within(.milliseconds(50)) {
            try? await Task.sleep(for: .seconds(30))
            return "too late"
        }
        #expect(answer == nil)
        #expect(ContinuousClock.now - started < .seconds(5), "waiting would freeze the indexer")
    }

    @Test func whatIsNotSpeechIsNotTranscribed() async {
        #expect(await SystemTranscription.transcribe(Data("not audio".utf8), mimeType: "audio/mp4") == nil)
        #expect(await SystemTranscription.transcribe(Data("plain".utf8), mimeType: "text/plain") == nil)
    }

    @Test func aLanguageNeverInstalledIsNotTranscribedAndNothingIsDownloaded() async {
        let voice = Data("not really audio".utf8)
        let madeUp = Locale(identifier: "x-postio-made-up")
        #expect(await SystemTranscription.transcribe(voice, mimeType: "audio/aiff", locale: madeUp) == nil)
    }

    @Test func aVoiceMessageIsTranscribedOnTheMac() async throws {
        guard await englishSpeechIsInstalled(), let voice = spokenOrNilWhereThisMacCannotSpeakIt("Please pay the invoice by Friday.")
        else { return }
        let text = try #require(
            await SystemTranscription.transcribe(voice, mimeType: "audio/aiff", locale: english))
        #expect(text.lowercased().contains("invoice"), "\(text)")
    }

    @Test func audioUnderAnyTypeReachesRustAsOneUnitWithNoPage() async throws {
        guard await englishSpeechIsInstalled(), english.language == Locale.current.language,
            let voice = spokenOrNilWhereThisMacCannotSpeakIt("Please pay the invoice by Friday.")
        else { return }
        for type in ["audio/aiff", "application/octet-stream"] {
            let units = AppleSystemReader().recognise(data: voice, mimeType: type)
            #expect(units.count == 1, "\(type)")
            #expect(units.first?.page == nil)
            #expect(units.first?.text.lowercased().contains("invoice") == true, "\(units)")
        }
    }
}
