// Bundled helper. Fetch on a worker and exchange the bundles only after a clean exit.
import Foundation
import CryptoKit
import AppKit

let fm = FileManager.default
let executable = URL(fileURLWithPath: CommandLine.arguments[0]).resolvingSymlinksInPath()
let app = executable.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
#if CAMI_TEST
let cache = app.deletingLastPathComponent().appendingPathComponent("cache")
#else
let cache = fm.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("dev.marcceron.cami/updates")
#endif
let pin = "Contents/Resources/UpdateKey.pub"
let domain = "dev.marcceron.cami"
func check(_ condition: Bool, _ message: String) throws {
    if !condition { throw NSError(domain: domain, code: 1, userInfo: [NSLocalizedDescriptionKey: message]) }
}

func run(_ tool: String, _ args: [String]) throws {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: tool)
    p.arguments = args
    try p.run()
    p.waitUntilExit()
    try check(p.terminationStatus == 0, "Cami update failed: " + tool)
}

func version(_ bundle: URL) throws -> String {
    let plist = try Data(contentsOf: bundle.appendingPathComponent("Contents/Info.plist"))
    let info = try PropertyListSerialization.propertyList(from: plist, format: nil) as? [String: Any]
    try check(info?["CFBundleIdentifier"] as? String == domain && info?["CFBundleExecutable"] as? String == "cami", "Unexpected application")
    return info?["CFBundleShortVersionString"] as? String ?? ""
}

func verify(_ zip: URL, _ signature: URL) throws {
    let data = try Data(contentsOf: app.appendingPathComponent(pin))
    let key = try Curve25519.Signing.PublicKey(rawRepresentation: Data(base64Encoded: data) ?? Data())
    let sig = try Data(contentsOf: signature)
    let bytes = try Data(contentsOf: zip, options: .mappedIfSafe)
    try check(key.isValidSignature(sig, for: bytes), "Invalid Cami release signature")
}

func fetch(_ name: String, _ v: String, _ destination: URL) throws {
    #if CAMI_TEST
    try fm.copyItem(at: cache.deletingLastPathComponent().appendingPathComponent("releases/v" + v + "/" + name), to: destination)
    #else
    let url = "https://github.com/Marcceron/Cami/releases/download/v" + v + "/" + name
    try run("/usr/bin/curl", ["-q", "--proto", "=https", "--proto-redir", "=https", "-fsSL",
        "--connect-timeout", "15", "--max-time", "600", "--max-filesize", "536870912", "-o", destination.path, url])
    #endif
}

func update() throws {
    umask(0o077)
    let args = CommandLine.arguments
    try check(args.count == 3 || args.count == 4, "Missing version")
    let v = args[2]
    let current = try version(app)
    let stable = "^(0|[1-9][0-9]{0,8})[.](0|[1-9][0-9]{0,8})[.](0|[1-9][0-9]{0,8})$"
    try check([v,current].allSatisfy { $0.range(of: stable, options: .regularExpression) != nil } &&
        current.compare(v, options: .numeric) == .orderedAscending, "Not a newer stable release")
    try check(app.lastPathComponent == "Cami.app" && fm.isWritableFile(atPath: app.deletingLastPathComponent().path)
        && !app.path.hasPrefix("/Volumes/") && !app.path.contains("/AppTranslocation/"), "Move Cami to a writable Applications folder")
    let name = "cami-" + v + "-macos-aarch64.zip"
    let folder = cache.appendingPathComponent(v)
    let zip = folder.appendingPathComponent(name)
    let sig = zip.appendingPathExtension("sig")
    if args[1] == "stage" {
        try fm.createDirectory(at: folder, withIntermediateDirectories: true)
        if (try? verify(zip, sig)) != nil { return }
        let temp = folder.appendingPathComponent(UUID().uuidString)
        try fm.createDirectory(at: temp, withIntermediateDirectories: false)
        defer { try? fm.removeItem(at: temp) }
        let archive = temp.appendingPathComponent(name)
        let signature = archive.appendingPathExtension("sig")
        try fetch(name + ".sig", v, signature)
        try fetch(name, v, archive)
        try verify(archive, signature)
        try fm.removeIfPresent(zip)
        try fm.removeIfPresent(sig)
        try fm.moveItem(at: signature, to: sig)
        try fm.moveItem(at: archive, to: zip)
        return
    }
    try check(args[1] == "install" && args.count == 4, "Unknown operation")
    guard let parent = Int32(args[3]), parent > 1 else { throw CocoaError(.fileReadCorruptFile) }
    for _ in 0..<300 {
        if kill(parent, 0) != 0 && errno == ESRCH { break }
        usleep(100000)
    }
    try check(kill(parent, 0) != 0 && errno == ESRCH, "Cami is still open")
    let work = app.deletingLastPathComponent().appendingPathComponent(".cami-" + UUID().uuidString)
    try fm.createDirectory(at: work, withIntermediateDirectories: false)
    defer { try? fm.removeItem(at: work) }
    let copy = work.appendingPathComponent(name)
    try fm.copyItem(at: zip, to: copy)
    try verify(copy, sig)
    try run("/usr/bin/ditto", ["-x", "-k", copy.path, work.path])
    let next = work.appendingPathComponent("Cami.app")
    try check(next.resolvingSymlinksInPath().path == next.path && (try version(next)) == v, "Wrong release version")
    try check(try Data(contentsOf: next.appendingPathComponent(pin)) == Data(contentsOf: app.appendingPathComponent(pin)), "Update key mismatch")
    try check(fm.isExecutableFile(atPath: next.appendingPathComponent("Contents/MacOS/cami-update").path), "Missing updater")
    let marker = try String(contentsOf: next.appendingPathComponent("Contents/Resources/CamiVersion.txt"), encoding: .utf8)
    try check(marker.trimmingCharacters(in: .whitespacesAndNewlines) == v, "Wrong Cami version marker")
    try run("/usr/bin/codesign", ["--verify", "--deep", "--strict", next.path])
    // Thin arm64 Mach-O, as produced by prepare-release.sh. No Xcode tools on the client.
    let binary = try FileHandle(forReadingFrom: next.appendingPathComponent("Contents/MacOS/cami"))
    defer { try? binary.close() }
    try check(binary.readData(ofLength: 8) == Data([0xcf,0xfa,0xed,0xfe,0x0c,0,0,1]), "Expected Apple Silicon")
    let running = NSRunningApplication.runningApplications(withBundleIdentifier: domain)
    try check(!running.contains { $0.bundleURL?.resolvingSymlinksInPath().path == app.path }, "Cami reopened")
    try check(try version(app) == current, "Cami already changed")
    try check(renameatx_np(AT_FDCWD, next.path, AT_FDCWD, app.path, UInt32(RENAME_SWAP)) == 0, "Could not exchange bundles")
    try? fm.removeItem(at: folder)
}

extension FileManager {
    func removeIfPresent(_ url: URL) throws {
        if fileExists(atPath: url.path) { try removeItem(at: url) }
    }
}

do { try update() } catch {
    FileHandle.standardError.write(Data((error.localizedDescription + "\n").utf8))
    exit(1)
}
