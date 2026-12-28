package land.melendez.tinpan

import android.app.Activity
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.Editable
import android.text.TextWatcher
import android.view.View
import android.view.ViewGroup
import android.widget.AdapterView
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Spinner
import android.widget.TextView
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/**
 * Listen for Credits: one task to rate, as the desktop's window has it. Its songs play here, on a player of
 * their own (what was playing pauses first), and the seconds each has been heard are counted. Its questions
 * follow; one asked only after a certain answer shows once that answer is given. Send rating checks it all
 * with Tin Pan's own code; Skip moves on; Back leaves the task for Suno to give again.
 */
class ListenActivity : Activity() {
    private lateinit var task: JSONObject
    private lateinit var status: TextView
    private lateinit var texts: JSONObject
    private val main = Handler(Looper.getMainLooper())
    private var pad = 0

    /** The songs' player, once one has been played, and which song it has (-1: none). */
    private var player: ExoPlayer? = null
    private var current = -1
    private lateinit var heard: IntArray
    private var minSeconds = 0
    private var done = false
    private var inFront = false

    /** Each question's controls: what's chosen, its Other words, and the views to show or hide. */
    private class Asked(val key: String, val chosen: () -> List<String>, val other: EditText?, val views: List<View>, val shownWhen: JSONObject?, val otherViews: List<View>)

    private val asked = ArrayList<Asked>()
    private var other = ""

    /** What Tin Pan says while this is in front: a refusal, Suno's answer. */
    private val heardEvent: (JSONObject) -> Unit = { event ->
        if (inFront) {
            when (event.optString("event")) {
                "say" -> say(event.optString("said"), event.optString("level"))
                "failed" -> say(event.optString("error"), "error")
            }
        }
    }

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        val given = intent.getStringExtra(TASK)?.let(::JSONObject)
        if (given == null) {
            finish()
            return
        }
        task = given
        texts = task.getJSONObject("texts")
        other = task.optString("other")
        minSeconds = task.optInt("min_seconds")
        title = task.optString("title")
        pad = (16 * resources.displayMetrics.density).toInt()
        status = TextView(this).apply {
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
            setPadding(pad, pad / 2, pad, pad / 2)
        }
        val page = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, 0, pad, pad)
        }
        page.addView(TextView(this).apply {
            text = task.optString("intro")
            setTextIsSelectable(true)
        })
        val songs = task.getJSONArray("songs")
        heard = IntArray(songs.length())
        for (i in 0 until songs.length()) {
            page.addView(Button(this).apply {
                text = songs.getJSONObject(i).optString("label")
                setOnClickListener { playOrPause(i) }
            })
        }
        val questions = task.getJSONArray("questions")
        for (i in 0 until questions.length()) add(page, questions.getJSONObject(i))
        page.addView(Button(this).apply {
            text = texts.optString("send")
            setOnClickListener { send() }
        })
        page.addView(Button(this).apply {
            text = texts.optString("skip")
            setOnClickListener { skip() }
        })
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            fitsSystemWindows = true
            addView(status)
            addView(ScrollView(this@ListenActivity).apply { addView(page) }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        })
        updateShown()
        // "Rating sent.", for the one before: this screen is in front when it's said.
        task.optString("said").takeIf { it.isNotEmpty() }?.let { said -> status.post { say(said) } }
        // What was playing waits, so the songs to rate can be heard.
        Playback.ratingOpened(this)
        Core.listen(heardEvent)
        main.postDelayed(tick, SECOND_MS)
    }

    override fun onResume() {
        super.onResume()
        inFront = true
        Core.formShowing = true
    }

    override fun onPause() {
        inFront = false
        Core.formShowing = false
        super.onPause()
    }

    override fun onDestroy() {
        main.removeCallbacks(tick)
        Core.unlisten(heardEvent)
        Playback.ratingClosed(this)
        player?.release()
        player = null
        // Left without sending or skipping: Suno gives the task to someone else, or again later.
        if (!done && isFinishing && ::task.isInitialized) Core.send(JSONObject().put("op", "listen_release"))
        super.onDestroy()
    }

    // ── The songs ───────────────────────────────────────────────────────

    /** The player of the songs to rate: like the main one, it gives way to calls and plays on the output chosen. */
    private fun songPlayer(): ExoPlayer = player ?: Playback.newPlayer().also { made ->
        made.addListener(object : Player.Listener {
            // It didn't play, or stopped partway: that's said, and pressing it again starts it over.
            override fun onPlayerError(error: PlaybackException) {
                android.util.Log.w("TinPan", "Listen for Credits: song $current didn't play: ${error.errorCodeName}")
                current = -1
                say(Core.text("didnt_play"), "error")
            }
        })
        player = made
    }

    private fun playOrPause(i: Int) {
        val player = songPlayer()
        if (i != current) {
            current = i
            player.setMediaItem(MediaItem.fromUri(Uri.fromFile(File(task.getJSONArray("songs").getJSONObject(i).getString("path")))))
            player.prepare()
            player.play()
        } else if (player.isPlaying) {
            player.pause()
            say(Core.text("paused"))
        } else {
            // Heard to its end: from the start again.
            if (player.playbackState == Player.STATE_ENDED) player.seekTo(0)
            player.play()
            say(Core.text("playing"))
        }
    }

    /** Each second a song plays counts; once it's been heard long enough, that's said once. */
    private val tick: Runnable = object : Runnable {
        override fun run() {
            if (current >= 0 && player?.isPlaying == true) {
                heard[current]++
                if (heard[current] == minSeconds) {
                    val letter = task.getJSONArray("songs").getJSONObject(current).optString("letter")
                    say(texts.optString("heard").replace("{0}", letter))
                }
            }
            main.postDelayed(this, SECOND_MS)
        }
    }

    private fun listened(): JSONObject {
        val songs = task.getJSONArray("songs")
        return JSONObject().apply { for (i in 0 until songs.length()) put(songs.getJSONObject(i).getString("key"), heard[i]) }
    }

    // ── The questions ───────────────────────────────────────────────────

    private fun add(page: LinearLayout, question: JSONObject) {
        val views = ArrayList<View>()
        // The question names its list or box (labelFor), so a screen reader says both, with what's chosen.
        val fieldId = View.generateViewId()
        val heading = TextView(this).apply {
            text = question.optString("label")
            setTypeface(typeface, Typeface.BOLD)
            setPadding(0, pad, 0, pad / 2)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) isAccessibilityHeading = true
            if (question.optString("kind") != "many") labelFor = fieldId
        }
        page.addView(heading)
        views.add(heading)
        val choices = question.optJSONArray("choices") ?: JSONArray()
        val labels = (0 until choices.length()).map { choices.getJSONObject(it).optString("label") }
        val values = (0 until choices.length()).map { choices.getJSONObject(it).optString("value") }
        val allowOther = question.optBoolean("allow_other")
        val otherChoice = if (allowOther) listOf(texts.optString("other")) else emptyList()
        val chosen: () -> List<String> = when (question.optString("kind")) {
            "one" -> {
                val items = listOf(texts.optString("not_answered")) + labels + otherChoice
                val spinner = Spinner(this).apply {
                    id = fieldId
                    adapter = ArrayAdapter(this@ListenActivity, android.R.layout.simple_spinner_dropdown_item, items)
                    onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                        override fun onItemSelected(parent: AdapterView<*>?, view: View?, position: Int, id: Long) = updateShown()
                        override fun onNothingSelected(parent: AdapterView<*>?) {}
                    }
                }
                page.addView(spinner)
                views.add(spinner)
                val pick: () -> List<String> = {
                    when (val at = spinner.selectedItemPosition) {
                        -1, 0 -> emptyList()
                        in 1..values.size -> listOf(values[at - 1])
                        else -> listOf(other)
                    }
                }
                pick
            }
            "many" -> {
                val boxes = (labels + otherChoice).map { label ->
                    CheckBox(this).apply {
                        text = label
                        setOnCheckedChangeListener { _, _ -> updateShown() }
                    }
                }
                boxes.forEach {
                    page.addView(it)
                    views.add(it)
                }
                val pick: () -> List<String> = { boxes.mapIndexedNotNull { i, box -> if (box.isChecked) values.getOrElse(i) { other } else null } }
                pick
            }
            else -> {
                val words = EditText(this).apply {
                    id = fieldId
                    minLines = 2
                    addTextChangedListener(watcher)
                }
                page.addView(words)
                views.add(words)
                val pick: () -> List<String> = { listOfNotNull(words.text.toString().trim().takeIf { it.isNotEmpty() }) }
                pick
            }
        }
        // The words for Other: there only once Other is chosen (a typed answer has no Other).
        var otherViews: List<View> = emptyList()
        var otherBox: EditText? = null
        if (allowOther && question.optString("kind") != "text") {
            val box = EditText(this).apply {
                id = View.generateViewId()
                setSingleLine()
            }
            val label = TextView(this).apply {
                text = question.optString("other_label")
                labelFor = box.id
            }
            page.addView(label)
            page.addView(box)
            otherViews = listOf(label, box)
            otherBox = box
        }
        asked.add(Asked(question.optString("key"), chosen, otherBox, views, question.optJSONObject("shown_when"), otherViews))
    }

    private val watcher = object : TextWatcher {
        override fun beforeTextChanged(text: CharSequence?, start: Int, count: Int, after: Int) {}
        override fun onTextChanged(text: CharSequence?, start: Int, before: Int, count: Int) {}
        override fun afterTextChanged(text: Editable?) = updateShown()
    }

    /** A question asked only after a certain answer to another is shown once that answer is given. */
    private fun isShown(question: Asked, answers: Map<String, List<String>>): Boolean {
        val wanted = question.shownWhen ?: return true
        val values = wanted.optJSONArray("values") ?: return true
        val given = answers[wanted.optString("key")].orEmpty()
        return (0 until values.length()).any { values.getString(it) in given }
    }

    private fun answers(): Map<String, List<String>> = asked.associate { it.key to it.chosen() }

    private fun updateShown() {
        val answers = answers()
        for (question in asked) {
            val shown = isShown(question, answers)
            question.views.forEach { it.visibility = if (shown) View.VISIBLE else View.GONE }
            // The words for Other are asked only with Other chosen.
            val otherShown = shown && other in answers[question.key].orEmpty()
            question.otherViews.forEach { it.visibility = if (otherShown) View.VISIBLE else View.GONE }
        }
    }

    // ── Sending ─────────────────────────────────────────────────────────

    private fun send() {
        val answers = answers()
        val values = JSONObject()
        val others = JSONObject()
        // Every question's answer: Tin Pan's own code decides which were asked, as on the desktop.
        for (question in asked) {
            values.put(question.key, JSONArray(answers[question.key].orEmpty()))
            question.other?.text?.toString()?.trim()?.takeIf { it.isNotEmpty() }?.let { others.put(question.key, it) }
        }
        finishWith(JSONObject().put("op", "listen_send").put("values", values).put("others", others).put("listened", listened()))
    }

    private fun skip() = finishWith(JSONObject().put("op", "listen_skip").put("listened", listened()))

    /** The rating or the skip: the screen closes once Tin Pan takes it, and says why when it doesn't. */
    private fun finishWith(request: JSONObject) {
        if (done) return
        // What's said about it comes after the screen has gone: the page under it says it.
        inFront = false
        Core.formShowing = false
        val refused = Core.ask(request)
        if (refused != null) {
            inFront = true
            Core.formShowing = true
            say(refused, "error")
            return
        }
        done = true
        // The next task may open before the phone clears this page away.
        player?.pause()
        finish()
    }

    /** Says one line, at the speech level Settings allows for it: "quiet" news, an "error", or asked for (""). */
    private fun say(text: String, level: String = "") {
        if (text.isEmpty()) return
        Core.remember(text)
        if (!Core.spoken(level)) return
        // Emptied first, so the same line twice is read again.
        status.text = ""
        status.post { status.text = text }
    }

    companion object {
        const val TASK = "task"
        private const val SECOND_MS = 1000L
    }
}
