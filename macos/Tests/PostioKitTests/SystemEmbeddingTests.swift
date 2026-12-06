import Foundation
import Testing

@testable import PostioKit

private func cosine(_ left: [Float], _ right: [Float]) -> Float {
    let dot = zip(left, right).map(*).reduce(0, +)
    let norms = sqrt(left.map { $0 * $0 }.reduce(0, +)) * sqrt(right.map { $0 * $0 }.reduce(0, +))
    return dot / norms
}

@Suite struct SystemEmbeddingTests {
    @Test func aQueryIsNearerTheMailItMeansThanMailThatSharesNoMeaning() throws {
        let query = try #require(SystemEmbedding.embed("lease renewal"))
        let contract = try #require(
            SystemEmbedding.embed("The apartment contract is up for renewal in March."))
        let lunch = try #require(SystemEmbedding.embed("Lunch plans for tomorrow?"))
        let parcel = try #require(SystemEmbedding.embed("Your parcel has shipped and arrives Tuesday."))

        #expect(cosine(query.values, contract.values) > cosine(query.values, lunch.values))
        #expect(cosine(query.values, contract.values) > cosine(query.values, parcel.values))
    }

    @Test func oneLanguageIsOneModelAndTheSameTextTheSameVector() throws {
        let first = try #require(SystemEmbedding.embed("The invoice for the venue deposit."))
        let again = try #require(SystemEmbedding.embed("The invoice for the venue deposit."))
        let other = try #require(SystemEmbedding.embed("Ada sent the bill on Friday."))
        #expect(first == again)
        #expect(first.model == other.model)
        let major = ProcessInfo.processInfo.operatingSystemVersion.majorVersion
        #expect(first.model == "macos\(major)-sentence-en")
        #expect(first.values.count == 512)
    }

    @Test func everyVectorRustIsHandedCarriesTheReleasesFamily() throws {
        let embedder = AppleSystemEmbedder()
        let major = ProcessInfo.processInfo.operatingSystemVersion.majorVersion
        #expect(embedder.family() == "macos\(major)-sentence-")
        let vector = try #require(embedder.embed(text: "The invoice for the venue deposit."))
        #expect(vector.model.hasPrefix(embedder.family()), "\(vector.model)")
        #expect(vector.values.count == 512)
        #expect(embedder.embed(text: "") == nil)
    }

    @Test func nothingIsEmbeddedFromNoText() {
        #expect(SystemEmbedding.embed("") == nil)
    }
}
