package land.melendez.tinpan

import android.app.Application
import android.content.Context
import android.os.Handler
import android.os.Looper
import java.io.File
import java.util.Locale
import kotlin.concurrent.thread
import org.json.JSONArray
import org.json.JSONObject

/**
 * Tin Pan's own code, the Rust library the desktop app is built on (crates/tinpan-mobile). Requests go
 * to its network thread and come back at once; what happened arrives later as events.
 */
object Core {
    init {
        System.loadLibrary("tinpan_mobile")
    }

    @JvmStatic
    private external fun init(context: Context)

    @JvmStatic
    private external fun request(json: String): String

    @JvmStatic
    private external fun events(waitMs: Int): String

    private lateinit var texts: JSONObject

    /** The app menu's entries: each a label and the request it sends. */
    lateinit var menu: JSONArray
        private set
    private lateinit var app: Application
    private val main = Handler(Looper.getMainLooper())
    private val listeners = ArrayList<(JSONObject) -> Unit>()

    /** A form is in front: it says what's said, so the page under it doesn't keep it to say again later. */
    var formShowing = false

    fun start(app: Application) {
        // Tin Pan's own code works in the temp folder (uploads, clean-up); Android's default isn't the app's to write.
        val temp = File(app.cacheDir, "tmp").apply { mkdirs() }
        try {
            android.system.Os.setenv("TMPDIR", temp.path, true)
        } catch (e: android.system.ErrnoException) {
            android.util.Log.w("TinPan", "TMPDIR wasn't set", e)
        }
        init(app)
        this.app = app
        val start = JSONObject().put("op", "start").put("language", prefs(app).getString("language", "") ?: "").put("system_language", Locale.getDefault().language)
            .put("system", "Android ${android.os.Build.VERSION.RELEASE} (API ${android.os.Build.VERSION.SDK_INT})")
            .put("download_format", prefs(app).getString("download_format", "mp3"))
            .apply { for (key in EXTRAS) put(key, prefs(app).getBoolean(key, false)) }
            .apply { keptCleanup(this) }
            // The update declined at start, and the last message about Tin Pan shown.
            .put("skipped_version", prefs(app).getString("skipped_version", ""))
            .put("seen_message", prefs(app).getString("seen_message", "0"))
            .put("log_dir", File(app.filesDir, "logs").path)
            .put("song_dir", songDir(app).path)
            // Files chosen in forms and kept for good (the clean-up's reference song) are under this.
            .put("files_dir", app.filesDir.path).put("download_dir", File(app.cacheDir, "downloads").path)
            .put("library_filters", prefs(app).getString(LIBRARY_FILTERS, "") ?: "")
            .put("any_audio_key", Secrets.anyAudioKey() ?: "")
        val started = JSONObject(request(start.toString()))
        texts = started.getJSONObject("texts")
        beforeStart.forEach(::request)
        beforeStart.clear()
        menu = started.getJSONArray("menu")
        thread(name = "events", isDaemon = true) {
            while (true) {
                val happened = JSONArray(events(EVENT_WAIT_MS))
                if (happened.length() > 0) main.post { for (i in 0 until happened.length()) tell(happened.getJSONObject(i)) }
            }
        }
    }

    /** Where songs fetched for playing are kept. */
    fun songDir(context: Context) = File(context.cacheDir, "songs")

    /** One of the app's own texts, in the phone's language. */
    fun text(id: String): String = texts.optString(id, id)

    /** Hears every event, on the main thread, until `unlisten`. */
    fun listen(listener: (JSONObject) -> Unit) {
        listeners.add(listener)
    }

    fun unlisten(listener: (JSONObject) -> Unit) {
        listeners.remove(listener)
    }

    /** Sends a request from the main thread. It doesn't wait: the result is an event. */
    fun send(message: JSONObject) {
        val reply = JSONObject(request(message.toString()))
        // A request that couldn't be sent, or one that needed no waiting.
        if (reply.has("error")) reply.put("event", "failed")
        if (reply.has("event")) main.post { tell(reply) }
    }

    /** Sends a request whose refusal the caller shows itself: why it can't be done, or null when it was sent. */
    fun ask(message: JSONObject): String? {
        val reply = JSONObject(request(message.toString()))
        if (reply.has("error")) return reply.optString("error")
        if (reply.has("event")) main.post { tell(reply) }
        return null
    }

    /** A song's row drawn again with the change a "row" event brought; null when it can't be. */
    fun redrawn(row: JSONObject, change: JSONObject): JSONObject? =
        JSONObject(request(JSONObject().put("op", "row").put("row", row).put("change", change).toString())).takeIf { !it.has("error") }

    /** What went wrong before Tin Pan's log was open. */
    private val beforeStart = ArrayList<String>()

    /** What went wrong in the app's own code, for Tin Pan's log, which a problem report can include, and Android's. */
    fun log(line: String, e: Throwable? = null) {
        android.util.Log.w("TinPan", line, e)
        val asked = JSONObject().put("op", "log").put("line", if (e == null) line else "$line: $e").toString()
        if (::texts.isInitialized) request(asked) else beforeStart.add(asked)
    }

    /** Says a line from the app's own code, as if Tin Pan's network thread had: every listener hears it. */
    fun say(text: String, level: String = "") {
        if (text.isNotEmpty()) tell(JSONObject().put("event", "say").put("said", text).apply { if (level.isNotEmpty()) put("level", level) })
    }

    /** A line that only means something now (a lyric as it's sung): not kept to say later when no page is in front. */
    fun sayNow(text: String) {
        if (text.isNotEmpty()) tell(JSONObject().put("event", "say").put("said", text).put("now_only", true))
    }

    private fun tell(event: JSONObject) {
        // New sign-in cookies, or ones Suno's sign-in service changed: the newest are the ones to keep.
        event.optString("cookies").takeIf { it.isNotEmpty() && !event.isNull("cookies") }?.let(Secrets::save)
        // An AnyAudio key to keep, or to forget (""). It goes no further than here.
        event.remove("any_audio_key")?.let { key ->
            if (!Secrets.keepAnyAudioKey(key.toString())) event.put("said", text("key_not_saved")).put("level", "error")
        }
        // New Library filters, kept for the next run.
        event.optString("library_filters").takeIf { it.isNotEmpty() }?.let { prefs(app).edit().putString(LIBRARY_FILTERS, it).apply() }
        // New Settings, kept: the player reads its own from the same place.
        event.optJSONObject("settings")?.let(::keep)
        // A finished download is kept whatever page is open, or none: then it's said like anything else.
        if (event.optString("event") == "saved") {
            thread(name = "saving") {
                val kept = try {
                    Downloads.keep(app, event)
                    true
                } catch (e: Exception) {
                    log("A download wasn't saved", e)
                    false
                }
                // Saved is background news; a song that couldn't be kept is an error.
                main.post { tell(JSONObject().put("event", "say").put("said", if (kept) event.optString("said") else text("went_wrong")).put("level", if (kept) event.optString("level") else "error")) }
            }
            return
        }
        // A form's answer (lyrics written, style ideas) goes to the form that asked, by its number; one closed since
        // then gets none.
        when (event.optString("event")) {
            "fill", "choose" -> {
                forms[event.optInt("form")]?.invoke(event)
                return
            }
        }
        for (listener in ArrayList(listeners)) listener(event)
    }

    /** Keeps settings: ticks as ticks, anything else as text. */
    fun keep(chosen: JSONObject) {
        val edit = prefs(app).edit()
        for (key in chosen.keys()) {
            when (val value = chosen.get(key)) {
                is Boolean -> edit.putBoolean(key, value)
                else -> edit.putString(key, value.toString())
            }
        }
        edit.apply()
    }

    /** The open forms, each by the number its requests carry, with what hears its answers. */
    private val forms = HashMap<Int, (JSONObject) -> Unit>()
    private var lastForm = 0

    /** A form opened: the number its requests carry, so what it asked for comes back to `answered`. */
    fun openForm(answered: (JSONObject) -> Unit): Int {
        lastForm += 1
        forms[lastForm] = answered
        return lastForm
    }

    /** A form closed: answers it asked for go nowhere. */
    fun closeForm(number: Int) {
        forms.remove(number)
    }

    // ── What's said ─────────────────────────────────────────────────────

    /**
     * Messages kept for the message history, newest first, each with its time, as many as the desktop
     * keeps; and the last one, for Repeat.
     */
    private val history = ArrayDeque<String>()
    private const val HISTORY_SIZE = 100
    var last: String? = null
        private set
    private var lastAt = 0L

    fun remember(text: String) {
        val now = System.currentTimeMillis()
        // The same event heard by two screens at once is one message.
        if (text == last && now - lastAt < 1000) return
        last = text
        lastAt = now
        history.addFirst(java.text.SimpleDateFormat("HH:mm", java.util.Locale.ROOT).format(java.util.Date(now)) + " " + text)
        while (history.size > HISTORY_SIZE) history.removeLast()
    }

    fun history(): List<String> = history.toList()

    /**
     * Whether a line is spoken at the speech level in Settings, as on the desktop: errors always, what was
     * asked for unless only errors are, and background news ("quiet") only when everything is.
     */
    fun spoken(level: String): Boolean = when (prefs(app).getString(SPEECH_LEVEL, EVERYTHING)) {
        ERRORS_ONLY -> level == "error"
        ASKED_FOR -> level != "quiet"
        else -> true
    }

    /** Settings, When a list reaches the playing song: a click, "playing", both, or nothing (the desktop's names). */
    fun playingCue(): String = prefs(app).getString(PLAYING_CUE, "Click") ?: "Click"

    fun cueClicks() = playingCue().let { it == "Click" || it == "ClickAndSay" }

    fun cueSays() = playingCue().let { it == "Say" || it == "ClickAndSay" }

    /** Settings, Check for new versions when Tin Pan starts: on unless turned off, as on the desktop. */
    fun checksUpdates(): Boolean = prefs(app).getBoolean(CHECK_UPDATES, true)

    private const val CHECK_UPDATES = "check_updates"
    private const val PLAYING_CUE = "playing_cue"
    private const val SPEECH_LEVEL = "speech_level"
    private const val EVERYTHING = "Everything"
    private const val ASKED_FOR = "AskedFor"
    private const val ERRORS_ONLY = "ErrorsOnly"

    /** The Settings as kept, for the Settings form to start from. */
    fun currentSettings(): JSONObject {
        val kept = prefs(app)
        return JSONObject()
            .put("language", kept.getString("language", ""))
            .put("live_lyrics", kept.getBoolean("live_lyrics", false))
            .put("all_lyric_lines", kept.getBoolean("all_lyric_lines", false))
            .put("autoplay", kept.getBoolean("autoplay", false))
            .put("download_format", kept.getString("download_format", "mp3"))
            .put("speech_level", kept.getString(SPEECH_LEVEL, EVERYTHING))
            .put(PLAYING_CUE, playingCue())
            .put(CHECK_UPDATES, checksUpdates())
            // Audio output: the outputs connected now, for the choices, and the two kept.
            .put("outputs", org.json.JSONArray(Outputs.names()))
            .put("output_device", kept.getString("output_device", ""))
            .put("second_output_device", kept.getString("second_output_device", ""))
            .apply { for (key in EXTRAS) put(key, kept.getBoolean(key, false)) }
            .apply { keptCleanup(this) }
    }

    /** Settings' clean-up as kept (ticks and numbers); Tin Pan's own code fills in sunscreen's values for the rest. */
    private fun keptCleanup(into: JSONObject) {
        for ((key, value) in prefs(app).all) if (key.startsWith("cleanup_") && value != null) into.put(key, value)
    }

    /** Settings, Also save next to each download. */
    private val EXTRAS = listOf("save_lyrics", "save_timed_lyrics", "save_details", "save_cover")

    /** The app's own settings (the Library filters, Settings); the sign-in is kept apart, sealed, by Secrets. */
    private fun prefs(context: Context) = context.getSharedPreferences("tinpan_settings", Context.MODE_PRIVATE)

    private const val LIBRARY_FILTERS = "library_filters"
    private const val EVENT_WAIT_MS = 60_000
}

class TinPanApp : Application() {
    override fun onCreate() {
        super.onCreate()
        Secrets.open(this)
        Core.start(this)
        Playback.start(this)
        Outputs.start(this)
    }
}
