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

    static func save(_ cookies: String) {
        forget()
        let item: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            // Readable once the phone has been unlocked after starting, so songs can go on with it locked.
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
            kSecValueData as String: Data(cookies.utf8),
        ]
        SecItemAdd(item as CFDictionary, nil)
    }

    static func load() -> String? {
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
