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

    /** A file chosen from the form (the reference song), kept in the app's own folder. */
    private val picker = FolderPick(this, PICK_FILE) { text, level -> say(text, level) }

    override fun pick(mime: String, folder: String, done: (String) -> Unit) = picker.start(mime, folder, done)

    override val copying: Boolean get() = picker.copying

    @Deprecated("Deprecated in Java")
    @Suppress("DEPRECATION")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        picker.finished(requestCode, resultCode, data)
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
