package land.melendez.tinpan

import android.app.Application
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.ForwardingPlayer
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/**
 * What's playing. It lives as long as the app, not the main page, so songs go on one after another with
 * the app in the background or the screen off. PlaybackService shows it to the phone, which gives the
 * lock screen's controls and a headset's buttons.
 *
 * As on the desktop: songs queued in Up next play after the current one, before the list it came from
 * carries on; the song and where it was are kept for Resume; and the song's timed lyrics can be read
 * line by line as they're sung.
 */
object Playback {
    const val SEEK_MS = 10_000L
    private const val SONG_FILES_KEPT = 4
    private const val TICK_MS = 100L
    private const val IDLE_TICK_MS = 1000L
    /** Where the song is gets kept for Resume this often. */
    private const val KEEP_EVERY_MS = 5000L
    /** Near the end, Resume starts the song over instead of at its last seconds. */
    private const val START_OVER_WITHIN_S = 15.0
    /** Speech takes a moment to start, so lines are said this much early. */
    private const val LYRICS_LEAD_S = 0.15

    private lateinit var app: Application
    private var exo: ExoPlayer? = null
    private val main = Handler(Looper.getMainLooper())

    /** The song being fetched to play, the list it was asked for from, and whether it's from Up next. */
    private var wanted: MainActivity.Row? = null
    private var wantedFrom: MainActivity.Screen? = null
    private var wantedQueued = false

    /** The song playing, and the list it's playing from: the next and the previous song are that list's. */
    var playing: String? = null
        private set(value) {
            if (field == value) return
            field = value
            playingChanged?.invoke()
        }
    /** The main page's song list, shown again when the playing song changes: it can say "playing" after it. */
    var playingChanged: (() -> Unit)? = null
    private var playingRow: MainActivity.Row? = null
    private var playingFile: File? = null
    private var from: MainActivity.Screen? = null
    /** The last song played from that list: after Up next's songs, the list goes on from it. */
    private var fromAt: String? = null

    /** Up next, in order. */
    private val queue = ArrayList<MainActivity.Row>()

    /** The song Resume started, and where in it to start. */
    private var resumeAt: Pair<String, Long>? = null

    /** The playing song's timed lines, the last one said, and whether to say when it has none. */
    private var lines: List<Pair<Double, String>>? = null
    private var lineSaid = -1
    private var sayNoLines = false
    private var keptWhen = 0L

    /** The player as the phone's own controls see it: next and previous are Tin Pan's. */
    val forPhone: Player by lazy { PhonePlayer(player()) }

    fun start(app: Application) {
        this.app = app
        Core.listen(::heard)
    }

    private fun settings() = app.getSharedPreferences("tinpan_settings", Context.MODE_PRIVATE)

    private fun text(id: String, vararg values: String): String =
        values.foldIndexed(Core.text(id)) { i, said, value -> said.replace("{$i}", value) }

    private fun heard(event: JSONObject) {
        when (event.optString("event")) {
            "song" -> startPlaying(event)
            // A song moved to the trash or deleted stops if it's the one playing, and leaves Up next.
            "removed" -> {
                val ids = event.getJSONArray("ids").let { all -> (0 until all.length()).map(all::getString) }
                queue.removeAll { it.id in ids }
                if (playing?.let { it in ids } == true) stop()
            }
            "autoplay" -> picked(event.optJSONArray("rows") ?: JSONArray())
            "signed_out" -> {
                queue.clear()
                stop()
                forgetResume()
            }
            // Only while lyrics are being read: one switched off before its lines came isn't armed.
            "timed_lyrics" -> if (event.optString("id") == playing && settings().getBoolean(LIVE_LYRICS, false)) {
                val all = event.optJSONArray("lines") ?: JSONArray()
                lines = (0 until all.length()).map { all.getJSONObject(it).let { line -> line.optDouble("start") to line.optString("text") } }
                lineSaid = -1
                if (lines.isNullOrEmpty() && sayNoLines) Core.say(text("no_timed_lyrics"))
            }
        }
    }

    @OptIn(UnstableApi::class)
    private fun player(): ExoPlayer = exo ?: ExoPlayer.Builder(app)
        .setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(), true)
        // Unplugging the headphones pauses.
        .setHandleAudioBecomingNoisy(true)
        // Keeps the phone awake enough to play with its screen off.
        .setWakeMode(C.WAKE_MODE_LOCAL)
        .setSeekBackIncrementMs(SEEK_MS)
        .setSeekForwardIncrementMs(SEEK_MS)
        .build().also { made ->
            made.setPreferredAudioDevice(output)
            made.addListener(object : Player.Listener {
                override fun onPlaybackStateChanged(state: Int) {
                    if (state == Player.STATE_ENDED) next(atEnd = true)
                }

                // However it went on (here, the lock screen, a headset), the lyrics and Resume follow it again.
                override fun onIsPlayingChanged(isPlaying: Boolean) {
                    if (isPlaying) {
                        main.removeCallbacks(tick)
                        main.post(tick)
                    }
                }

                override fun onPlayerError(error: PlaybackException) {
                    android.util.Log.w("TinPan", "Playing didn't work: ${error.errorCodeName}")
                    // A file that won't play isn't kept to fail again; the next song plays, as at a song's end.
                    playingFile?.delete()
                    playingFile = null
                    next(atEnd = true)
                }
            })
            exo = made
        }

    /** Asks for a song's file; it plays when the file is in. */
    fun play(row: MainActivity.Row, from: MainActivity.Screen?, queued: Boolean = false) {
        if (!row.canPlay) {
            Core.say(Core.text("not_ready"))
            return
        }
        wanted = row
        wantedFrom = from
        wantedQueued = queued
        Core.send(JSONObject().put("op", "play").put("clip", row.json.getJSONObject("clip")))
    }

    /** Whether this song is the one waited for, which then no longer is: fetching it failed. */
    fun gaveUpOn(id: String): Boolean = (wanted?.id == id).also {
        if (it) {
            wanted = null
            resumeAt = null
        }
    }

    /** A list took the place of another on screen: what plays from the old one goes on from the new one. */
    fun moved(old: MainActivity.Screen, new: MainActivity.Screen) {
        if (from === old) from = new
        if (wantedFrom === old) wantedFrom = new
    }

    /** The song asked for is in a file. */
    private fun startPlaying(event: JSONObject) {
        val id = event.getString("id")
        val row = wanted
        // Another song was asked for meanwhile, or Stop was pressed.
        if (row?.id != id) return
        wanted = null
        val file = File(event.getString("path"))
        val about = MediaMetadata.Builder().setTitle(event.optString("title")).setArtist(event.optString("artist"))
        if (!event.isNull("image")) about.setArtworkUri(Uri.parse(event.optString("image")))
        startService()
        val startAt = resumeAt?.takeIf { it.first == id }?.second ?: 0L
        resumeAt = null
        player().run {
            setMediaItem(MediaItem.Builder().setMediaId(id).setUri(Uri.fromFile(file)).setMediaMetadata(about.build()).build(), startAt)
            prepare()
            play()
        }
        playing = id
        playingRow = row
        playingFile = file
        // A song from Up next leaves the list where it was, to go on from there afterwards.
        if (!wantedQueued) {
            from = wantedFrom
            fromAt = id
        }
        keepNewestFiles(file)
        lines = null
        sayNoLines = false
        if (settings().getBoolean(LIVE_LYRICS, false)) askForLines(row)
        // The song is kept for Resume once; afterwards only where it is.
        resumeFile().edit().putString(RESUME_ROW, row.json.toString()).putFloat(RESUME_SECONDS, startAt / 1000f).apply()
        keptAt = startAt / 1000
        fetchAhead()
    }

    /** The song after the playing one is fetched now, so it starts at once when its turn comes, screen on or off. */
    private fun fetchAhead() {
        if (playing == null) return
        following()?.let { Core.send(JSONObject().put("op", "fetch_ahead").put("clip", it.json.getJSONObject("clip"))) }
    }

    /** The service is what lets it go on playing once the app is left; it may have stopped while paused. */
    private fun startService() {
        try {
            app.startService(Intent(app, PlaybackService::class.java))
        } catch (e: IllegalStateException) {
            android.util.Log.w("TinPan", "The playback service didn't start", e)
        }
    }

    /** The song after the one playing: Up next's first, then the list's after the last one played from it. */
    private fun following(): MainActivity.Row? = queue.firstOrNull { it.canPlay } ?: afterInList()

    /** None when the last song played from the list has left it (the list was read again). */
    private fun afterInList(): MainActivity.Row? {
        val rows = from?.rows ?: return null
        val at = rows.indexOfFirst { it.id == fromAt }
        return if (at < 0) null else rows.drop(at + 1).firstOrNull { it.isSong && it.canPlay }
    }

    /**
     * The next song: Up next's first, or the one after in the list it's playing from, fetching the list's
     * next page when it has one. `atEnd`: the song ended by itself, so the end of the list is said rather
     * than nothing.
     */
    fun next(atEnd: Boolean) {
        if (playing == null) {
            if (!atEnd) Core.say(Core.text("nothing_playing"))
            return
        }
        queue.firstOrNull { it.canPlay }?.let { queued ->
            queue.remove(queued)
            play(queued, from, queued = true)
            return
        }
        val from = from
        if (from == null) return ended(atEnd, Core.text("stopped"))
        val next = afterInList()
        val was = playing
        when {
            next != null -> play(next, from)
            // Once the page is in, unless another song was chosen meanwhile.
            from.more?.invoke { if (playing == was && wanted == null) next(atEnd) } == true -> {}
            else -> ended(atEnd, from.end ?: Core.text("stopped"))
        }
    }

    /**
     * The list has no song after this one. When the song ended by itself and Settings allows it, songs Suno
     * picks keep playing, as on the desktop; otherwise the end is said.
     */
    private fun ended(atEnd: Boolean, said: String) {
        val seed = playing
        if (atEnd && seed != null && !waitingForPicks && settings().getBoolean(AUTOPLAY, false)) {
            endSaid = said
            // Refused (signed out): the end is said, and the next end asks again.
            waitingForPicks = Core.ask(JSONObject().put("op", "autoplay").put("seed", seed)) == null
            if (waitingForPicks) return
        }
        // Next pressed while Suno's picks were on their way: they aren't wanted any more.
        waitingForPicks = false
        if (atEnd) playing = null
        Core.say(said)
    }

    /** Suno's picks came: queued and started, or the end said when there are none. */
    private fun picked(rows: JSONArray) {
        if (!waitingForPicks) return
        waitingForPicks = false
        // Something else started meanwhile: the picks aren't wanted any more.
        if (wanted != null || exo?.isPlaying == true) return
        if (rows.length() == 0) {
            playing = null
            return Core.say(endSaid)
        }
        for (i in 0 until rows.length()) queue.add(MainActivity.Row(rows.getJSONObject(i)))
        next(atEnd = true)
    }

    private var waitingForPicks = false
    private var endSaid = ""

    fun previous() {
        val from = from
        if (playing == null || from == null) {
            if (playing == null) Core.say(Core.text("nothing_playing")) else exo?.seekTo(0)
            return
        }
        val before = from.rows.take(maxOf(from.rows.indexOfFirst { it.id == fromAt }, 0)).lastOrNull { it.isSong && it.canPlay }
        if (before != null) {
            play(before, from)
        } else {
            exo?.seekTo(0)
            Core.say(text("first_song"))
        }
    }

    fun seekBy(ms: Long) {
        val player = exo
        if (playing == null || player == null) {
            Core.say(Core.text("nothing_playing"))
            return
        }
        player.seekTo((player.currentPosition + ms).coerceAtLeast(0))
    }

    /** Back or forward a part of the song, in percent of its length. */
    fun seekPercent(percent: Int) {
        val length = exo?.duration?.takeIf { it > 0 } ?: return Core.say(Core.text("nothing_playing"))
        seekBy(length * percent / 100)
    }

    fun restart() {
        if (playing == null) return Core.say(Core.text("nothing_playing"))
        exo?.seekTo(0)
    }

    /** The cue that the screen reader reached the playing song: the desktop's soft 30 ms tick, made here, over the song. */
    private val clickSound: android.media.AudioTrack? by lazy {
        val rate = 44_100
        val samples = ShortArray(rate * 30 / 1000) { i ->
            val t = i.toDouble() / rate
            (kotlin.math.sin(2 * Math.PI * 1800.0 * t) * kotlin.math.exp(-t * 180.0) * 0.3 * Short.MAX_VALUE).toInt().toShort()
        }
        try {
            android.media.AudioTrack.Builder()
                .setAudioAttributes(android.media.AudioAttributes.Builder().setUsage(android.media.AudioAttributes.USAGE_MEDIA).setContentType(android.media.AudioAttributes.CONTENT_TYPE_SONIFICATION).build())
                .setAudioFormat(android.media.AudioFormat.Builder().setEncoding(android.media.AudioFormat.ENCODING_PCM_16BIT).setSampleRate(rate).setChannelMask(android.media.AudioFormat.CHANNEL_OUT_MONO).build())
                .setTransferMode(android.media.AudioTrack.MODE_STATIC)
                .setBufferSizeInBytes(samples.size * 2)
                .build()
                .also {
                    it.write(samples, 0, samples.size)
                    it.setPreferredDevice(output)
                    clickMade = true
                }
        } catch (e: Exception) {
            android.util.Log.w("TinPan", "No click sound: $e")
            null
        }
    }

    /** The output Settings' Audio output chose, or null for the phone's own choice; the click goes there too. */
    private var output: android.media.AudioDeviceInfo? = null

    @OptIn(UnstableApi::class)
    fun preferOutput(device: android.media.AudioDeviceInfo?) {
        output = device
        exo?.setPreferredAudioDevice(device)
        // A click not made yet takes the output when it is.
        if (clickMade) clickSound?.setPreferredDevice(device)
    }

    private var clickMade = false

    fun click() {
        val track = clickSound ?: return
        try {
            if (track.playState != android.media.AudioTrack.PLAYSTATE_STOPPED) track.stop()
            track.reloadStaticData()
            track.play()
        } catch (e: IllegalStateException) {
            android.util.Log.w("TinPan", "The click didn't play: $e")
        }
    }

    /** Pauses what's playing, without a word: Listen for Credits' songs are about to play. */
    fun pauseIfPlaying() {
        exo?.takeIf { it.isPlaying }?.pause()
    }

    /** Pauses or goes on, saying which. False when nothing is playing. */
    fun playOrPause(): Boolean {
        val player = exo
        if (playing == null || player == null) return false
        if (player.isPlaying) {
            player.pause()
            Core.say(Core.text("paused"))
        } else {
            startService()
            player.play()
            Core.say(Core.text("playing"))
        }
        return true
    }

    fun stop(said: Boolean = false) {
        wanted = null
        waitingForPicks = false
        resumeAt = null
        playingFile = null
        playing = null
        playingRow = null
        from = null
        fromAt = null
        lines = null
        main.removeCallbacks(tick)
        exo?.stop()
        exo?.clearMediaItems()
        if (said) Core.say(Core.text("stopped"))
    }

    /** What's playing: the song and where it is, as the desktop's F3 says it. */
    fun nowPlaying() {
        val player = exo
        val title = player?.mediaMetadata?.title?.toString()
        if (playing == null || player == null || title == null) return Core.say(Core.text("nothing_playing"))
        val at = time(player.currentPosition)
        val place = if (player.duration > 0) text("of", at, time(player.duration)) else at
        Core.say(text(if (player.isPlaying) "playing_at" else "paused_at", title, place))
    }

    private fun time(ms: Long): String {
        val total = ms / 1000
        val (h, m, s) = Triple(total / 3600, total / 60 % 60, total % 60)
        return if (h > 0) "%d:%02d:%02d".format(h, m, s) else "%d:%02d".format(m, s)
    }

    // ── Up next ─────────────────────────────────────────────────────────

    /** Add to queue (last) or Play next (first). */
    fun enqueue(row: MainActivity.Row, first: Boolean) {
        val title = row.json.getJSONObject("clip").optString("title").ifBlank { row.toString() }
        if (!row.canPlay) return Core.say(text("cant_play_yet", title))
        queue.removeAll { it.id == row.id }
        if (first) queue.add(0, row) else queue.add(row)
        Core.say(if (first) text("plays_next", title) else text("added_to_queue", title))
        fetchAhead()
    }

    fun queued(): List<MainActivity.Row> = queue.toList()

    fun unqueue(row: MainActivity.Row) {
        queue.removeAll { it.id == row.id }
        Core.say(text("removed_from_queue", row.json.getJSONObject("clip").optString("title").ifBlank { row.toString() }))
        fetchAhead()
    }

    fun clearQueue() {
        if (queue.isEmpty()) return Core.say(text("queue_empty"))
        queue.clear()
        Core.say(text("queue_cleared"))
        fetchAhead()
    }

    /** A song picked in the Up next list plays from there, and leaves it. */
    fun playQueued(row: MainActivity.Row) {
        queue.removeAll { it.id == row.id }
        play(row, from, queued = true)
    }

    // ── Resume ──────────────────────────────────────────────────────────

    /** The last song played, from where it was. */
    fun resume() {
        val saved = resumeFile().getString(RESUME_ROW, null)?.let(::JSONObject) ?: return Core.say(text("nothing_to_resume"))
        val row = MainActivity.Row(saved)
        val seconds = resumeFile().getFloat(RESUME_SECONDS, 0f)
        resumeAt = row.id to (seconds * 1000).toLong()
        Core.say(text("resuming", row.json.optJSONObject("clip")?.optString("title")?.ifBlank { null } ?: row.toString(), time((seconds * 1000).toLong())))
        play(row, null)
    }

    /** Where the song is, for Resume; written only when it has moved, as the desktop does. */
    private fun keepForResume(player: ExoPlayer) {
        if (playingRow == null) return
        val seconds = player.currentPosition / 1000
        val length = player.duration / 1000
        val at = if (length > 0 && length - seconds < START_OVER_WITHIN_S) 0L else seconds
        if (at == keptAt) return
        keptAt = at
        resumeFile().edit().putFloat(RESUME_SECONDS, at.toFloat()).apply()
    }

    /** Resume's own file, apart from the settings: it's written while songs play. */
    private fun resumeFile() = app.getSharedPreferences("tinpan_resume", Context.MODE_PRIVATE)

    private var keptAt = -1L

    /** A sign-out forgets the song too: it was that account's. */
    private fun forgetResume() = resumeFile().edit().clear().apply()

    // ── Lyrics as they're sung ──────────────────────────────────────────

    fun toggleLiveLyrics() {
        val on = !settings().getBoolean(LIVE_LYRICS, false)
        settings().edit().putBoolean(LIVE_LYRICS, on).apply()
        Core.say(text(if (on) "lyrics_on" else "lyrics_off"))
        lines = null
        playingRow?.takeIf { on }?.let {
            sayNoLines = true
            askForLines(it)
        }
    }

    fun toggleAllLines() {
        val on = !settings().getBoolean(ALL_LINES, false)
        settings().edit().putBoolean(ALL_LINES, on).apply()
        Core.say(text(if (on) "all_lines_on" else "all_lines_off"))
        // The playing song's lines are read again, with or without the others.
        playingRow?.takeIf { settings().getBoolean(LIVE_LYRICS, false) }?.let(::askForLines)
    }

    private fun askForLines(row: MainActivity.Row) {
        Core.send(JSONObject().put("op", "timed_lyrics").put("clip", row.json.getJSONObject("clip")).put("all_lines", settings().getBoolean(ALL_LINES, false)))
    }

    /** Every tenth of a second while playing: the line being sung, said once it starts; and now and then, where the song is. */
    private val tick: Runnable = object : Runnable {
        override fun run() {
            val player = exo ?: return
            if (playing == null) return
            if (player.isPlaying) {
                val reading = lines
                reading?.let { all ->
                    val at = player.currentPosition / 1000.0 + LYRICS_LEAD_S
                    val index = all.indexOfLast { it.first <= at }
                    if (index != lineSaid) {
                        lineSaid = index
                        all.getOrNull(index)?.second?.takeIf { it.isNotBlank() }?.let(Core::sayNow)
                    }
                }
                val now = System.currentTimeMillis()
                if (now - keptWhen >= KEEP_EVERY_MS) {
                    keptWhen = now
                    keepForResume(player)
                }
                // Often only while lines are read; otherwise once a second is plenty.
                main.postDelayed(this, if (reading == null) IDLE_TICK_MS else TICK_MS)
            } else {
                // Paused: kept where it is; the tick starts again with play.
                keepForResume(player)
            }
        }
    }

    /** Song files are kept for playing again; only the newest few stay. */
    private fun keepNewestFiles(current: File) {
        current.setLastModified(System.currentTimeMillis())
        Core.songDir(app).listFiles().orEmpty().sortedByDescending { it.lastModified() }.drop(SONG_FILES_KEPT).forEach { it.delete() }
    }

    private const val RESUME_ROW = "resume_row"
    private const val RESUME_SECONDS = "resume_seconds"
    private const val LIVE_LYRICS = "live_lyrics"
    private const val ALL_LINES = "all_lyric_lines"
    private const val AUTOPLAY = "autoplay"

    /**
     * The player with next and previous always there: it holds one song at a time, and which song comes
     * next is Tin Pan's to say, so those two go to Tin Pan's own code.
     */
    @OptIn(UnstableApi::class)
    private class PhonePlayer(player: Player) : ForwardingPlayer(player) {
        override fun getAvailableCommands(): Player.Commands = super.getAvailableCommands().buildUpon()
            .addAll(Player.COMMAND_SEEK_TO_NEXT, Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM, Player.COMMAND_SEEK_TO_PREVIOUS, Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM)
            .build()

        override fun isCommandAvailable(command: Int): Boolean = availableCommands.contains(command)

        override fun seekToNext() = next(atEnd = false)

        override fun seekToNextMediaItem() = next(atEnd = false)

        override fun seekToPrevious() = previous()

        override fun seekToPreviousMediaItem() = previous()

        override fun stop() = Playback.stop(said = true)
    }
}
