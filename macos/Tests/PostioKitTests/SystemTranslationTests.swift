import Foundation
import Testing

@testable import PostioKit

private let german = Locale.Language(identifier: "de")
private let english = Locale.Language(identifier: "en")

private let bestellung = """
    Vielen Dank für Ihre Bestellung. Ihr Paket wird morgen zwischen zehn und zwölf Uhr \
    geliefert. Bitte sorgen Sie dafür, dass jemand zu Hause ist.
    """

private func germanToEnglishIsInstalled() async -> Bool {
    await SystemTranslation.isInstalled(from: german, to: english)
}

@Suite struct SystemTranslationTests {
    @Test func thePersonsLanguageIsTheFirstTheyChoseNotTheProcessLocale() {
        #expect(SystemTranslation.personLanguage(["es-AR", "en-US"]) == "es-AR")
        #expect(SystemTranslation.personLanguage(["", "de"]) == "de")
        #expect(SystemTranslation.personLanguage([]) == "en")
    }

    @Test func aMessagesLanguageIsToldFromItsText() {
        #expect(SystemTranslation.language(of: bestellung)?.languageCode == german.languageCode)
        #expect(SystemTranslation.language(of: "Thanks, see you at noon on Thursday.")?
            .languageCode == english.languageCode)
        #expect(SystemTranslation.language(of: "") == nil)
    }

    @Test func aPairThatIsNotInstalledIsNotTranslated() async {
        let madeUp = Locale.Language(identifier: "x-postio-made-up")
        #expect(await SystemTranslation.translate("Hallo", from: madeUp, to: english) == nil)
    }

    @Test func theEngineIsAnsweredOnItsOwnThread() async {
        let translator = AppleTranslator()
        #expect(translator.languageOf(text: bestellung) == "de")
        guard await germanToEnglishIsInstalled() else { return }
        #expect(translator.installed(from: "de", to: "en"))
        let english = translator.translate(text: bestellung, from: "de", to: "en")
        #expect(english?.lowercased().contains("order") == true, "\(english ?? "nil")")
    }

    @Test func anInstalledPairIsTranslatedOnTheMac() async throws {
        guard await germanToEnglishIsInstalled() else { return }
        let english = try #require(
            await SystemTranslation.translate(bestellung, from: german, to: english))
        #expect(english.lowercased().contains("order"), "\(english)")
    }
}
