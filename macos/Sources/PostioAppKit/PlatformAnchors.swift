import Foundation
import Security

/// What the Mac's keychain trusts, as DER: the system's roots, and what the person or an
/// administrator chose to trust. Only observed here; the chain is Rust's to check, and a
/// certificate's per-purpose trust settings are not read (a root trusted for the web is an anchor
/// for mail too).
public enum PlatformAnchors {
    public static func certificates() -> [Data] {
        var found: [SecCertificate] = []
        var system: CFArray?
        if SecTrustCopyAnchorCertificates(&system) == errSecSuccess,
            let roots = system as? [SecCertificate]
        {
            found += roots
        }
        for domain in [SecTrustSettingsDomain.user, .admin] {
            var chosen: CFArray?
            if SecTrustSettingsCopyCertificates(domain, &chosen) == errSecSuccess,
                let roots = chosen as? [SecCertificate]
            {
                found += roots
            }
        }
        var seen = Set<Data>()
        return found.map { SecCertificateCopyData($0) as Data }.filter { seen.insert($0).inserted }
    }
}
