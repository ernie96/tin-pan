package land.melendez.tinpan

import android.app.Activity
import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.os.Bundle
import android.view.Menu
import android.view.MenuItem
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.webkit.CookieManager
import android.webkit.WebStorage
import android.widget.AbsListView
import android.widget.ArrayAdapter
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.PopupMenu
import android.widget.TextView
import org.json.JSONObject

/**
 * Tin Pan's main page: the library, and the lists opened on top of it. What the lists hold, what can be
 * done with a row and what the menu offers all come from Tin Pan's own code (Core); this page shows them.
 */
class MainActivity : Activity() {
    /** A row as Tin Pan's own code describes it: its line, and for a song, the song and its actions. */
    class Row(var json: JSONObject) {
        val id: String get() = json.optString("id")
        val isSong: Boolean get() = json.has("clip")
        val canPlay: Boolean get() = json.optBoolean("can_play")
        /** The request that opens what the row stands for (a playlist's songs), when it isn't a song. */
        val open: JSONObject? get() = json.optJSONObject("open")
        /** A row to pick once: its list closes when it's picked. */
        val once: Boolean get() = json.optBoolean("once")
        val actions: List<JSONObject>
            get() = json.optJSONArray("actions")?.let { all -> (0 until all.length()).map(all::getJSONObject) }.orEmpty()

        override fun toString(): String = json.getString("text")
    }

    /** A list on screen. The library is the first; Back closes the others. */
    class Screen(val title: String, val request: JSONObject?, val end: String?) {
        val rows = ArrayList<Row>()

        /** The marked songs' ids, for acting on several at once (the menu's "marked songs" entries), as on the desktop. */
        val marked = LinkedHashSet<String>()

        /** The Up next list, made here from the player's queue rather than read from Suno. */
        var isQueue = false

        /** Fetches the list's next page when it has one, then runs what it's given. False when there's none. */
        var more: ((then: () -> Unit) -> Boolean)? = null
    }

    private val screens = ArrayList<Screen>()
    private val shown = ArrayList<Row>()
    private lateinit var adapter: ArrayAdapter<Row>
    private lateinit var status: TextView
    private lateinit var signInButton: Button
    private lateinit var list: ListView
    private lateinit var playback: View

    private var signedIn = false
    private var userName = ""
    private var loading = false
    /** Where the next page of the library starts; null when there's no more. */
    private var nextCursor: String? = null
    /** What to do once the library page asked for is in. */
    private var afterPage: (() -> Unit)? = null
    /** The request whose list hasn't come back yet; Refresh on that list sends it again. */
    private var opening: JSONObject? = null
    /** Whether this page is in front, and the line to say when it is again. */
    private var inFront = false
    private var saidMeanwhile: String? = null

    /** How the line of the event being handled is to be spoken: "quiet" news, "error", or asked for (""). */
    private var eventLevel = ""

    /** What Tin Pan's network thread reports. */
    private val heard: (JSONObject) -> Unit = { event ->
        // Only this event's lines take its level; a line said later on its own is asked for. An event heard while
        // handling another leaves that one's level as it was.
        val outer = eventLevel
        eventLevel = event.optString("level")
        try { hear(event) } finally { eventLevel = outer }
    }

    private fun hear(event: JSONObject) {
        when (event.optString("event")) {
            "signed_in" -> showSignedIn(event.optString("user_name"), event.optString("said"))
            // Cookies from the sign-in page that don't work yet leave that page open.
            "sign_in_failed" -> if (!event.optBoolean("fresh")) failed(event)
            "signed_out" -> showSignedOut(event.optString("said"))
            "library" -> showPage(event)
            "list" -> openList(event)
            "page" -> showTextPage(event)
            "captcha" -> startActivity(Intent(this, CaptchaActivity::class.java).putExtra(CaptchaActivity.CHECK, event.toString()))
            // Create and the forms made from a song open as tabs, which stay for more variations; others as a page.
            "form" -> {
                // What opened it isn't a list: Refresh mustn't send it again for a list that comes later.
                opening = null
                if (event.optBoolean("tab")) openTab(event) else startActivity(Intent(this, FormActivity::class.java).putExtra(FormActivity.FORM, event.toString()))
            }
            "listen_task" -> startActivity(Intent(this, ListenActivity::class.java).putExtra(ListenActivity.TASK, event.toString()))
            // A file Tin Pan wrote (an exported catalog): the phone's own save dialog says where it goes.
            "save_file" -> {
                saving = event
                val create = Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType(event.optString("mime")).putExtra(Intent.EXTRA_TITLE, event.optString("name"))
                try {
                    @Suppress("DEPRECATION")
                    startActivityForResult(create, SAVE_FILE)
                } catch (e: android.content.ActivityNotFoundException) {
                    saving = null
                    say(Core.text("went_wrong"), "error")
                }
            }
            "confirm" -> AlertDialog.Builder(this)
                .setMessage(event.optString("text"))
                // The app's own requests (opening a page in the browser) are done here; the rest go to Tin Pan.
                .setPositiveButton(event.optString("ok")) { _, _ -> event.getJSONObject("request").let { if (!playerAsked(it)) open(it) } }
                // A question whose No is remembered (an update not wanted) sends that too, not as a list to refresh.
                .setNegativeButton(event.optString("no").ifEmpty { Core.text("cancel") }) { _, _ -> event.optJSONObject("no_request")?.let(Core::send) }
                .apply { event.optString("title").takeIf { it.isNotEmpty() }?.let(::setTitle) }
                .show()
            "added" -> {
                // New songs go at the top of the library; one already there is brought up to date.
                screens.firstOrNull()?.let { library ->
                    val rows = event.getJSONArray("rows")
                    for (i in rows.length() - 1 downTo 0) {
                        val row = Row(rows.getJSONObject(i))
                        library.rows.removeAll { it.id == row.id }
                        library.rows.add(0, row)
                    }
                    if (screens.size == 1) show()
                }
                say(event.optString("said"))
            }
            "copy" -> {
                getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Tin Pan", event.optString("text")))
                say(event.optString("said"))
            }
            // Playback has started it by now; here it's said.
            "song" -> if (Playback.playing == event.optString("id")) say(event.optString("said"))
            "song_failed" -> if (Playback.gaveUpOn(event.optString("id"))) failed(event)
            "row" -> {
                val changed = event.getJSONObject("row")
                for (screen in screens) screen.rows.filter { it.isSong && it.id == changed.getString("id") }.forEach { it.json = changed }
                adapter.notifyDataSetChanged()
                say(event.optString("said"))
            }
            "removed" -> {
                val ids = event.getJSONArray("ids").let { all -> (0 until all.length()).map(all::getString) }
                for (screen in screens) {
                    screen.rows.removeAll { it.isSong && it.id in ids }
                    screen.marked.removeAll(ids.toSet())
                }
                show()
                say(event.optString("said"))
            }
            "say" -> if (inFront || !event.optBoolean("now_only")) say(event.optString("said"))
            // Core has kept them; what's said is whether the language waits for the next start.
            "settings_saved" -> {
                // The playing song's cue and the outputs may have changed.
                adapter.notifyDataSetChanged()
                Outputs.chosenInSettings()
                say(event.optString("said"))
            }
            // New Library filters (Core keeps them), or songs changed together: the library is read again.
            "filters_saved", "reload_library" -> {
                say(event.optString("said"))
                loading = false
                afterPage = null
                loadLibrary(more = false)
            }
            "failed" -> {
                // It may be the library that didn't load: it can be asked for again.
                loading = false
                afterPage = null
                failed(event)
            }
        }
    }

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        buildPage()
        Core.listen(heard)
        Playback.playingChanged = { adapter.notifyDataSetChanged() }
        // Now that what comes can be shown: the message about Tin Pan, and the quiet update check (once a run).
        Core.send(JSONObject().put("op", "startup_checks").put("check_updates", Core.checksUpdates()))
        val cookies = Secrets.load()
        if (cookies == null) showSignedOut(Core.text("not_signed_in")) else signIn(cookies)
    }

    /** A page waiting for this one to be in front (the message about Tin Pan, which comes by itself). */
    private var pageLater: JSONObject? = null

    /**
     * A page of text. One that says what to keep once it's been seen (the message's number) is shown only with
     * this page in front, and kept then, so it isn't lost while the app is away.
     */
    private fun showTextPage(event: JSONObject) {
        val keep = event.optJSONObject("keep_when_shown")
        if (keep != null && !inFront) {
            pageLater = event
            return
        }
        startActivity(Intent(this, TextActivity::class.java).putExtra(TextActivity.TITLE, event.optString("title")).putExtra(TextActivity.TEXT, event.optString("text")))
        keep?.let(Core::keep)
    }

    override fun onResume() {
        super.onResume()
        inFront = true
        pageLater?.let {
            pageLater = null
            showTextPage(it)
        }
        saidMeanwhile?.let { line -> status.post { status.text = line } }
        saidMeanwhile = null
        // Lines to pick from that came for the tab on screen while the app was away.
        current?.form?.shown()
    }

    override fun onPause() {
        inFront = false
        super.onPause()
    }

    override fun onDestroy() {
        Core.unlisten(heard)
        for (tab in tabs) tab.form.close()
        Playback.playingChanged = null
        // What's playing goes on without this page, but can't ask it for the library's next page any more.
        screens.firstOrNull()?.more = null
        super.onDestroy()
    }

    private fun buildPage() {
        val pad = (16 * resources.displayMetrics.density).toInt()
        // The line Tin Pan speaks through: a screen reader reads it whenever it changes.
        status = TextView(this).apply {
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
            setPadding(pad, pad / 2, pad, pad / 2)
        }
        signInButton = Button(this).apply {
            text = Core.text("sign_in")
            setOnClickListener { openSignIn() }
        }
        adapter = object : ArrayAdapter<Row>(this, android.R.layout.simple_list_item_1, shown) {
            override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
                val row = shown[position]
                return super.getView(position, convertView, parent).apply {
                    // The playing song, when Settings asks, and a marked song say so after themselves, as on the desktop.
                    var label = row.toString()
                    if (row.isSong && row.id == Playback.playing && Core.cueSays()) label += ", ${Core.text("playing_row")}"
                    if (row.isSong && screens.lastOrNull()?.marked?.contains(row.id) == true) label += ", ${Core.text("marked")}"
                    (this as? TextView)?.text = label
                    setOnClickListener { activate(row) }
                    setOnLongClickListener { showRowMenu(this, row); true }
                    accessibilityDelegate = RowActions(row)
                }
            }
        }
        list = ListView(this).apply {
            adapter = this@MainActivity.adapter
            setOnScrollListener(object : AbsListView.OnScrollListener {
                override fun onScrollStateChanged(view: AbsListView, state: Int) {}

                override fun onScroll(view: AbsListView, first: Int, visible: Int, total: Int) {
                    if (screens.size == 1 && total > 0 && first + visible >= total - LOAD_MORE_BEFORE_END) loadLibrary(more = true)
                }
            })
        }
        fun button(text: String, action: () -> Unit) = Button(this).apply {
            this.text = Core.text(text)
            setOnClickListener { action() }
        }
        fun row(vararg buttons: Button) = LinearLayout(this).apply {
            for (button in buttons) addView(button, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        }
        playback = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(row(button("previous") { Playback.previous() }, button("play_or_pause") { playOrPause() }, button("next") { Playback.next(atEnd = false) }))
            addView(row(button("back") { Playback.seekBy(-Playback.SEEK_MS) }, button("stop") { Playback.stop(said = true) }, button("forward") { Playback.seekBy(Playback.SEEK_MS) }))
        }
        // The list, or the tab chosen in the bar at the bottom, takes the space between the line said and the player.
        content = android.widget.FrameLayout(this).apply {
            addView(list, android.widget.FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        }
        tabBar = LinearLayout(this)
        tabScroller = android.widget.HorizontalScrollView(this).apply {
            addView(tabBar)
            visibility = View.GONE
        }
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            // Keeps the buttons at the bottom clear of the phone's own navigation bar.
            fitsSystemWindows = true
            addView(status)
            addView(signInButton)
            addView(content, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
            addView(playback)
            addView(tabScroller)
        })
        // The navigation menu is the button at the top left.
        actionBar?.apply {
            setDisplayHomeAsUpEnabled(true)
            setHomeAsUpIndicator(android.R.drawable.ic_menu_sort_by_size)
            setHomeActionContentDescription(Core.text("navigation"))
        }
    }

    // ── Tabs ────────────────────────────────────────────────────────────

    /**
     * A form that stays open as a tab (Create, Cover of a song...): its request goes and the form stays as it is,
     * so another variation can be sent, until the tab is closed. What's said goes in the line at the top.
     */
    private inner class Tab(described: JSONObject, val label: String) : FormView.Host {
        val form = FormView(this@MainActivity, described, this)
        val button: Button = tabButton(label, this)
        override val showing: Boolean get() = inFront && current === this
        override val speaksEvents = false
        // A line from a tab not on screen (lyrics written while you're in the list) says which tab it's from.
        override fun say(text: String, level: String) = this@MainActivity.say(if (current === this || text.isEmpty()) text else "$label: $text", level)
        override fun sent() {}
        // A file chosen from the tab's form (Create's MIDI melody), kept in the app's own folder.
        override fun pick(mime: String, folder: String, done: (String) -> Unit) = tabPicker.start(mime, folder, done)
    }

    private val tabPicker = FolderPick(this, PICK_INTO_FOLDER) { text, level -> say(text, level) }

    private val tabs = ArrayList<Tab>()
    /** The tab on screen; null for the list. */
    private var current: Tab? = null
    private lateinit var content: android.widget.FrameLayout
    private lateinit var tabBar: LinearLayout
    private lateinit var tabScroller: View
    /** The bar's first button: the list, named after the one showing. */
    private val listButton: Button by lazy { tabButton(Core.text("library"), null) }

    private fun openTab(described: JSONObject) {
        // Two tabs of the same name (two Create tabs) are told apart by a number.
        val title = described.optString("title")
        val same = tabs.count { it.form.title == title }
        val tab = Tab(described, if (same == 0) title else "$title ${same + 1}")
        tab.form.addButton(Core.text("close_tab")) { closeTab(tab) }
        tabs.add(tab)
        content.addView(tab.form.view, android.widget.FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        tabBar.addView(tab.button)
        showTab(tab)
        say(described.optString("said").ifEmpty { tab.label }, "")
    }

    private fun closeTab(tab: Tab) {
        val at = tabs.indexOf(tab)
        if (at < 0) return
        tab.form.close()
        tabs.removeAt(at)
        content.removeView(tab.form.view)
        tabBar.removeView(tab.button)
        if (current === tab) {
            // The tab before it, or the list.
            showTab(tabs.getOrNull(at - 1))
            say(current?.label ?: listButton.text.toString(), "")
        } else {
            showTabBar()
        }
    }

    /** Shows a tab, or the list for null, and marks it chosen in the bar. */
    private fun showTab(tab: Tab?) {
        current = tab
        list.visibility = if (tab == null && signedIn) View.VISIBLE else View.GONE
        for (each in tabs) each.form.view.visibility = if (each === tab && signedIn) View.VISIBLE else View.GONE
        if (inFront) tab?.form?.shown()
        title = tab?.form?.title ?: listTitle()
        showTabBar()
    }

    /**
     * The bar at the bottom: the list's button, then one for each tab, the one on screen chosen. Only the names and
     * the chosen one change here; the buttons stay, so a screen reader keeps its place on them. Only with tabs open.
     */
    private fun showTabBar() {
        tabScroller.visibility = if (tabs.isEmpty() || !signedIn) View.GONE else View.VISIBLE
        if (listButton.parent == null) tabBar.addView(listButton, 0)
        val listName = screens.lastOrNull()?.title ?: Core.text("library")
        if (listButton.text.toString() != listName) listButton.text = listName
        listButton.isSelected = current == null
        for (tab in tabs) tab.button.isSelected = current === tab
    }

    private fun tabButton(label: String, tab: Tab?) = Button(this).apply {
        text = label
        setOnClickListener {
            showTab(tab)
            say(tab?.label ?: text.toString(), "")
        }
        if (tab != null) {
            setOnLongClickListener { closeTab(tab); true }
            accessibilityDelegate = object : View.AccessibilityDelegate() {
                override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                    super.onInitializeAccessibilityNodeInfo(host, info)
                    info.addAction(AccessibilityNodeInfo.AccessibilityAction(R.id.action_close_tab, Core.text("close_tab")))
                }

                override fun performAccessibilityAction(host: View, action: Int, args: Bundle?): Boolean {
                    if (action != R.id.action_close_tab) return super.performAccessibilityAction(host, action, args)
                    closeTab(tab)
                    return true
                }
            }
        }
    }


    /**
     * Says one line: shown at the top, and read by the screen reader. A line that comes while another page
     * (the sign-in page, lyrics) is in front waits until this one is back, or the screen reader wouldn't read it.
     */
    private fun say(text: String, level: String = eventLevel) {
        if (text.isEmpty()) return
        // Kept for Repeat and the message history whatever the speech level, as on the desktop.
        Core.remember(text)
        if (!Core.spoken(level)) return
        if (!inFront) {
            if (!Core.formShowing) saidMeanwhile = text
            return
        }
        // Emptied first, so the same line twice (a chorus sung again) is read again.
        status.text = ""
        status.post { status.text = text }
    }

    // ── Signing in and out ──────────────────────────────────────────────

    /** Signs in with the saved cookies. When it's only the network that failed, they're kept, and Refresh tries again. */
    private fun signIn(cookies: String) {
        Core.send(JSONObject().put("op", "sign_in").put("cookies", cookies).put("device_id", Secrets.deviceId))
    }

    private fun showSignedIn(userName: String, said: String) {
        signedIn = true
        this.userName = userName
        screens.clear()
        screens.add(Screen(Core.text("library"), null, Core.text("end_of_library")).apply {
            more = { then ->
                when {
                    nextCursor == null -> false
                    // The page is on its way already (the list was scrolled to its end): it's waited for.
                    loading -> true.also { if (afterPage == null) afterPage = then }
                    else -> true.also { loadLibrary(more = true, then = then) }
                }
            }
        })
        signInButton.visibility = View.GONE
        // The list, with any tabs kept from before in the bar.
        showTab(null)
        playback.visibility = View.VISIBLE
        invalidateOptionsMenu()
        show()
        say(said)
        loadLibrary(more = false)
    }

    private fun showSignedOut(said: String) {
        signedIn = false
        // The tabs stay, hidden, with what's typed in them; they come back with the next sign-in.
        showTab(null)
        Playback.stop()
        screens.clear()
        nextCursor = null
        loading = false
        afterPage = null
        opening = null
        signInButton.visibility = View.VISIBLE
        list.visibility = View.GONE
        playback.visibility = View.GONE
        invalidateOptionsMenu()
        show()
        say(said)
    }

    private fun openSignIn() {
        startActivity(Intent(this, SignInActivity::class.java))
    }

    private fun signOut() {
        Secrets.forget()
        // The sign-in page's own copy of the sign-in goes too, so the next sign-in starts clean.
        CookieManager.getInstance().removeAllCookies(null)
        WebStorage.getInstance().deleteAllData()
        Core.send(JSONObject().put("op", "sign_out"))
    }

    /** Something didn't work: it's said, and when Suno has ended the sign-in, the app is signed out. */
    private fun failed(event: JSONObject) {
        val error = event.optString("error")
        if (event.optBoolean("sign_in_needed")) {
            Secrets.forget()
            showSignedOut(error)
        } else {
            say(error, "error")
        }
    }

    // ── The lists ───────────────────────────────────────────────────────

    /** Puts the list on top on screen, with its name in the title. */
    private fun show() {
        val screen = screens.lastOrNull()
        shown.clear()
        if (screen != null) shown.addAll(screen.rows)
        adapter.notifyDataSetChanged()
        // A page of the library coming in doesn't take a tab off the screen; the list's tab shows its name.
        if (current == null) title = listTitle()
        showTabBar()
    }

    private fun listTitle(): String {
        val screen = screens.lastOrNull()
        return when {
            screen != null && screens.size > 1 -> screen.title
            userName.isNotEmpty() -> "Tin Pan - $userName"
            else -> "Tin Pan"
        }
    }

    /** The first page of the library again, or the next one; `then` runs once a next page is in. */
    private fun loadLibrary(more: Boolean, then: (() -> Unit)? = null) {
        if (!signedIn || loading || (more && nextCursor == null)) return
        loading = true
        afterPage = then
        val request = JSONObject().put("op", "library").put("more", more)
        if (more) request.put("cursor", nextCursor)
        Core.send(request)
    }

    private fun showPage(event: JSONObject) {
        val library = screens.firstOrNull() ?: return
        loading = false
        if (!event.optBoolean("more")) library.rows.clear()
        val page = event.getJSONArray("rows")
        for (i in 0 until page.length()) {
            val row = Row(page.getJSONObject(i))
            // A page asked for twice would otherwise put its songs in twice.
            if (library.rows.none { it.id == row.id }) library.rows.add(row)
        }
        nextCursor = if (event.isNull("next_cursor")) null else event.getString("next_cursor")
        // Read afresh: a mark on a song no longer listed would be counted but not sent.
        if (!event.optBoolean("more")) library.marked.retainAll(library.rows.map { it.id }.toSet())
        if (screens.size == 1) show()
        if (library.rows.isEmpty()) say(Core.text("no_songs"))
        val then = afterPage
        afterPage = null
        then?.invoke()
    }

    /**
     * A list that came back: it opens on top, or takes the place of itself when it's the one showing. One
     * read again after a change (`refresh`) is only shown in place of itself; what changed is said either way.
     */
    private fun openList(event: JSONObject) {
        if (!signedIn) return
        val title = event.optString("title")
        val said = event.optString("said")
        val refresh = event.optBoolean("refresh")
        val showing = screens.size > 1 && screens.last().title == title
        if (refresh && !showing) {
            say(said)
            return
        }
        val screen = Screen(title, if (refresh) screens.last().request else opening, event.optString("end").takeIf { it.isNotEmpty() })
        if (!refresh) opening = null
        val rows = event.getJSONArray("rows")
        for (i in 0 until rows.length()) screen.rows.add(Row(rows.getJSONObject(i)))
        if (showing) {
            // What's playing from the list goes on from the list that takes its place.
            val replaced = screens.removeAt(screens.size - 1)
            Playback.moved(replaced, screen)
            // So do its marks, on the songs still in it.
            val ids = screen.rows.map { it.id }.toSet()
            screen.marked.addAll(replaced.marked.filter { it in ids })
        }
        screens.add(screen)
        show()
        // A list asked for comes in front of a tab; one only read again doesn't.
        if (!refresh && current != null) showTab(null)
        val stayOn =if (event.isNull("select")) -1 else screen.rows.indexOfFirst { it.id == event.optString("select") }
        if (stayOn >= 0) list.setSelection(stayOn) else if (!refresh) list.setSelection(0)
        // A list put back as Suno has it, after Suno refused a change, says nothing over the reason just said.
        if (said.isNotEmpty()) say(said) else if (!refresh) say(title)
    }

    /** Sends a request that may come back as a list. False, having said why, when it can't be done. */
    private fun open(request: JSONObject): Boolean {
        opening = request
        val refused = Core.ask(request) ?: return true
        opening = null
        say(refused, "error")
        return false
    }

    /**
     * Sends what a row, one of its actions or a menu entry asks for: after the line it needs has been
     * typed (`ask`), or after a yes (`confirm`), when it says so. `then` runs once it has been sent.
     */
    private fun perform(wanted: JSONObject, request: JSONObject, then: () -> Unit = {}) {
        if (playerAsked(request)) return then()
        val ask = wanted.optJSONObject("ask")
        val confirm = wanted.optJSONObject("confirm")
        val pick = wanted.optJSONObject("pick")
        when {
            // A file to choose first (a cover picture): the phone's own picker, then the request with its copy.
            pick != null -> {
                picking = Picking(pick.getString("field"), pick.optString("name"), request, then)
                val choose = Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(pick.optString("mime", "*/*"))
                // Only the kinds Suno takes, when the request names them (JPG, PNG and WebP for a picture).
                pick.optJSONArray("types")?.let { types -> choose.putExtra(Intent.EXTRA_MIME_TYPES, Array(types.length(), types::getString)) }
                try {
                    @Suppress("DEPRECATION")
                    startActivityForResult(choose, PICK_FILE)
                } catch (e: android.content.ActivityNotFoundException) {
                    picking = null
                    say(Core.text("went_wrong"), "error")
                }
            }
            ask != null -> {
                val line = EditText(this).apply {
                    // The field's own label where the desktop gives one, else the dialog's title.
                    hint = ask.optString("label").ifEmpty { ask.optString("title") }
                    setSingleLine()
                    setText(ask.optString("value"))
                }
                AlertDialog.Builder(this)
                    .setTitle(ask.optString("title"))
                    .apply { ask.optString("intro").takeIf { it.isNotEmpty() }?.let(::setMessage) }
                    .setView(line)
                    .setPositiveButton(ask.optString("ok")) { _, _ -> if (open(request.put(ask.getString("field"), line.text.toString()))) then() }
                    .setNegativeButton(Core.text("cancel"), null)
                    .show()
            }
            confirm != null -> AlertDialog.Builder(this)
                .setMessage(confirm.optString("text"))
                .setPositiveButton(confirm.optString("ok")) { _, _ -> if (open(request)) then() }
                .setNegativeButton(Core.text("cancel"), null)
                .show()
            else -> if (open(request)) then()
        }
    }

    private fun closeTopList() {
        if (screens.size > 1) screens.removeAt(screens.size - 1)
        show()
    }

    @Suppress("OVERRIDE_DEPRECATION", "DEPRECATION")
    override fun onBackPressed() {
        // Back from a tab goes to the list; the tab stays in the bar.
        val tab = current
        if (tab != null) {
            showTab(null)
            say(screens.lastOrNull()?.title ?: Core.text("library"), "")
        } else if (screens.size > 1) {
            screens.removeAt(screens.size - 1)
            show()
            say(screens.last().title)
        } else if (Playback.playing != null) {
            // Back leaves the app without closing this page, so the list the song plays from stays whole.
            moveTaskToBack(true)
        } else {
            super.onBackPressed()
        }
    }

    private fun refresh() {
        val request = screens.lastOrNull()?.request
        when {
            !signedIn -> Secrets.load()?.let(::signIn)
            screens.lastOrNull()?.isQueue == true -> openQueue(replace = true)
            screens.size == 1 || request == null -> loadLibrary(more = false)
            else -> open(request)
        }
    }

    // ── A row's actions ─────────────────────────────────────────────────

    /** Double-tap: plays a song, opens anything else. */
    private fun activate(row: Row) {
        if (row.isSong) {
            play(row)
            return
        }
        val request = row.open ?: return
        perform(row.json, JSONObject(request.toString())) { if (row.once) closeTopList() }
    }

    /** Runs one of a row's actions, asking first when the action says to. */
    private fun run(row: Row, action: JSONObject) {
        val request = JSONObject(action.getJSONObject("request").toString())
        // Up next is the player's own.
        when (request.optString("op")) {
            "queue_add" -> return Playback.enqueue(row, first = false)
            "queue_next" -> return Playback.enqueue(row, first = true)
            "queue_remove" -> {
                Playback.unqueue(row)
                return openQueue(replace = true)
            }
        }
        if (row.isSong) request.put("clip", row.json.getJSONObject("clip")).put("mine", row.json.optBoolean("mine"))
        // Make from it goes with the list's marked songs, for Mashup with the marked song.
        if (action.optBoolean("marks")) request.put("clips", clipsOf(onlyMarked = true))
        perform(action, request)
    }

    /** Double-tap and hold: the same actions as the screen reader's actions menu, for everyone. */
    private fun showRowMenu(view: View, row: Row) {
        val actions = row.actions
        if (!row.isSong && actions.isEmpty()) return
        PopupMenu(this, view).apply {
            if (row.isSong) {
                menu.add(Core.text("play")).setOnMenuItemClickListener { play(row); true }
                menu.add(Core.text("mark")).setOnMenuItemClickListener { toggleMark(row); true }
            }
            for (action in actions) menu.add(action.optString("label")).setOnMenuItemClickListener { run(row, action); true }
            show()
        }
    }

    /** A row's actions in the screen reader's actions menu. */
    private inner class RowActions(private val row: Row) : View.AccessibilityDelegate() {
        override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(host, info)
            if (row.isSong) info.addAction(AccessibilityNodeInfo.AccessibilityAction(R.id.action_mark, Core.text("mark")))
            row.actions.take(ACTION_IDS.size).forEachIndexed { i, action ->
                info.addAction(AccessibilityNodeInfo.AccessibilityAction(ACTION_IDS[i], action.optString("label")))
            }
        }

        /** The screen reader reached the playing song: a click, when Settings asks for one, as the desktop's arrow keys get. */
        override fun sendAccessibilityEvent(host: View, eventType: Int) {
            super.sendAccessibilityEvent(host, eventType)
            if (eventType == AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED && row.isSong && row.id == Playback.playing && Core.cueClicks()) Playback.click()
        }

        override fun performAccessibilityAction(host: View, action: Int, args: Bundle?): Boolean {
            if (action == R.id.action_mark && row.isSong) {
                toggleMark(row)
                return true
            }
            val chosen = row.actions.getOrNull(ACTION_IDS.indexOf(action)) ?: return super.performAccessibilityAction(host, action, args)
            run(row, chosen)
            return true
        }
    }

    // ── Marks ───────────────────────────────────────────────────────────

    private fun countMarked(screen: Screen) = Core.text("count_marked").replace("{0}", screen.marked.size.toString())

    /** Marks the song in the list showing, or unmarks it, and says how many are marked. */
    private fun toggleMark(row: Row) {
        val screen = screens.lastOrNull() ?: return
        val marked = screen.marked.add(row.id)
        if (!marked) screen.marked.remove(row.id)
        adapter.notifyDataSetChanged()
        say("${Core.text(if (marked) "marked_now" else "unmarked_now")} ${countMarked(screen)}")
    }

    /** Every song of the list showing. */
    private fun markAll() {
        val screen = screens.lastOrNull() ?: return
        val songs = screen.rows.filter { it.isSong }
        if (songs.isEmpty()) return say(Core.text("no_songs"))
        songs.forEach { screen.marked.add(it.id) }
        adapter.notifyDataSetChanged()
        say(countMarked(screen))
    }

    private fun clearMarks() {
        val screen = screens.lastOrNull() ?: return
        if (screen.marked.isEmpty()) return say(countMarked(screen))
        screen.marked.clear()
        adapter.notifyDataSetChanged()
        say(Core.text("marks_cleared"))
    }

    /** The songs of the list showing, in its order: every one, or only the marked ones. */
    private fun clipsOf(onlyMarked: Boolean): org.json.JSONArray {
        val screen = screens.lastOrNull() ?: return org.json.JSONArray()
        val songs = screen.rows.filter { it.isSong && (!onlyMarked || it.id in screen.marked) }
        return org.json.JSONArray().apply { songs.forEach { put(it.json.getJSONObject("clip")) } }
    }

    // ── Playing ─────────────────────────────────────────────────────────

    /** A song picked in Up next plays from there and leaves it; any other plays from its list. */
    private fun play(row: Row) {
        val screen = screens.lastOrNull()
        if (screen?.isQueue == true) Playback.playQueued(row) else Playback.play(row, screen)
    }

    /** The Playback list's entries, which are the player's own. False for any other request. */
    private fun playerAsked(request: JSONObject): Boolean {
        when (request.optString("op")) {
            "now_playing" -> Playback.nowPlaying()
            "seek_percent" -> Playback.seekPercent(request.optInt("by"))
            "restart" -> Playback.restart()
            "resume" -> Playback.resume()
            "up_next" -> openQueue(replace = false)
            "queue_clear" -> Playback.clearQueue()
            "live_lyrics" -> Playback.toggleLiveLyrics()
            "all_lyric_lines" -> Playback.toggleAllLines()
            "output" -> Outputs.chooseMain(this)
            "second_output" -> Outputs.chooseSecond(this)
            "toggle_output" -> Outputs.toggle()
            // Contact and Donate: the address in the browser or the email app.
            "open_url" -> try {
                startActivity(Intent(Intent.ACTION_VIEW, android.net.Uri.parse(request.optString("url"))))
            } catch (e: android.content.ActivityNotFoundException) {
                say(Core.text("went_wrong"), "error")
            }
            else -> return false
        }
        return true
    }

    /** Up next as a list: each song can be played from it or taken out. `replace`: in place of the one showing. */
    private fun openQueue(replace: Boolean) {
        val queued = Playback.queued()
        if (queued.isEmpty() && !replace) return say(Core.text("queue_empty"))
        val screen = Screen(Core.text("up_next"), null, Core.text("queue_empty")).apply { isQueue = true }
        val remove = JSONObject().put("label", Core.text("remove_from_queue")).put("request", JSONObject().put("op", "queue_remove"))
        for (row in queued) {
            val actions = org.json.JSONArray().put(remove)
            row.json.optJSONArray("actions")?.let { theirs -> for (i in 0 until theirs.length()) actions.put(theirs.get(i)) }
            screen.rows.add(Row(JSONObject(row.json.toString()).put("actions", actions)))
        }
        if (replace && screens.lastOrNull()?.isQueue == true) screens.removeAt(screens.size - 1)
        // Emptied: the list closes; what was taken out has been said already.
        if (!replace || screen.rows.isNotEmpty()) screens.add(screen)
        show()
        if (!replace && current != null) showTab(null)
        if (!replace) say(screen.title)
    }

    /** With nothing playing, the first song of the list showing plays. */
    private fun playOrPause() {
        if (!Playback.playOrPause()) screens.lastOrNull()?.rows?.firstOrNull { it.isSong && it.canPlay }?.let(::play)
    }

    // ── The menu ────────────────────────────────────────────────────────

    /**
     * Three menus: Navigation (the button at the top left) has the places to go, Make has making songs and the
     * tools, and More options (the phone's own button at the top right) has the rest.
     */
    override fun onCreateOptionsMenu(menu: Menu): Boolean {
        menu.add(Menu.NONE, MENU_MAKE, Menu.NONE, Core.text("make")).setShowAsAction(MenuItem.SHOW_AS_ACTION_IF_ROOM or MenuItem.SHOW_AS_ACTION_WITH_TEXT)
        // What Tin Pan's own code offers for More options: the list's songs, Playback, the account, Settings, Help.
        for (i in 0 until Core.menu.length()) {
            val entry = Core.menu.getJSONObject(i)
            if (entry.optString("group") == "more") menu.add(MENU_FROM_CORE, CORE_IDS + i, Menu.NONE, entry.optString("label"))
        }
        menu.add(Menu.NONE, MENU_REFRESH, Menu.NONE, Core.text("refresh"))
        menu.add(Menu.NONE, MENU_ACCOUNT, Menu.NONE, "")
        return true
    }

    override fun onPrepareOptionsMenu(menu: Menu): Boolean {
        menu.findItem(MENU_MAKE).isVisible = signedIn
        menu.setGroupVisible(MENU_FROM_CORE, signedIn)
        menu.findItem(MENU_REFRESH).isVisible = signedIn || Secrets.load() != null
        menu.findItem(MENU_ACCOUNT).title = Core.text(if (signedIn) "sign_out" else "sign_in")
        actionBar?.setDisplayHomeAsUpEnabled(signedIn)
        return true
    }

    /** Navigation or Make: their entries from Tin Pan's own code in a list to pick from; Navigation starts with the library. */
    private fun showMenu(group: String) {
        val entries = (0 until Core.menu.length()).map(Core.menu::getJSONObject).filter { it.optString("group") == group }
        val labels = ArrayList<String>()
        if (group == "places") labels.add(Core.text("library"))
        labels.addAll(entries.map { it.optString("label") })
        AlertDialog.Builder(this)
            .setTitle(Core.text(if (group == "places") "navigation" else "make"))
            .setItems(labels.toTypedArray()) { _, at ->
                if (group == "places" && at == 0) showLibrary() else choose(entries[if (group == "places") at - 1 else at])
            }
            .setNegativeButton(Core.text("cancel"), null)
            .show()
    }

    /** The library, in front of any tab and other list. */
    private fun showLibrary() {
        while (screens.size > 1) screens.removeAt(screens.size - 1)
        show()
        if (current != null) showTab(null)
        say(Core.text("library"))
    }

    override fun onOptionsItemSelected(item: MenuItem): Boolean {
        when {
            item.groupId == MENU_FROM_CORE -> choose(Core.menu.getJSONObject(item.itemId - CORE_IDS))
            item.itemId == android.R.id.home -> if (signedIn) showMenu("places")
            item.itemId == MENU_MAKE -> showMenu("make")
            item.itemId == MENU_REFRESH -> refresh()
            item.itemId == MENU_ACCOUNT -> if (signedIn) signOut() else openSignIn()
            else -> return super.onOptionsItemSelected(item)
        }
        return true
    }

    /**
     * A request waiting for a file to be chosen: the field its path goes in, the field for the file's own name
     * (empty when it isn't wanted), and what runs once it's sent.
     */
    private class Picking(val field: String, val nameField: String, val request: JSONObject, val then: () -> Unit)
    private var picking: Picking? = null

    /** A file Tin Pan wrote, waiting for the place to save it: its path, and the line to say once it's saved. */
    private var saving: JSONObject? = null

    /** Copies the written file where it was asked to go, and says so with the name it was given there. */
    private fun saveTo(uri: android.net.Uri, written: JSONObject) {
        val file = java.io.File(written.optString("path"))
        kotlin.concurrent.thread(name = "saving") {
            val saved = try {
                (contentResolver.openOutputStream(uri, "wt") ?: throw java.io.IOException("No output for $uri")).use { out -> file.inputStream().use { it.copyTo(out) } }
                true
            } catch (e: Exception) {
                android.util.Log.w("TinPan", "The file wasn't saved", e)
                false
            } finally {
                file.delete()
            }
            runOnUiThread {
                if (saved) say(written.optString("said").replace("{name}", displayName(uri).ifEmpty { written.optString("name") }), "")
                else say(Core.text("went_wrong"), "error")
            }
        }
    }

    @Deprecated("Deprecated in Java")
    @Suppress("DEPRECATION")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (tabPicker.finished(requestCode, resultCode, data)) return
        if (requestCode == SAVE_FILE) {
            val written = saving ?: return
            saving = null
            val uri = data?.data
            if (resultCode == RESULT_OK && uri != null) saveTo(uri, written) else java.io.File(written.optString("path")).delete()
            return
        }
        if (requestCode != PICK_FILE) return
        val waiting = picking ?: return
        picking = null
        val uri = data?.data
        if (resultCode != RESULT_OK || uri == null) return
        // Copied where Tin Pan's own code can read it, with the extension Suno goes by: the file's own, or
        // one from its kind.
        val name = displayName(uri)
        // Only an extension Tin Pan knows counts ("Take 1.2" isn't a ".2" file).
        val extension = name.substringAfterLast('.', "").lowercase().takeIf { it in EXTENSIONS.values }
            ?: EXTENSIONS[contentResolver.getType(uri)]
            ?: uri.lastPathSegment?.substringAfterLast('.', "")?.lowercase().orEmpty()
        val folder = java.io.File(cacheDir, "picked").apply { mkdirs() }
        // A name of its own, so a file still being sent isn't written over; ones a day old are long sent.
        folder.listFiles()?.filter { System.currentTimeMillis() - it.lastModified() > DAY_MS }?.forEach { it.delete() }
        val copy = java.io.File(folder, "picked-${System.currentTimeMillis()}.$extension")
        if (waiting.nameField.isNotEmpty()) waiting.request.put(waiting.nameField, name.ifEmpty { copy.name })
        kotlin.concurrent.thread(name = "picking") {
            val copied = try {
                contentResolver.openInputStream(uri)?.use { from -> copy.outputStream().use { from.copyTo(it) } } != null
            } catch (e: Exception) {
                // A provider may refuse with more than an IOException (a grant taken back): said, not a crash.
                android.util.Log.w("TinPan", "The chosen file wasn't copied", e)
                false
            }
            runOnUiThread {
                if (!copied) say(Core.text("went_wrong"), "error") else if (open(waiting.request.put(waiting.field, copy.path))) waiting.then()
            }
        }
    }

    /** The chosen file's own name, as the phone shows it; empty when the provider doesn't say. */
    private fun displayName(uri: android.net.Uri): String = try {
        contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { found ->
            if (found.moveToFirst()) found.getString(0).orEmpty() else ""
        }.orEmpty()
    } catch (e: Exception) {
        android.util.Log.w("TinPan", "The chosen file's name wasn't read", e)
        ""
    }

    /** Sends a menu entry's request, after asking for the line it needs when it needs one. */
    private fun choose(entry: JSONObject) {
        val request = JSONObject(entry.getJSONObject("request").toString())
        when (request.optString("op")) {
            // The marks are the app's own.
            "mark_all" -> return markAll()
            "clear_marks" -> return clearMarks()
            // What was said is the app's: Repeat says the last line again; the history opens as a page.
            "repeat" -> {
                val last = Core.last ?: Core.text("nothing_said")
                status.text = ""
                status.post { status.text = last }
                return
            }
            "message_history" -> {
                val lines = Core.history()
                if (lines.isEmpty()) return say(Core.text("no_messages"), "")
                return startActivity(Intent(this, TextActivity::class.java).putExtra(TextActivity.TITLE, Core.text("history_title")).putExtra(TextActivity.TEXT, lines.joinToString("\n")))
            }
            // Help for here: the screen showing is the app's.
            "help_here" -> return say(Core.text(when {
                current != null -> "help_tab"
                screens.lastOrNull()?.isQueue == true -> "help_queue"
                screens.size > 1 -> "help_list"
                else -> "help_library"
            }), "")
            // The Settings form starts from the settings as they're kept.
            "settings_form" -> request.put("current", Core.currentSettings())
        }
        // Download all sends the list's songs; the "marked songs" entries send the marked ones.
        if (entry.optBoolean("list")) request.put("clips", clipsOf(onlyMarked = false))
        if (entry.optBoolean("marks")) request.put("clips", clipsOf(onlyMarked = true))
        if (entry.optBoolean("marks_or_list")) request.put("clips", clipsOf(onlyMarked = screens.lastOrNull()?.marked?.isNotEmpty() == true))
        perform(entry, request)
    }

    private companion object {
        const val MENU_REFRESH = 1
        const val MENU_ACCOUNT = 2
        const val MENU_MAKE = 3
        const val MENU_FROM_CORE = 1
        /** Tin Pan's own entries are numbered from here, clear of the app's items, so findItem finds the right one. */
        const val CORE_IDS = 1000
        const val LOAD_MORE_BEFORE_END = 5
        const val PICK_FILE = 1
        const val SAVE_FILE = 2
        const val PICK_INTO_FOLDER = 3
        const val DAY_MS = 24 * 60 * 60 * 1000L
        /** A chosen file's extension from its kind, when its name has none. */
        val EXTENSIONS = mapOf(
            "image/png" to "png", "image/webp" to "webp", "image/jpeg" to "jpg",
            "audio/mpeg" to "mp3", "audio/mp4" to "m4a", "audio/x-m4a" to "m4a", "audio/wav" to "wav", "audio/x-wav" to "wav",
            "audio/flac" to "flac", "audio/x-flac" to "flac", "audio/ogg" to "ogg", "audio/aac" to "aac",
        )
        /** A screen reader's custom actions need ids of their own; a row has at most this many. */
        val ACTION_IDS = intArrayOf(
            R.id.action_0, R.id.action_1, R.id.action_2, R.id.action_3, R.id.action_4, R.id.action_5, R.id.action_6, R.id.action_7,
            R.id.action_8, R.id.action_9, R.id.action_10, R.id.action_11, R.id.action_12, R.id.action_13, R.id.action_14, R.id.action_15,
            R.id.action_16, R.id.action_17, R.id.action_18, R.id.action_19, R.id.action_20, R.id.action_21, R.id.action_22, R.id.action_23,
        )
    }
}
