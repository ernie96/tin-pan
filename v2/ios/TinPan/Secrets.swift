import Foundation
import Security

/// The sign-in and the AnyAudio API key, kept in the iPhone's Keychain for this app only, and the device id Suno's
/// sign-in goes with.
enum Secrets {
    private static let service = "land.melendez.tinpan"
    private static let cookiesItem = "suno_cookies"
    private static let anyAudioItem = "any_audio_key"

    /// A random id made once and kept, as the desktop keeps its own.
    static var deviceId: String {
        if let kept = UserDefaults.standard.string(forKey: "device_id") { return kept }
        let made = UUID().uuidString.lowercased()
        UserDefaults.standard.set(made, forKey: "device_id")
        return made
    }

    static func save(_ cookies: String) { keep(cookies, in: cookiesItem) }

    static func load() -> String? { kept(in: cookiesItem) }

    static func forget() { remove(cookiesItem) }

    static var anyAudioKey: String? { kept(in: anyAudioItem) }

    /// Keeps the AnyAudio key, or forgets it for "". False when it couldn't be kept.
    static func keepAnyAudioKey(_ key: String) -> Bool {
        if !key.isEmpty { return keep(key, in: anyAudioItem) }
        remove(anyAudioItem)
        return true
    }

    /// The Keychain outlives the app; its other settings don't. What's left from before the app was removed goes, so a
    /// new install starts signed out, with its own device id. Called first of all, before that id is made.
    static func forgetEarlierInstall() {
        guard UserDefaults.standard.string(forKey: "device_id") == nil else { return }
        remove(cookiesItem)
        remove(anyAudioItem)
        _ = deviceId
    }

    private static func query(_ item: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: item]
    }

    /// The newest takes the place of the one kept, in one step, so there's never none in between. False when it
    /// couldn't be kept.
    @discardableResult
    private static func keep(_ secret: String, in item: String) -> Bool {
        var result = SecItemUpdate(query(item) as CFDictionary, [kSecValueData as String: Data(secret.utf8)] as CFDictionary)
        if result == errSecItemNotFound {
            var new = query(item)
            // Readable once the phone has been unlocked after starting, so songs can go on with it locked.
            new[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            new[kSecValueData as String] = Data(secret.utf8)
            result = SecItemAdd(new as CFDictionary, nil)
        }
        if result != errSecSuccess { Core.log("\(item) couldn't be kept (\(result))") }
        return result == errSecSuccess
    }

    private static func kept(in item: String) -> String? {
        var wanted = query(item)
        wanted[kSecReturnData as String] = true
        wanted[kSecMatchLimit as String] = kSecMatchLimitOne
        var found: CFTypeRef?
        guard SecItemCopyMatching(wanted as CFDictionary, &found) == errSecSuccess, let data = found as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    private static func remove(_ item: String) { SecItemDelete(query(item) as CFDictionary) }
}
