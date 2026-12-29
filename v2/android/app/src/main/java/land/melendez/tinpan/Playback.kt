package land.melendez.tinpan

import android.app.Application
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.ForwardingSimpleBasePlayer
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import java.io.File
import kotlin.math.roundToInt
import org.json.JSONArray
import org.json.JSONObject

/**
 * What's playing. It lives as long as the app, not the main page, so songs go on one after another with
 * the app in the background or the screen off. PlaybackService shows it to the phone, which gives the
 * lock screen's controls and a headset's buttons.
 *
 * As on the desktop: songs queued in Up next play after the current one, before the list it came from
 * carries on; the song and where it was are kept for Resume; the song's timed lyrics can be read
 * line by line as they're sung; and songs can play slower or faster, or stop by themselves after a while.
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
    /** This many songs in a row that won't play, and playing stops. */
    private const val FAILURES_IN_A_ROW = 3
    /**
     * Pages of a list read to find its next song, as on the desktop. A song that has left the list would otherwise
     * have all of it read.
     */
    private const val PAGES_FOR_NEXT = 3
    /** The sleep timer's song gets quieter over its last seconds, in steps this long. */
    private const val SLEEP_FADE_MS = 10_000L
    private const val SLEEP_FADE_STEP_MS = 250L
    /** The phone slept past the sleep timer's end by more than this, so nothing was playing then. */
    private const val SLEPT_THROUGH_MS = 5_000L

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
            stateChanged?.invoke()
        }
    /** The main page's song list, shown again when the playing song changes: it can say "playing" after it. */
    var playingChanged: (() -> Unit)? = null
    /** The main page's line about the song, and its Play or Pause button: another song, or it paused or went on. */
    var stateChanged: (() -> Unit)? = null
    private var playingRow: MainActivity.Row? = null
    private var playingFile: File? = null
    private var from: MainActivity.Screen? = null
    /** The last song played from that list: after Up next's songs, the list goes on from it. */
    private var fromAt: String? = null
    /** Pages of the list that came while looking for its next song. */
    private var pagesForNext = 0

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
            // A song moved to the trash or deleted (`gone`) stops if it's the one playing, isn't waited for, and leaves
            // Up next. One restored from the trash only leaves the trash's list.
            "removed" -> if (event.optBoolean("gone")) {
                val ids = event.getJSONArray("ids").let { all -> (0 until all.length()).map(all::getString) }
                queue.removeAll { it.id in ids }
                if (wanted?.id in ids) wanted = null
                if (playing in ids) stop()
            }
            // The rows kept here, which may be in no list on screen any more, change with their song.
            "row" -> {
                (queue + listOfNotNull(playingRow, wanted)).filter { it.id == event.optString("id") }.forEach { it.redraw(event.getJSONObject("change")) }
                // It may have a new title.
                if (playing == event.optString("id")) stateChanged?.invoke()
            }
            "autoplay" -> picked(event.optJSONArray("rows") ?: JSONArray())
            // The main page says why, and gives the song up. With that page gone (swiped away while a song plays on), it's
            // given up here, or the end of this song would go on waiting for it.
            "song_failed" -> if (playingChanged == null) gaveUpOn(event.optString("id"))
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

    /** A player as Tin Pan's songs need it: other sound and calls take turns with it, and it plays on the output chosen. */
    @OptIn(UnstableApi::class)
    fun newPlayer(): ExoPlayer = ExoPlayer.Builder(app)
        .setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(), true)
        // Unplugging the headphones pauses.
        .setHandleAudioBecomingNoisy(true)
        // Keeps the phone awake enough to play with its screen off.
        .setWakeMode(C.WAKE_MODE_LOCAL)
        .setSeekBackIncrementMs(SEEK_MS)
        .setSeekForwardIncrementMs(SEEK_MS)
        .build().also { it.setPreferredAudioDevice(output) }

    private fun player(): ExoPlayer = exo ?: newPlayer().also { made ->
        made.addListener(object : Player.Listener {
            override fun onPlaybackStateChanged(state: Int) {
                // Unless a song chosen meanwhile is on its way: that one is next.
                if (state == Player.STATE_ENDED && wanted == null) next(atEnd = true)
            }

            // However it went on (here, the lock screen, a headset), the lyrics and Resume follow it again.
            override fun onIsPlayingChanged(isPlaying: Boolean) {
                if (isPlaying) {
                    failures = 0
                    main.removeCallbacks(tick)
                    main.post(tick)
                    // Its wait stands still while the phone sleeps, as it can with the song paused.
                    sleepTick.run()
                }
            }

            // Everything `isGoing` goes by.
            override fun onEvents(player: Player, events: Player.Events) {
                if (events.containsAny(Player.EVENT_IS_PLAYING_CHANGED, Player.EVENT_PLAY_WHEN_READY_CHANGED, Player.EVENT_PLAYBACK_STATE_CHANGED, Player.EVENT_PLAYBACK_SUPPRESSION_REASON_CHANGED)) stateChanged?.invoke()
            }

            override fun onPlayerError(error: PlaybackException) = didntPlay(error)
        })
        exo = made
    }

    /** Songs in a row whose files didn't play. */
    private var failures = 0

    /**
     * The song's file won't play: it isn't kept to fail again, that's said, and the next song plays, as at a song's
     * end. After a few in a row nothing more is tried, rather than fetching a whole list that won't play.
     */
    private fun didntPlay(error: PlaybackException) {
        Core.log("Playing didn't work: ${error.errorCodeName}")
        playingFile?.delete()
        failures += 1
        Core.say(Core.text("didnt_play"), "error")
        when {
            failures >= FAILURES_IN_A_ROW -> stop()
            wanted == null -> next(atEnd = true)
        }
    }

    /** Asks for a song's file; it plays when the file is in. */
    fun play(row: MainActivity.Row, from: MainActivity.Screen?, queued: Boolean = false) {
        // Resume's place goes with the song Resume asked for, and with no other.
        if (resumeAt?.first != row.id) resumeAt = null
        if (!row.canPlay) {
            resumeAt = null
            Core.say(Core.text("not_ready"))
            return
        }
        wanted = row
        wantedFrom = from
        wantedQueued = queued
        pagesForNext = 0
        Core.ask(JSONObject().put("op", "play").put("clip", row.json.getJSONObject("clip")))?.let { refused ->
            wanted = null
            resumeAt = null
            Core.say(refused, "error")
        }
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
        playingRow = row
        playing = id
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
            Core.log("The playback service didn't start", e)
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
        if (atEnd && sleepAtSongEnd) {
            sleepAtSongEnd = false
            stop()
            return Core.remember(text("sleep_stopped"))
        }
        queue.firstOrNull { it.canPlay }?.let { queued ->
            queue.remove(queued)
            play(queued, from, queued = true)
            return
        }
        val from = from
        if (from == null) return ended(atEnd, Core.text("end_of_list"))
        val next = afterInList()
        val was = playing
        when {
            next != null -> play(next, from)
            // Once the page is in, unless another song was chosen meanwhile.
            pagesForNext < PAGES_FOR_NEXT && from.more?.invoke {
                if (playing == was && wanted == null) {
                    pagesForNext++
                    next(atEnd)
                }
            } == true -> {}
            else -> ended(atEnd, from.end ?: Core.text("end_of_list"))
        }
    }

    /**
     * The list has no song after this one. When the song ended by itself and Settings allows it, songs Suno
     * picks keep playing, as on the desktop; otherwise the end is said, quietly when it came by itself.
     */
    private fun ended(atEnd: Boolean, said: String) {
        pagesForNext = 0
        val seed = playing
        if (atEnd && seed != null && !waitingForPicks && settings().getBoolean(AUTOPLAY, false)) {
            endSaid = said
            // Refused (signed out): the end is said, and the next end asks again.
            waitingForPicks = Core.ask(JSONObject().put("op", "autoplay").put("seed", seed)) == null
            if (waitingForPicks) return
        }
        // Next pressed while Suno's picks were on their way: they aren't wanted any more.
        waitingForPicks = false
        if (atEnd) nothingPlays()
        Core.say(said, if (atEnd) "quiet" else "")
    }

    /** Suno's picks came: queued and started, or the end said when there are none. */
    private fun picked(rows: JSONArray) {
        if (!waitingForPicks) return
        waitingForPicks = false
        // Something else started meanwhile: the picks aren't wanted any more.
        if (wanted != null || exo?.isPlaying == true) return
        if (rows.length() == 0) {
            nothingPlays()
            return Core.say(endSaid, "quiet")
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
            Core.log("No click sound: $e")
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
            Core.log("The click didn't play: $e")
        }
    }

    /** The Listen for Credits page that's open. Until it closes nothing starts here, from a headset's button either. */
    private var rating: Any? = null

    /**
     * Listen for Credits is open: its songs play on a player of their own. What was playing, or about to, is paused
     * without a word, and a song on its way is called off.
     */
    fun ratingOpened(page: Any) {
        rating = page
        pauseAndCallOff()
    }

    /** What's playing pauses, and a song on its way won't start by itself. */
    private fun pauseAndCallOff() {
        wanted = null
        resumeAt = null
        waitingForPicks = false
        exo?.pause()
    }

    /** It closed. The next task's page may be open before the phone clears the last one away: then that one counts. */
    fun ratingClosed(page: Any) {
        if (rating === page) rating = null
    }

    /** Pauses or goes on, saying which. False when nothing is playing. */
    fun playOrPause(): Boolean {
        val player = exo
        if (playing == null || player == null) return false
        if (isGoing(player)) {
            player.pause()
            Core.say(Core.text("paused"))
        } else {
            startService()
            if (wanted == null) {
                // At its end with nothing after it on the way (the list's next page didn't load): from the start again.
                if (player.playbackState == Player.STATE_ENDED) player.seekTo(0)
                // Its file didn't play, and was deleted: it's fetched again, and said when it starts.
                if (player.playerError != null) {
                    playingRow?.let { play(it, from, queued = it.id != fromAt) }
                    return true
                }
            }
            player.play()
            Core.say(Core.text("playing"))
        }
        return true
    }

    fun stop(said: Boolean = false) {
        wanted = null
        waitingForPicks = false
        resumeAt = null
        from = null
        fromAt = null
        // The song the sleep timer waited for has no end now.
        sleepAtSongEnd = false
        nothingPlays()
        if (said) Core.say(Core.text("stopped"))
    }

    /** Nothing plays any more. The phone's own controls are emptied too, so they can't start again a song that's over here. */
    private fun nothingPlays() {
        playing = null
        playingRow = null
        playingFile = null
        lines = null
        failures = 0
        main.removeCallbacks(tick)
        exo?.stop()
        exo?.clearMediaItems()
    }

    /** The song playing or paused, by its title, and whether it's playing now; null for none. */
    fun state(): Pair<String, Boolean>? {
        val row = playingRow?.takeIf { playing != null } ?: return null
        return titleOf(row) to (exo?.let(::isGoing) == true)
    }

    /** Whether it's playing. A moment's wait for the song's next part, as after a jump, isn't a pause. */
    private fun isGoing(player: Player) = player.isPlaying ||
        player.playWhenReady && player.playbackState == Player.STATE_BUFFERING && player.playbackSuppressionReason == Player.PLAYBACK_SUPPRESSION_REASON_NONE

    private fun titleOf(row: MainActivity.Row) = row.json.optJSONObject("clip")?.optString("title")?.ifBlank { null } ?: row.toString()

    /** What's playing: the song and where it is, as the desktop's F3 says it. */
    fun nowPlaying() {
        val player = exo
        val state = state()
        if (player == null || state == null) return Core.say(Core.text("nothing_playing"))
        val (title, isPlaying) = state
        val at = time(player.currentPosition)
        val place = if (player.duration > 0) text("of", at, time(player.duration)) else at
        val placeAndSpeed = if (speed == NORMAL_SPEED) place else text("at_speed", place, speed.toString())
        Core.say(text(if (isPlaying) "playing_at" else "paused_at", title, placeAndSpeed))
    }

    // ── Speed and the sleep timer ───────────────────────────────────────

    private const val NORMAL_SPEED = 100

    /** How fast songs play, in percent, with their pitch kept. It lasts until Tin Pan closes, as on the desktop. */
    private val speed: Int get() = exo?.let { (it.playbackParameters.speed * 100).roundToInt() } ?: NORMAL_SPEED

    fun askForSpeeds(): JSONObject = JSONObject().put("op", "speeds").put("now", speed)

    fun playAt(percent: Int, said: String) {
        player().setPlaybackSpeed(percent / 100f)
        Core.say(said)
    }

    /** When the sleep timer pauses the song, by the phone's own clock, which nobody sets; or it waits for the song's end. */
    private var sleepAt: Long? = null
    private var sleepAtSongEnd = false

    fun askForSleepTimes(): JSONObject = JSONObject().put("op", "sleep_times").put("song_end", sleepAtSongEnd).apply {
        sleepAt?.let { it - SystemClock.elapsedRealtime() }?.takeIf { it > 0 }?.let { put("left", (it + 999) / 1000) }
    }

    /** The sleep timer: in this many seconds, at the end of the song playing, or neither for off. */
    fun sleep(seconds: Long, atSongEnd: Boolean, said: String) {
        exo?.volume = 1f
        sleepAtSongEnd = atSongEnd
        sleepAt = if (seconds > 0) SystemClock.elapsedRealtime() + seconds * 1000 else null
        sleepTick.run()
        Core.say(said)
    }

    /**
     * The song gets quieter over the sleep timer's last seconds, then pauses. Nothing is said, so as not to wake anyone;
     * the messages have it.
     */
    private val sleepTick: Runnable = object : Runnable {
        override fun run() {
            main.removeCallbacks(this)
            val left = (sleepAt ?: return) - SystemClock.elapsedRealtime()
            if (left > 0) {
                exo?.volume = (left.toFloat() / SLEEP_FADE_MS).coerceAtMost(1f)
                main.postDelayed(this, if (left > SLEEP_FADE_MS) left - SLEEP_FADE_MS else SLEEP_FADE_STEP_MS)
                return
            }
            sleepAt = null
            // A phone call may have silenced it for now: it would go on by itself afterwards.
            val playing = exo?.let { it.playWhenReady && it.playbackState in listOf(Player.STATE_BUFFERING, Player.STATE_READY) } == true
            if ((wanted != null || waitingForPicks || playing) && left > -SLEPT_THROUGH_MS) {
                pauseAndCallOff()
                Core.remember(text("sleep_paused"))
            }
            exo?.volume = 1f
        }
    }

    private fun time(ms: Long): String {
        val total = ms / 1000
        val (h, m, s) = Triple(total / 3600, total / 60 % 60, total % 60)
        return if (h > 0) "%d:%02d:%02d".format(h, m, s) else "%d:%02d".format(m, s)
    }

    // ── Up next ─────────────────────────────────────────────────────────

    /** Add to queue (last) or Play next (first). */
    fun enqueue(row: MainActivity.Row, first: Boolean) {
        val title = titleOf(row)
        if (!row.canPlay) return Core.say(text("cant_play_yet", title))
        queue.removeAll { it.id == row.id }
        if (first) queue.add(0, row) else queue.add(row)
        Core.say(if (first) text("plays_next", title) else text("added_to_queue", title))
        fetchAhead()
    }

    fun queued(): List<MainActivity.Row> = queue.toList()

    fun unqueue(row: MainActivity.Row) {
        queue.removeAll { it.id == row.id }
        Core.say(text("removed_from_queue", titleOf(row)))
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
        Core.say(text("resuming", titleOf(row), time((seconds * 1000).toLong())))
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

    /** Song files are kept for playing again; only the newest few stay. The folder for Listen for Credits isn't one. */
    private fun keepNewestFiles(current: File) {
        current.setLastModified(System.currentTimeMillis())
        Core.songDir(app).listFiles().orEmpty().filter { it.isFile }.sortedByDescending { it.lastModified() }.drop(SONG_FILES_KEPT).forEach { it.delete() }
    }

    private const val RESUME_ROW = "resume_row"
    private const val RESUME_SECONDS = "resume_seconds"
    private const val LIVE_LYRICS = "live_lyrics"
    private const val ALL_LINES = "all_lyric_lines"
    private const val AUTOPLAY = "autoplay"

    /**
     * The player with next and previous always there: it holds one song at a time, and which song comes
     * next is Tin Pan's to say, so those two go to Tin Pan's own code. The notification is told of them too, which
     * it isn't by a player that only passes on what the song player says it can do.
     */
    @OptIn(UnstableApi::class)
    private class PhonePlayer(player: Player) : ForwardingSimpleBasePlayer(player) {
        override fun getState(): State {
            val state = super.getState()
            val commands = state.availableCommands.buildUpon()
                .addAll(Player.COMMAND_SEEK_TO_NEXT, Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM, Player.COMMAND_SEEK_TO_PREVIOUS, Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM)
                .build()
            return state.buildUpon().setAvailableCommands(commands).build()
        }

        override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> =
            if (playWhenReady && rating != null) Futures.immediateVoidFuture() else super.handleSetPlayWhenReady(playWhenReady)

        override fun handleSeek(mediaItemIndex: Int, positionMs: Long, seekCommand: Int): ListenableFuture<*> {
            if (rating != null) return Futures.immediateVoidFuture()
            when (seekCommand) {
                Player.COMMAND_SEEK_TO_NEXT, Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM -> next(atEnd = false)
                Player.COMMAND_SEEK_TO_PREVIOUS, Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM -> previous()
                else -> return super.handleSeek(mediaItemIndex, positionMs, seekCommand)
            }
            return Futures.immediateVoidFuture()
        }

        override fun handleStop(): ListenableFuture<*> {
            Playback.stop(said = true)
            return Futures.immediateVoidFuture()
        }
    }
}
