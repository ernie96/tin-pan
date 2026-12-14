package land.melendez.tinpan

import android.content.ContentValues
import android.content.Context
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import java.io.File
import java.io.IOException
import org.json.JSONObject

/** Where finished downloads go: with the phone's music (videos with its films), in a folder named Tin Pan. */
object Downloads {
    private const val FOLDER = "Tin Pan"

    /**
     * Puts a finished download's files where other apps find them, then empties the folder they were written in.
     * The phone takes only sound in its music folder, so a song saved with its lyrics, details or cover art
     * (Settings) goes with them into Download, where players that read timed lyrics find them beside it.
     */
    fun keep(context: Context, saved: JSONObject) {
        val files = saved.getJSONArray("files")
        if (files.length() == 0) throw IOException("The download left no file")
        val names = (0 until files.length()).map { files.getJSONObject(it).getString("name") }
        val withExtras = names.any { !isMedia(it) }
        for (i in 0 until files.length()) {
            val file = files.getJSONObject(i)
            keepOne(context, File(file.getString("path")), file.getString("name"), withExtras)
        }
        File(saved.getString("dir")).deleteRecursively()
    }

    private fun isMedia(name: String): Boolean {
        val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase()).orEmpty()
        return type.startsWith("audio/") || type.startsWith("video/")
    }

    private fun keepOne(context: Context, file: File, name: String, withExtras: Boolean) {
        val extension = name.substringAfterLast('.', "").lowercase()
        val video = extension == "mp4"
        val kind = when {
            withExtras -> Environment.DIRECTORY_DOWNLOADS
            video -> Environment.DIRECTORY_MOVIES
            else -> Environment.DIRECTORY_MUSIC
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            // Before Android 10 an app needs a permission to add to the shared music; the app's own music folder needs none.
            val dir = context.getExternalFilesDir(kind) ?: throw IOException("No storage to save to")
            file.copyTo(File(dir, name), overwrite = true)
            return
        }
        val resolver = context.contentResolver
        val collection = when {
            withExtras -> MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
            video -> MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
            else -> MediaStore.Audio.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
        }
        val entry = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, name)
            // An LRC file has no type the phone knows. Plain text would make it "Song.lrc.txt", which players
            // don't find beside the song; a type with no extension of its own keeps the name as it is.
            put(MediaStore.MediaColumns.MIME_TYPE, MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension) ?: when {
                video -> "video/mp4"
                extension in listOf("m4a", "mp3", "wav") -> "audio/mpeg"
                else -> "application/octet-stream"
            })
            put(MediaStore.MediaColumns.RELATIVE_PATH, "$kind/$FOLDER")
            // Hidden from other apps until it's whole.
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = resolver.insert(collection, entry) ?: throw IOException("The phone didn't take $name")
        try {
            (resolver.openOutputStream(uri) ?: throw IOException("The phone didn't open $name")).use { out -> file.inputStream().use { it.copyTo(out) } }
            resolver.update(uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        } catch (e: Exception) {
            resolver.delete(uri, null, null)
            throw e
        }
    }
}
