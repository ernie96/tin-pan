package land.melendez.tinpan

import android.app.Activity
import android.content.Intent

/** A chosen file's extension from its kind, when its name has none. */
internal val EXTENSIONS = mapOf(
    "image/png" to "png", "image/webp" to "webp", "image/jpeg" to "jpg",
    "audio/mpeg" to "mp3", "audio/mp4" to "m4a", "audio/x-m4a" to "m4a", "audio/wav" to "wav", "audio/x-wav" to "wav",
    "audio/flac" to "flac", "audio/x-flac" to "flac", "audio/ogg" to "ogg", "audio/aac" to "aac",
)

/**
 * A file chosen from a form's button (the reference song in Settings, a MIDI melody in Create): the phone's own
 * picker, then a copy kept in the app's own folder under the file's own name, which goes in the form. The forms
 * on pages of their own and the tabs of the main page both use it.
 */
class FolderPick(private val activity: Activity, private val requestCode: Int, private val say: (String, String) -> Unit) {
    /** A file being chosen: the folder it's kept in, and what's told its name. */
    private var waiting: Pair<String, (String) -> Unit>? = null
    /** How many chosen files are still being copied: a big one, or one from the cloud, takes a while. */
    private var copies = 0
    val copying: Boolean get() = copies > 0

    fun start(mime: String, folder: String, done: (String) -> Unit) {
        waiting = folder to done
        val choose = Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(mime)
        try {
            @Suppress("DEPRECATION")
            activity.startActivityForResult(choose, requestCode)
        } catch (e: android.content.ActivityNotFoundException) {
            waiting = null
            say(Core.text("went_wrong"), "error")
        }
    }

    /** The picker's answer, when it's this pick's: the chosen file copied into the folder. False for another's. */
    fun finished(code: Int, resultCode: Int, data: Intent?): Boolean {
        if (code != requestCode) return false
        val (folder, done) = waiting ?: return true
        waiting = null
        val uri = data?.data
        if (resultCode != Activity.RESULT_OK || uri == null) return true
        val shown = try {
            activity.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0).orEmpty() else "" }.orEmpty()
        } catch (e: Exception) {
            ""
        }
        // Only a plain file name: what a provider calls a file can't reach outside the folder.
        val named = shown.substringAfterLast('/').substringAfterLast('\\').trim().ifEmpty { folder }
        // Android 10's list of songs gives their titles, with no ending; Tin Pan goes by it, so it's added.
        val name = if (named.substringAfterLast('.', "").lowercase() in EXTENSIONS.values) named else EXTENSIONS[activity.contentResolver.getType(uri)]?.let { "$named.$it" } ?: named
        val dir = java.io.File(activity.filesDir, folder).apply { mkdirs() }
        copies++
        kotlin.concurrent.thread(name = "picking") {
            val copied = try {
                // Written apart and put in place only when whole, so a copy that fails leaves the one in use as it
                // was. The one in use stays until Settings is saved with another, which tidies the folder.
                val part = java.io.File(dir, ".$name.part")
                val whole = activity.contentResolver.openInputStream(uri)?.use { from -> part.outputStream().use { from.copyTo(it) } } != null
                whole && part.renameTo(java.io.File(dir, name))
            } catch (e: Exception) {
                Core.log("The chosen file wasn't copied", e)
                false
            }
            activity.runOnUiThread {
                copies--
                if (copied) done(name) else say(Core.text("went_wrong"), "error")
            }
        }
        return true
    }
}
