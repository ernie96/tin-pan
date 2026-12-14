import Foundation
import Security

/// The sign-in, kept in the iPhone's Keychain for this app only, and the device id Suno's sign-in goes with.
enum Secrets {
    private static let service = "land.melendez.tinpan"
    private static let account = "suno_cookies"

    /// A random id made once and kept, as the desktop keeps its own.
    static var deviceId: String {
        if let kept = UserDefaults.standard.string(forKey: "device_id") { return kept }
        let made = UUID().uuidString.lowercased()
        UserDefaults.standard.set(made, forKey: "device_id")
        return made
    }

    /// The newest sign-in takes the place of the one kept, in one step, so there's never none in between.
    static func save(_ cookies: String) {
        let found: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: account]
        let changed = SecItemUpdate(found as CFDictionary, [kSecValueData as String: Data(cookies.utf8)] as CFDictionary)
        guard changed == errSecItemNotFound else {
            if changed != errSecSuccess { NSLog("TinPan: the sign-in couldn't be kept (\(changed))") }
            return
        }
        var item = found
        // Readable once the phone has been unlocked after starting, so songs can go on with it locked.
        item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        item[kSecValueData as String] = Data(cookies.utf8)
        let added = SecItemAdd(item as CFDictionary, nil)
        if added != errSecSuccess { NSLog("TinPan: the sign-in couldn't be kept (\(added))") }
    }

    static func load() -> String? {
        // The Keychain outlives the app; its other settings don't. A sign-in left from before the app was
        // removed goes, so a new install starts signed out, with its own device id.
        guard UserDefaults.standard.string(forKey: "device_id") != nil else {
            forget()
            return nil
        }
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var found: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let data = found as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    static func forget() {
        let query: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: account]
        SecItemDelete(query as CFDictionary)
    }
}
