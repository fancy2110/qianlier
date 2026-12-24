// Only the verified CMS content goes to the signing process via a private pipe.
import Foundation
import Security

// Apple's Security/SecPolicy.list assigns 40 to OSXProvisioningProfileSigning.
// The OS checks the Apple anchor, WWDR intermediate, provisioning signer
// marker, key usage and revocation. Never substitute a generic X.509 policy.
guard let policy = SecPolicyCreateWithProperties("1.2.840.113635.100.1.40" as CFString, nil)
else { exit(10) }
let data = FileHandle.standardInput.readDataToEndOfFile() as NSData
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
