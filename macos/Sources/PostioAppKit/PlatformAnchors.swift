import Foundation
import Security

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
