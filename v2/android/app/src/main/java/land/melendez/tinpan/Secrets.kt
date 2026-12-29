package land.melendez.tinpan

import android.content.Context
import android.content.SharedPreferences
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Where the saved sign-in (Suno's cookies) and the AnyAudio API key are kept, never in plain text: encrypted with a
 * key that lives in the Android Keystore and can't be taken off the phone.
 */
object Secrets {
    private const val KEY_NAME = "tinpan_sign_in"
    private const val SAVED = "sign_in"
    private const val ANY_AUDIO = "any_audio_key"
    private const val IV_LENGTH = 12
    private lateinit var prefs: SharedPreferences

    fun open(context: Context) {
        prefs = context.getSharedPreferences("tinpan", Context.MODE_PRIVATE)
    }

    /** This install's id for Suno, made once. */
    val deviceId: String
        get() = prefs.getString("device_id", null)
            ?: UUID.randomUUID().toString().also { prefs.edit().putString("device_id", it).apply() }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(KEY_NAME, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(KEY_NAME, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(spec)
            generateKey()
        }
    }

    fun save(cookies: String) {
        seal(SAVED, cookies)
    }

    /** The saved cookies, if there are any and they can be read. */
    fun load(): String? = unseal(SAVED)

    fun forget() {
        prefs.edit().remove(SAVED).apply()
    }

    fun anyAudioKey(): String? = unseal(ANY_AUDIO)

    /** Keeps the AnyAudio key, or forgets it for "". False when it couldn't be kept. */
    fun keepAnyAudioKey(key: String): Boolean {
        if (key.isNotEmpty()) return seal(ANY_AUDIO, key)
        prefs.edit().remove(ANY_AUDIO).apply()
        return true
    }

    private fun seal(name: String, secret: String): Boolean = try {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key()) }
        val sealed = cipher.iv + cipher.doFinal(secret.toByteArray())
        prefs.edit().putString(name, Base64.encodeToString(sealed, Base64.NO_WRAP)).apply()
        true
    } catch (e: Exception) {
        Core.log("Couldn't save $name: ${e.javaClass.simpleName}")
        false
    }

    private fun unseal(name: String): String? {
        val saved = prefs.getString(name, null) ?: return null
        return try {
            val sealed = Base64.decode(saved, Base64.NO_WRAP)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, sealed, 0, IV_LENGTH))
            String(cipher.doFinal(sealed, IV_LENGTH, sealed.size - IV_LENGTH))
        } catch (e: Exception) {
            Core.log("Saved $name couldn't be read; it has to be given again")
            null
        }
    }
}
