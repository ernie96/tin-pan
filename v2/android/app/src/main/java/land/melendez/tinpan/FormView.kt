package land.melendez.tinpan

import android.app.Activity
import android.app.AlertDialog
import android.graphics.Typeface
import android.os.Build
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.util.TypedValue
import android.view.View
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Spinner
import android.widget.TextView
import org.json.JSONObject

/** A form's heading, on screen (a list row's size, in bold) and to a screen reader. */
fun TextView.asHeading(pad: Int) {
    val look = TypedValue().also { context.theme.resolveAttribute(android.R.attr.textAppearanceListItem, it, true) }
    setTextAppearance(look.resourceId)
    setTypeface(typeface, Typeface.BOLD)
    setPadding(0, pad * 3 / 2, 0, pad / 2)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) isAccessibilityHeading = true
}

/**
 * A form Tin Pan's own code describes (Create a song, Cover, Settings...): headings, fields and buttons, in its
 * order. A button sends its request with every field's value. A `stay` button (Style boost, Write lyrics...)
 * leaves the form as it is: what comes back fills its boxes (`fill`) or offers lines to pick from (`choose`).
 * It shows on a page of its own (FormActivity) or as a tab of the main page; the host says what it says and
 * decides what happens once a request is taken.
 */
class FormView(private val activity: Activity, form: JSONObject, private val host: Host) {
    interface Host {
        /** Says a line at a speech level: "quiet" news, an "error", or asked for (""). */
        fun say(text: String, level: String = "")

        /** Whether the form is what's on screen now, so a list to choose from can open over it. */
        val showing: Boolean

        /** Whether the form says the lines Tin Pan's network thread reports, or its host does already. */
        val speaksEvents: Boolean

        /** The form's own request is about to go (true), or came back refused (false). */
        fun sending(going: Boolean) {}

        /** The form's own request was taken. */
        fun sent()

        /** A file to choose, of `mime`, kept in the app's own `folder`: `done` gets its name there. */
        fun pick(mime: String, folder: String, done: (String) -> Unit)

        /** A file chosen here is still being copied, so the form doesn't have its name yet. */
        val copying: Boolean
    }

    val title: String = form.optString("title")

    /** Each field's value as it is now, by the field's id. */
    private val values = LinkedHashMap<String, () -> Any>()
    /** The tick boxes and the text boxes, by id. */
    private val boxes = HashMap<String, CheckBox>()
    private val editors = HashMap<String, EditText>()
    private val pad = (16 * activity.resources.displayMetrics.density).toInt()
    private val fields = LinearLayout(activity).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(pad, 0, pad, pad)
    }
    val view: View = ScrollView(activity).apply { addView(fields) }

    /** A `choose` that came while the form wasn't on screen, for when it is again. */
    private var chooseLater: JSONObject? = null
    private var dialog: AlertDialog? = null
    /** When the form's own request last went: a second press straight after (a double tap) isn't sent again. */
    private var sentAt = 0L

    /** This form's number, which its requests carry; what they asked for comes back here, to fill in or pick from. */
    private val number = Core.openForm { event ->
        if (event.optString("event") == "fill") fill(event) else if (host.showing) choose(event) else chooseLater = event
    }

    /** What Tin Pan's network thread reports. */
    private val heard: (JSONObject) -> Unit = { event ->
        when (event.optString("event")) {
            "failed" -> if (host.speaksEvents) host.say(event.optString("error"), "error")
            "sign_in_failed", "song_failed" -> if (host.speaksEvents) host.say(event.optString("error"), "error")
            // Playing is said by the page under the form, which knows what it asked to play.
            "song" -> {}
            // Anything else with a line (songs started, a like, a link copied) is said while the form is on screen.
            else -> if (host.speaksEvents && host.showing) host.say(event.optString("said"), event.optString("level"))
        }
    }

    init {
        // What the form does, read before its fields.
        form.optString("intro").takeIf { it.isNotEmpty() }?.let { intro ->
            fields.addView(TextView(activity).apply {
                text = intro
                setPadding(0, 0, 0, pad / 2)
            })
        }
        val described = form.getJSONArray("fields")
        for (i in 0 until described.length()) add(described.getJSONObject(i))
        Core.listen(heard)
    }

    /** A button of the host's own after the form's (Close tab). */
    fun addButton(label: String, action: () -> Unit) {
        fields.addView(Button(activity).apply {
            text = label
            setOnClickListener { action() }
        })
    }

    /** The form is on screen again: a list that came meanwhile opens. */
    fun shown() {
        chooseLater?.let(::choose)
        chooseLater = null
    }

    /** The form is gone for good. */
    fun close() {
        Core.unlisten(heard)
        // Answers still on their way come to nothing here, and don't go to another form.
        Core.closeForm(number)
        dialog?.dismiss()
        dialog = null
    }

    /** The form's own button (Create, Save), in the phone's accent color; the others only change what's in the form. */
    private fun mainButton() = Button(activity, null, 0, android.R.style.Widget_DeviceDefault_Button_Colored)

    private fun add(field: JSONObject) {
        val label = field.optString("label")
        val id = field.optString("id")
        when (val kind = field.optString("kind")) {
            "heading" -> fields.addView(TextView(activity).apply {
                text = label
                asHeading(pad)
            })
            // A line about what follows (what sunscreen is).
            "note" -> fields.addView(TextView(activity).apply {
                text = label
                setPadding(0, 0, 0, pad / 2)
            })
            "button" -> fields.addView((if (field.has("pick") || field.optBoolean("stay")) Button(activity) else mainButton()).apply {
                text = label
                setOnClickListener {
                    // A file chosen on the phone goes in one of the form's boxes, by its name (a reference song).
                    val pick = field.optJSONObject("pick")
                    if (pick != null) {
                        val into = pick.optString("field")
                        host.pick(pick.optString("mime", "*/*"), pick.optString("folder")) { name ->
                            editors[into]?.setText(name)
                            // Said with the song's name, as on the desktop.
                            host.say(pick.optString("said").replace("{0}", name.substringBeforeLast('.')).ifEmpty { name })
                        }
                        return@setOnClickListener
                    }
                    val request = field.getJSONObject("request")
                    if (field.optBoolean("stay")) perform(field, request) else send(request)
                }
            })
            "check" -> {
                val box = CheckBox(activity).apply {
                    text = label
                    isChecked = field.optBoolean("value")
                }
                field.optJSONObject("ask")?.let { asksFirst(box, it) }
                fields.addView(box)
                boxes[id] = box
                values[id] = { box.isChecked }
            }
            "choice" -> {
                val choices = field.getJSONArray("choices").let { all -> (0 until all.length()).map(all::getString) }
                val spinner = Spinner(activity).apply {
                    this.id = View.generateViewId()
                    adapter = ArrayAdapter(activity, android.R.layout.simple_spinner_dropdown_item, choices)
                    prompt = label
                    if (choices.isNotEmpty()) setSelection(field.optInt("value").coerceIn(0, choices.size - 1))
                }
                fields.addView(labelOf(label, spinner))
                fields.addView(spinner)
                values[id] = { spinner.selectedItemPosition }
            }
            else -> {
                val edit = EditText(activity).apply {
                    this.id = View.generateViewId()
                    when (kind) {
                        "lines" -> {
                            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
                            minLines = 3
                        }
                        // `signed` where it can be below zero (a loudness in LUFS).
                        "number" -> inputType = InputType.TYPE_CLASS_NUMBER or (if (field.optBoolean("signed")) InputType.TYPE_NUMBER_FLAG_SIGNED else 0)
                        "key" -> takesKey(this)
                        else -> setSingleLine()
                    }
                    setText(field.optString("value"))
                    // Filled by Tin Pan, not typed (a lyrics mashup): it can still be read and selected.
                    if (field.optBoolean("read_only")) {
                        keyListener = null
                        setTextIsSelectable(true)
                    }
                }
                // A number typed where Suno can choose it instead means Suno isn't to choose, as on the desktop.
                boxes["suno_$id"]?.let { sunoChooses ->
                    edit.addTextChangedListener(object : TextWatcher {
                        override fun beforeTextChanged(text: CharSequence?, start: Int, count: Int, after: Int) {}
                        override fun onTextChanged(text: CharSequence?, start: Int, before: Int, count: Int) {}
                        override fun afterTextChanged(text: Editable?) {
                            sunoChooses.isChecked = false
                        }
                    })
                }
                fields.addView(labelOf(label, edit))
                fields.addView(edit)
                editors[id] = edit
                values[id] = { edit.text.toString() }
            }
        }
    }

    /**
     * A box that's asked about before it changes to `to` (taking the AI generated tag off, spending credits): it goes
     * back to what it was until the answer is yes. Changed the other way, nothing is asked.
     */
    private fun asksFirst(box: CheckBox, ask: JSONObject) {
        val to = ask.optBoolean("to")
        box.setOnClickListener {
            if (box.isChecked != to) return@setOnClickListener
            box.isChecked = !to
            show(AlertDialog.Builder(activity)
                .setTitle(ask.optString("title"))
                .setMessage(ask.optString("text"))
                .setPositiveButton(ask.optString("ok")) { _, _ -> box.isChecked = to }
                .setNegativeButton(Core.text("cancel"), null))
        }
    }

    /** A box for an API key: shown as it's pasted, but neither corrected nor learned by the keyboard, nor saved by autofill or with the page. */
    private fun takesKey(edit: EditText) {
        edit.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        edit.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        edit.isSaveEnabled = false
    }

    /** A field's name above it, which a screen reader says with the field. */
    private fun labelOf(label: String, field: View) = TextView(activity).apply {
        text = label
        labelFor = field.id
    }

    private fun filled(request: JSONObject): JSONObject {
        val all = JSONObject()
        for ((id, value) in values) all.put(id, value())
        return JSONObject(request.toString()).put("values", all).put("form", number)
    }

    /** The form's own request; the host decides what follows once it's taken. */
    private fun send(request: JSONObject) {
        // The buttons can still be pressed while a page closes, and a tab stays: a double tap sends it once.
        val now = android.os.SystemClock.elapsedRealtime()
        if (activity.isFinishing || now - sentAt < DOUBLE_TAP_MS) return
        // Sent now, it would go without the file.
        if (host.copying) {
            host.say(Core.text("still_copying"), "error")
            return
        }
        sentAt = now
        host.sending(true)
        val refused = Core.ask(filled(request))
        if (refused == null) {
            host.sent()
        } else {
            // Refused: it can be sent again at once, once it's put right.
            sentAt = 0L
            host.sending(false)
            host.say(refused, "error")
        }
    }

    /**
     * A request that leaves the form as it is: after the line it needs has been typed (`ask`), or after a yes
     * (`confirm`), when it says so. A line picked from a `choose` that holds a `fill` fills the form instead.
     */
    private fun perform(wanted: JSONObject, request: JSONObject?) {
        wanted.optJSONObject("fill")?.let {
            fill(it)
            return
        }
        if (request == null) return
        val ask = wanted.optJSONObject("ask")
        val confirm = wanted.optJSONObject("confirm")
        val go = { sent: JSONObject -> Core.ask(filled(sent))?.let { refused -> host.say(refused, "error") } }
        when {
            ask != null -> {
                val line = EditText(activity).apply {
                    hint = ask.optString("title")
                    if (ask.optString("kind") == "key") takesKey(this) else setSingleLine()
                    // Starting as one of the form's boxes (a new draft's name is the Title), or as a given text.
                    setText(ask.optString("from").takeIf { it.isNotEmpty() }?.let { editors[it]?.text?.toString()?.trim() } ?: ask.optString("value"))
                }
                show(AlertDialog.Builder(activity)
                    .setTitle(ask.optString("title"))
                    .setView(line)
                    .setPositiveButton(ask.optString("ok")) { _, _ -> go(JSONObject(request.toString()).put(ask.getString("field"), line.text.toString())) }
                    .setNegativeButton(Core.text("cancel"), null))
            }
            confirm != null -> show(AlertDialog.Builder(activity)
                .setMessage(confirm.optString("text"))
                .setPositiveButton(confirm.optString("ok")) { _, _ -> go(request) }
                .setNegativeButton(Core.text("cancel"), null))
            else -> go(request)
        }
    }

    /** One dialog over the form at a time: a new one takes the place of the last. */
    private fun show(builder: AlertDialog.Builder) {
        dialog?.dismiss()
        dialog = builder.show()
    }

    /** Boxes Tin Pan filled in: `fields` always, `if_empty` only where the box is empty. */
    private fun fill(event: JSONObject) {
        var filled = false
        event.optJSONObject("fields")?.let { fields ->
            for (id in fields.keys()) {
                editors[id]?.let {
                    it.setText(fields.optString(id))
                    filled = true
                }
                boxes[id]?.let {
                    it.isChecked = fields.optBoolean(id)
                    filled = true
                }
            }
        }
        event.optJSONObject("if_empty")?.let { fields ->
            for (id in fields.keys()) editors[id]?.takeIf { it.text.isBlank() }?.setText(fields.optString(id))
        }
        // Said only when it went in: a form without that box has nothing to say.
        if (filled) host.say(event.optString("said"))
    }

    private companion object {
        const val DOUBLE_TAP_MS = 1500L
    }

    /** Lines to pick one of: Style ideas, lyrics drafts and what to do with one. */
    private fun choose(event: JSONObject) {
        val choices = event.optJSONArray("choices") ?: return
        val picks = (0 until choices.length()).map(choices::getJSONObject)
        show(AlertDialog.Builder(activity)
            .setTitle(event.optString("title"))
            .setItems(picks.map { it.optString("label") }.toTypedArray()) { _, at -> picks[at].let { perform(it, it.optJSONObject("request")) } }
            .setNegativeButton(Core.text("cancel"), null))
    }
}
