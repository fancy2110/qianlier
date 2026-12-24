// Trust checks for the disposable signing job. All inputs arrive via private pipes.
import Foundation
import Security

let data = FileHandle.standardInput.readDataToEndOfFile() as NSData

if CommandLine.arguments.dropFirst().elementsEqual(["installer"]) {
    // MacDistributionInstaller pins the Apple root, WWDR intermediate and
    // Mac Installer Package Submission Signing marker (1.2.840.113635.100.6.1.8).
    guard let policy = SecPolicyCreateWithProperties("1.2.840.113635.100.1.105" as CFString, nil)
    else { exit(20) }
    guard let certificate = SecCertificateCreateWithData(nil, data as CFData) else { exit(21) }
    var chain: SecTrust?
    guard SecTrustCreateWithCertificates(certificate, policy, &chain) == errSecSuccess,
          let chain, SecTrustEvaluateWithError(chain, nil)
    else { exit(22) }
    exit(0)
}

// Apple's Security/SecPolicy.list assigns 40 to OSXProvisioningProfileSigning.
// The OS checks the Apple anchor, WWDR intermediate, provisioning signer
// marker, key usage and revocation. Never substitute a generic X.509 policy.
guard let policy = SecPolicyCreateWithProperties("1.2.840.113635.100.1.40" as CFString, nil)
else { exit(10) }
var decoder: CMSDecoder?
var count = 0
guard CMSDecoderCreate(&decoder) == errSecSuccess, let decoder, data.length > 0,
      CMSDecoderUpdateMessage(decoder, data.bytes, data.length) == errSecSuccess,
      CMSDecoderFinalizeMessage(decoder) == errSecSuccess,
      CMSDecoderGetNumSigners(decoder, &count) == errSecSuccess, count == 1
else { exit(11) }
var status = CMSSignerStatus.unsigned
var trust: SecTrust?
guard CMSDecoderCopySignerStatus(decoder, 0, policy, false, &status, &trust, nil) == errSecSuccess,
      status == .valid, let trust
else { exit(12) }
// Explicit evaluation is mandatory with evaluateSecTrust=false above.
guard SecTrustEvaluateWithError(trust, nil) else { exit(13) }
var content: CFData?
guard CMSDecoderCopyContent(decoder, &content) == errSecSuccess, let content
else { exit(14) }
FileHandle.standardOutput.write(content as Data)
