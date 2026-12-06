import AVFAudio
import Foundation

#if canImport(Speech)
import Speech
#endif

/// The words in a recording, transcribed on this Mac by the speech model macOS already has for
/// its language. Nothing is downloaded.
public enum SystemTranscription {
    /// `nil` before macOS 26, when the language's model is not installed, or when the file is not
    /// audio macOS can read.
    public static func transcribe(fileAt url: URL, locale: Locale) async -> String? {
        #if canImport(Speech)
        if #available(macOS 26.0, *) {
            guard let supported = await SpeechTranscriber.supportedLocale(equivalentTo: locale),
                await SpeechTranscriber.installedLocales.contains(where: {
                    $0.identifier == supported.identifier
                }),
                let file = try? AVAudioFile(forReading: url)
            else {
                return nil
            }
            let transcriber = SpeechTranscriber(locale: supported, preset: .transcription)
            let heard = Task {
                var words: [String] = []
                for try await result in transcriber.results where result.isFinal {
                    words.append(String(result.text.characters))
                }
                return words.joined(separator: " ")
            }
            do {
                _ = try await SpeechAnalyzer(
                    inputAudioFile: file, modules: [transcriber], finishAfterFile: true)
                let text = try await heard.value.trimmingCharacters(in: .whitespacesAndNewlines)
                return text.isEmpty ? nil : text
            } catch {
                heard.cancel()
                return nil
            }
        }
        #endif
        return nil
    }
}
