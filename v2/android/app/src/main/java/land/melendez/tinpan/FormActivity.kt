package land.melendez.tinpan

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import org.json.JSONObject

/**
 * A form on a page of its own (Settings, Report a problem, Upload...): the form closes once its request is
 * taken, and says why when it isn't. Back closes it without sending. Create and the forms made from a song
 * open as tabs of the main page instead.
 */
class FormActivity : Activity(), FormView.Host {
    private lateinit var status: TextView
    private var form: FormView? = null
    private var inFront = false
    private var saidMeanwhile: String? = null

    override val showing: Boolean get() = inFront
    override val speaksEvents = true

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        val described = intent.getStringExtra(FORM)?.let(::JSONObject)
        if (described == null) {
            finish()
            return
        }
        title = described.optString("title")
        val pad = (16 * resources.displayMetrics.density).toInt()
        // What's said while the form is open: a screen reader reads it when it changes. It stays above the fields.
        status = TextView(this).apply {
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
            setPadding(pad, pad / 2, pad, pad / 2)
        }
        val shown = FormView(this, described, this)
        form = shown
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            fitsSystemWindows = true
            addView(status)
            addView(shown.view, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        })
        // What opening it did (Reuse prompt filled it), said once it's in front.
        say(described.optString("said"))
    }

    override fun onResume() {
        super.onResume()
        inFront = true
        Core.formShowing = true
        saidMeanwhile?.let { say(it) }
        saidMeanwhile = null
        form?.shown()
    }

    override fun onPause() {
        inFront = false
        Core.formShowing = false
        super.onPause()
    }

    override fun onDestroy() {
        form?.close()
        super.onDestroy()
    }

    // What's said about it ("Sending to Suno.") comes after the form has gone: the page under it says it.
    override fun sending(going: Boolean) {
        inFront = !going
        Core.formShowing = !going
    }

    override fun sent() = finish()

    /** A file being chosen: the folder it's kept in, and what's told its name. */
    private var picking: Pair<String, (String) -> Unit>? = null

    override fun pick(mime: String, folder: String, done: (String) -> Unit) {
        picking = folder to done
        val choose = Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(mime)
        try {
            @Suppress("DEPRECATION")
            startActivityForResult(choose, PICK_FILE)
        } catch (e: android.content.ActivityNotFoundException) {
            picking = null
            say(Core.text("went_wrong"), "error")
        }
    }

    /** The chosen file, copied into the app's own folder under its own name, which goes in the form. */
    @Deprecated("Deprecated in Java")
    @Suppress("DEPRECATION")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode != PICK_FILE) return
        val (folder, done) = picking ?: return
        picking = null
        val uri = data?.data
        if (resultCode != RESULT_OK || uri == null) return
        val shown = try {
            contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0).orEmpty() else "" }.orEmpty()
        } catch (e: Exception) {
            ""
        }
        // Only a plain file name: what a provider calls a file can't reach outside the folder.
        val name = shown.substringAfterLast('/').substringAfterLast('\\').trim().ifEmpty { "reference" }
        val dir = java.io.File(filesDir, folder).apply { mkdirs() }
        kotlin.concurrent.thread(name = "picking") {
            val copied = try {
                // Written apart and put in place only when whole, so a copy that fails leaves the one in use as it
                // was. The one in use stays until Settings is saved with another, which tidies the folder.
                val part = java.io.File(dir, ".$name.part")
                val whole = contentResolver.openInputStream(uri)?.use { from -> part.outputStream().use { from.copyTo(it) } } != null
                whole && part.renameTo(java.io.File(dir, name))
            } catch (e: Exception) {
                android.util.Log.w("TinPan", "The chosen file wasn't copied", e)
                false
            }
            runOnUiThread { if (copied) done(name) else say(Core.text("went_wrong"), "error") }
        }
    }

    /** Says one line, at the speech level Settings allows for it: "quiet" news, an "error", or asked for (""). */
    override fun say(text: String, level: String) {
        if (text.isEmpty()) return
        Core.remember(text)
        if (!Core.spoken(level)) return
        if (!inFront) {
            saidMeanwhile = text
            return
        }
        // Emptied first, so the same line twice (the same refusal again) is read again.
        status.text = ""
        status.post { status.text = text }
    }

    companion object {
        const val FORM = "form"
        private const val PICK_FILE = 1
    }
}
