//! Where the saved sign-in (Suno's cookies) and the AnyAudio API key are kept, never in plain text. On Windows
//! they're encrypted with DPAPI for the Windows account; the sign-in the same way and with the same entropy as Tin
//! Pan 1, so 2.0 finds a 1.x sign-in and nobody has to sign in again. Elsewhere they go in the system keychain
//! (macOS Keychain, the Secret Service on Linux) and the settings only note that they're there.

use crate::anyaudio::ApiKey;
use crate::config::UserConfig;

/// What a secret saved in the keychain looks like in the settings.
#[cfg(not(windows))]
const IN_KEYCHAIN: &str = "keychain";

#[derive(Clone, Copy)]
enum Secret {
    SignIn,
    AnyAudioKey,
}

/// The saved cookies, if there are any and they can be read.
pub fn load_sign_in(user: &UserConfig) -> Option<String> {
    if user.protected_cookies.is_empty() {
        return None;
    }
    let found = platform::load(Secret::SignIn, &user.protected_cookies);
    if found.is_none() {
        log::warn!("Saved sign-in couldn't be read; a new sign-in is needed");
    }
    found
}

/// Saves the cookies, or forgets them with None.
pub fn save_sign_in(user: &mut UserConfig, cookies: Option<&str>) {
    user.protected_cookies = match cookies.filter(|c| !c.is_empty()) {
        Some(c) => platform::save(Secret::SignIn, c).unwrap_or_else(|e| {
            log::error!("Couldn't save the sign-in: {e}");
            String::new()
        }),
        None => {
            platform::forget(Secret::SignIn);
            String::new()
        }
    };
}

/// The saved AnyAudio key, if there is one and it can be read.
pub fn load_any_audio_key(user: &UserConfig) -> Option<ApiKey> {
    if user.protected_any_audio_key.is_empty() {
        return None;
    }
    let found = platform::load(Secret::AnyAudioKey, &user.protected_any_audio_key).and_then(|key| ApiKey::parse(&key));
    if found.is_none() {
        log::warn!("Saved AnyAudio key couldn't be read; it has to be set again");
    }
    found
}

/// Saves the AnyAudio key; false (the one before stays) when it couldn't be encrypted.
pub fn save_any_audio_key(user: &mut UserConfig, key: &ApiKey) -> bool {
    match platform::save(Secret::AnyAudioKey, key.as_str()) {
        Ok(saved) => {
            user.protected_any_audio_key = saved;
            true
        }
        Err(e) => {
            log::error!("Couldn't save the AnyAudio key: {e}");
            false
        }
    }
}

pub fn forget_any_audio_key(user: &mut UserConfig) {
    platform::forget(Secret::AnyAudioKey);
    user.protected_any_audio_key.clear();
}

#[cfg(windows)]
mod platform {
    use base64::Engine;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData};

    use super::Secret;

    /// Mixed into the encryption, so one secret can't be read as the other. The sign-in's is Tin Pan 1's.
    fn entropy(secret: Secret) -> &'static [u8] {
        match secret {
            Secret::SignIn => b"SunoCompanion.cookies.v1",
            Secret::AnyAudioKey => b"TinPan.anyaudio-key.v1",
        }
    }

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() }
    }

    fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        // SAFETY: DPAPI allocated cbData bytes at pbData with LocalAlloc; they're copied, then freed.
        unsafe {
            let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
            LocalFree(out.pbData.cast());
            bytes
        }
    }

    pub fn load(secret: Secret, saved: &str) -> Option<String> {
        let encrypted = base64::engine::general_purpose::STANDARD.decode(saved).ok()?;
        let (input, entropy) = (blob(&encrypted), blob(entropy(secret)));
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: the blobs point at live buffers for the length given; DPAPI only reads them.
        let ok = unsafe { CryptUnprotectData(&input, std::ptr::null_mut(), &entropy, std::ptr::null(), std::ptr::null(), 0, &mut out) };
        if ok == 0 {
            return None;
        }
        String::from_utf8(take(out)).ok()
    }

    pub fn save(secret: Secret, text: &str) -> Result<String, String> {
        let (input, entropy) = (blob(text.as_bytes()), blob(entropy(secret)));
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: as in load.
        let ok = unsafe { CryptProtectData(&input, std::ptr::null(), &entropy, std::ptr::null(), std::ptr::null(), 0, &mut out) };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(base64::engine::general_purpose::STANDARD.encode(take(out)))
    }

    pub fn forget(_secret: Secret) {}
}

#[cfg(not(windows))]
mod platform {
    use super::{IN_KEYCHAIN, Secret};

    fn entry(secret: Secret) -> keyring::Result<keyring::Entry> {
        let name = match secret {
            Secret::SignIn => "Suno sign-in",
            Secret::AnyAudioKey => "AnyAudio API key",
        };
        keyring::Entry::new("Tin Pan", name)
    }

    pub fn load(secret: Secret, saved: &str) -> Option<String> {
        if saved != IN_KEYCHAIN {
            return None;
        }
        entry(secret).and_then(|e| e.get_password()).ok()
    }

    pub fn save(secret: Secret, text: &str) -> Result<String, String> {
        entry(secret).and_then(|e| e.set_password(text)).map_err(|e| e.to_string())?;
        Ok(IN_KEYCHAIN.to_string())
    }

    pub fn forget(secret: Secret) {
        if let Ok(e) = entry(secret) {
            let _ = e.delete_credential();
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_saved_sign_in_reads_back_and_forgetting_clears_it() {
        let mut user = UserConfig::default();
        save_sign_in(&mut user, Some("__client=abc; ajs_anonymous_id=d"));
        assert!(!user.protected_cookies.contains("__client"), "never in plain text");
        assert_eq!(load_sign_in(&user).as_deref(), Some("__client=abc; ajs_anonymous_id=d"));
        save_sign_in(&mut user, None);
        assert_eq!(load_sign_in(&user), None);
    }

    #[test]
    fn an_anyaudio_key_is_kept_apart_from_the_sign_in() {
        let (mut user, key) = (UserConfig::default(), ApiKey::parse("test-key").unwrap());
        assert_eq!(load_any_audio_key(&user), None);
        assert!(save_any_audio_key(&mut user, &key));
        assert!(!serde_json::to_string(&user).unwrap().contains("test-key"), "never in plain text");
        // Signing out of Suno leaves it.
        save_sign_in(&mut user, None);
        assert_eq!(load_any_audio_key(&user), Some(key));
        // One can't be read as the other.
        user.protected_cookies = user.protected_any_audio_key.clone();
        assert_eq!(load_sign_in(&user), None);
        forget_any_audio_key(&mut user);
        assert_eq!(load_any_audio_key(&user), None);
    }
}
