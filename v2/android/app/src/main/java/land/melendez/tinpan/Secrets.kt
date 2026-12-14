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
 * Where the saved sign-in (Suno's cookies) is kept, never in plain text: encrypted with a key that
 * lives in the Android Keystore and can't be taken off the phone.
 */
object Secrets {
    private const val KEY_NAME = "tinpan_sign_in"
    private const val SAVED = "sign_in"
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
        try {
            val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key()) }
            val sealed = cipher.iv + cipher.doFinal(cookies.toByteArray())
            prefs.edit().putString(SAVED, Base64.encodeToString(sealed, Base64.NO_WRAP)).apply()
        } catch (e: Exception) {
            android.util.Log.e("TinPan", "Couldn't save the sign-in: ${e.javaClass.simpleName}")
        }
    }

    /** The saved cookies, if there are any and they can be read. */
    fun load(): String? {
        val saved = prefs.getString(SAVED, null) ?: return null
        return try {
            val sealed = Base64.decode(saved, Base64.NO_WRAP)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, sealed, 0, IV_LENGTH))
            String(cipher.doFinal(sealed, IV_LENGTH, sealed.size - IV_LENGTH))
        } catch (e: Exception) {
            android.util.Log.w("TinPan", "Saved sign-in couldn't be read; a new sign-in is needed")
            null
        }
    }

    fun forget() {
        prefs.edit().remove(SAVED).apply()
    }
}
