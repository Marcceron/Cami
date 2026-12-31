// Offline release tool. Never ship this key or store it in the source tree.
import CryptoKit
import Foundation

let args = CommandLine.arguments
guard args.count >= 4 else { fatalError("init PRIVATE PUBLIC | sign PRIVATE PUBLIC ZIP") }
let secret = URL(fileURLWithPath: args[2])
let pin = URL(fileURLWithPath: args[3])
umask(0o077)
switch args[1] {
case "init":
    guard !FileManager.default.fileExists(atPath: pin.path) else { fatalError("Public key already exists") }
    try FileManager.default.createDirectory(at: secret.deletingLastPathComponent(), withIntermediateDirectories: true)
    let key = Curve25519.Signing.PrivateKey()
    try key.rawRepresentation.write(to: secret, options: .withoutOverwriting)
    try key.publicKey.rawRepresentation.base64EncodedData().write(to: pin, options: .withoutOverwriting)
case "sign":
    let key = try Curve25519.Signing.PrivateKey(rawRepresentation: Data(contentsOf: secret))
    guard try Data(contentsOf: pin) == key.publicKey.rawRepresentation.base64EncodedData() else {
        fatalError("Wrong release key")
    }
    let zip = URL(fileURLWithPath: args[4])
    let signature = try key.signature(for: Data(contentsOf: zip, options: .mappedIfSafe))
    try signature.write(to: zip.appendingPathExtension("sig"), options: .atomic)
default: fatalError("Unknown action")
}
