// Only the verified CMS content goes to the signing process via a private pipe.
import Foundation
import Security

func commonName(_ certificate: SecCertificate) -> String {
    var name: CFString?
    guard SecCertificateCopyCommonName(certificate, &name) == errSecSuccess else { return "" }
    return name as String? ?? ""
}

let data = FileHandle.standardInput.readDataToEndOfFile()
var decoder: CMSDecoder?
var count = 0
var status = CMSSignerStatus.unsigned
var trust: SecTrust?
var content: CFData?
guard CMSDecoderCreate(&decoder) == errSecSuccess, let decoder,
      (data as NSData).length > 0,
      CMSDecoderUpdateMessage(decoder, (data as NSData).bytes, data.count) == errSecSuccess,
      CMSDecoderFinalizeMessage(decoder) == errSecSuccess,
      CMSDecoderGetNumSigners(decoder, &count) == errSecSuccess, count == 1,
      CMSDecoderCopySignerStatus(decoder, 0, SecPolicyCreateBasicX509(), true,
                                 &status, &trust, nil) == errSecSuccess,
      status == .valid, let trust,
      let chain = SecTrustCopyCertificateChain(trust) as? [SecCertificate],
      chain.count >= 3, let leaf = chain.first, let root = chain.last,
      commonName(root).hasPrefix("Apple Root CA"),
      commonName(leaf).hasPrefix("Apple "),
      commonName(leaf).contains("Provisioning Profile Signing"),
      CMSDecoderCopyContent(decoder, &content) == errSecSuccess, let content
else { exit(1) }
FileHandle.standardOutput.write(content as Data)
