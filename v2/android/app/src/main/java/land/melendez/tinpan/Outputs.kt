package land.melendez.tinpan

import android.app.Activity
import android.app.AlertDialog
import android.app.Application
import android.content.Context
import android.media.AudioDeviceInfo
import android.media.AudioManager

/**
 * The desktop's main audio output and a second one to switch to and back, say a speaker to show someone a song
 * while the screen reader stays on the headphones. Both are kept by name, with the desktop's values: "" is the
 * phone's default, and the second output "" is none, "*" the default. Tin Pan always starts on the main one. An
 * output that isn't connected leaves songs on the phone's default, and choosing or switching to one says so.
 */
object Outputs {
    private const val MAIN = "output_device"
    private const val SECOND = "second_output_device"
    private const val DEFAULT_AS_SECOND = "*"

    private lateinit var app: Application
    private var onSecond = false

    fun start(app: Application) {
        this.app = app
        Playback.preferOutput(device(main()))
    }

    private fun prefs() = app.getSharedPreferences("tinpan_settings", Context.MODE_PRIVATE)

    private fun text(id: String, value: String = "") = Core.text(id).replace("{0}", value)

    private fun main(): String = prefs().getString(MAIN, "") ?: ""

    /** The second output ("" the default), or null when none is chosen. */
    private fun second(): String? = when (val kept = prefs().getString(SECOND, "") ?: "") {
        "" -> null
        DEFAULT_AS_SECOND -> ""
        else -> kept
    }

    /** The output as said: its name, or the phone's default. */
    private fun spoken(name: String) = name.ifEmpty { text("default_output") }

    /** The outputs a song can play on now, by name; calls and the earpiece aren't among them. */
    private fun connected(): List<Pair<String, AudioDeviceInfo>> {
        val audio = app.getSystemService(AudioManager::class.java) ?: return emptyList()
        return audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
            .filter { it.isSink && it.type !in NOT_FOR_SONGS }
            .map { nameOf(it) to it }
            .distinctBy { it.first }
    }

    private fun nameOf(device: AudioDeviceInfo): String = when (device.type) {
        AudioDeviceInfo.TYPE_BUILTIN_SPEAKER -> text("phone_speaker")
        AudioDeviceInfo.TYPE_WIRED_HEADSET, AudioDeviceInfo.TYPE_WIRED_HEADPHONES -> text("headphones")
        else -> device.productName?.toString()?.trim().orEmpty().ifEmpty { text("headphones") }
    }

    private val NOT_FOR_SONGS = setOf(
        AudioDeviceInfo.TYPE_BUILTIN_EARPIECE,
        AudioDeviceInfo.TYPE_TELEPHONY,
        AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
        AudioDeviceInfo.TYPE_BUS,
        AudioDeviceInfo.TYPE_IP,
    )

    /** The connected outputs' names, for Settings' choices. */
    fun names(): List<String> = connected().map { it.first }

    /** Settings chose the outputs: songs go to the main one, as when Tin Pan starts. */
    fun chosenInSettings() {
        onSecond = false
        use(main())
    }

    private fun device(name: String): AudioDeviceInfo? = if (name.isEmpty()) null else connected().firstOrNull { it.first == name }?.second

    /** Plays on `name`; says when it isn't connected and the phone's default plays instead. */
    private fun use(name: String) {
        val device = device(name)
        if (name.isNotEmpty() && device == null) Core.say(text("output_fell_back", name), "error")
        Playback.preferOutput(device)
    }

    /**
     * The choices: optionally none, then the default, then every connected output, then the chosen one when it
     * isn't connected now; the chosen one says so.
     */
    private fun pick(activity: Activity, title: String, withNone: Boolean, current: String?, chosen: (String?) -> Unit) {
        val connected = connected().map { it.first }
        val names = ArrayList<String?>()
        if (withNone) names.add(null)
        names.add("")
        names.addAll(connected)
        if (!current.isNullOrEmpty() && current !in connected) names.add(current)
        val lines = names.map { name ->
            var line = name?.let(::spoken) ?: text("none")
            if (name == current) line += ", ${text("chosen")}"
            if (!name.isNullOrEmpty() && name !in connected) line += ", ${text("not_connected")}"
            line
        }
        AlertDialog.Builder(activity)
            .setTitle(title)
            .setItems(lines.toTypedArray()) { _, i -> chosen(names[i]) }
            .setNegativeButton(Core.text("cancel"), null)
            .show()
    }

    /** Playback, Audio output. */
    fun chooseMain(activity: Activity) = pick(activity, text("output_title"), withNone = false, current = main()) { picked ->
        val name = picked.orEmpty()
        prefs().edit().putString(MAIN, name).apply()
        // The main output is where songs go now, as when switching back to it.
        onSecond = false
        use(name)
        Core.say(text("playing_on", spoken(name)))
    }

    /** Playback, Second audio output: the one Switch to the other output goes to and back; or none. */
    fun chooseSecond(activity: Activity) = pick(activity, text("second_output_title"), withNone = true, current = second()) { name ->
        prefs().edit().putString(SECOND, when (name) {
            null -> ""
            "" -> DEFAULT_AS_SECOND
            else -> name
        }).apply()
        if (onSecond) {
            if (name == null) onSecond = false
            use(name ?: main())
        }
        Core.say(if (name == null) text("no_second_output") else text("second_output_is", spoken(name)))
    }

    /** Playback, Switch to the other output: between the main and second output, even while a song plays. */
    fun toggle() {
        val second = second() ?: return Core.say(text("second_output_first"))
        onSecond = !onSecond
        val target = if (onSecond) second else main()
        use(target)
        Core.say(text("playing_on", spoken(target)))
    }
}
