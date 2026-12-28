package land.melendez.tinpan

import android.annotation.SuppressLint
import android.app.Activity
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.LinearLayout
import android.widget.TextView
import org.json.JSONObject
import org.json.JSONTokener

/**
 * Suno's captcha, passed the way the desktop app passes it: Suno's own widget is run on suno.com/create in
 * a web view that is signed in as the user (it shares the sign-in page's cookies). The scripts come from
 * Tin Pan's own code. The first try shows nothing to press; if that isn't enough, the page is loaded again
 * with the check box on it. The token goes back to Tin Pan's code, which then makes the song.
 */
class CaptchaActivity : Activity() {
    private enum class Step { LOADING, WAITING_FOR_SCRIPT, SETTLING, SOLVING }

    private lateinit var check: JSONObject
    private lateinit var web: WebView
    private lateinit var status: TextView
    private val clock = Handler(Looper.getMainLooper())
    private var step = Step.LOADING
    private var since = 0L
    /** The check box is on the page for the user to press. */
    private var shown = false
    /** Times the captcha script was loaded again after the page dropped it. */
    private var reloads = 0
    /** A script's answer is on its way; the page isn't looked at again until it's in. */
    private var asking = false
    private var over = false

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        val described = intent.getStringExtra(CHECK)?.let(::JSONObject)
        if (described == null) {
            over = true
            finish()
            return
        }
        check = described
        val pad = (16 * resources.displayMetrics.density).toInt()
        status = TextView(this).apply {
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
            setPadding(pad, pad / 2, pad, pad / 2)
            text = check.optString("said")
        }
        web = WebView(this)
        web.settings.javaScriptEnabled = true
        web.settings.domStorageEnabled = true
        // The same browser the sign-in page says it is, so Suno sees the same signed-in visitor.
        web.settings.userAgentString = web.settings.userAgentString.replace("; wv", "").replace(Regex("Version/\\S+ "), "")
        CookieManager.getInstance().setAcceptThirdPartyCookies(web, true)
        web.webViewClient = WebViewClient()
        // Suno's page has nothing to do for a screen reader until there's a box to press.
        web.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            fitsSystemWindows = true
            addView(status)
            addView(web, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        })
        web.loadUrl(check.getString("url"))
        next(Step.LOADING)
        clock.postDelayed(::look, LOOK_EVERY_MS)
    }

    override fun onDestroy() {
        clock.removeCallbacksAndMessages(null)
        // Closed before it was passed: Tin Pan's code is told, so nothing waits for a token that won't come. When it's
        // the phone that took the page away for a while, it comes back and starts the check again.
        if (!over && isFinishing) end(null)
        if (::web.isInitialized) web.destroy()
        super.onDestroy()
    }

    /** One look at the page, twice a second. */
    private fun look() {
        if (over) return
        clock.postDelayed(::look, LOOK_EVERY_MS)
        if (asking) return
        val waited = SystemClock.elapsedRealtime() - since
        when (step) {
            Step.LOADING -> read("loaded") { state ->
                if (state == check.optString("loaded_value")) {
                    loadCaptchaScript()
                    next(Step.WAITING_FOR_SCRIPT)
                } else if (waited > PAGE_LOAD_MS) {
                    notPassed()
                }
            }
            Step.WAITING_FOR_SCRIPT -> read("ready") { ready ->
                if (ready == "true") next(Step.SETTLING) else if (waited > SCRIPT_LOAD_MS) notPassed()
            }
            // Let the captcha script finish wiring itself up.
            Step.SETTLING -> if (waited > SETTLE_MS) read("ready") { ready ->
                if (ready == "true") {
                    run(check.getString("reset"))
                    run(check.getString(if (shown) "solve_shown" else "solve_hidden"))
                    next(Step.SOLVING)
                } else if (++reloads > RELOADS) {
                    // The page was replaced while it settled, taking the captcha script with it, too many times.
                    notPassed()
                } else {
                    loadCaptchaScript()
                    next(Step.WAITING_FOR_SCRIPT)
                }
            }
            Step.SOLVING -> read("result") { result ->
                when {
                    result.isNotEmpty() && !result.startsWith("ERR:") -> end(result)
                    result.startsWith("ERR:") || waited > (if (shown) SHOWN_SOLVE_MS else HIDDEN_SOLVE_MS) -> {
                        android.util.Log.w("TinPan", "Suno's captcha failed (${if (shown) "shown" else "unseen"}): $result")
                        notPassed()
                    }
                }
            }
        }
    }

    private fun next(step: Step) {
        this.step = step
        since = SystemClock.elapsedRealtime()
    }

    /** Runs one of the check's scripts and hands over what it gives, as text. */
    private fun read(script: String, then: (String) -> Unit) {
        asking = true
        web.evaluateJavascript(check.getString(script)) { raw ->
            asking = false
            if (!over) then((JSONTokener(raw ?: "null").nextValue() as? String).orEmpty())
        }
    }

    private fun run(script: String) {
        web.evaluateJavascript(script, null)
    }

    /** Turnstile's script is added to the page; hCaptcha comes with Suno's page, so there's none for it. */
    private fun loadCaptchaScript() {
        if (!check.isNull("load")) run(check.getString("load"))
    }

    /** The unseen try wasn't enough: the page comes again with the check box to press. The second time, it's over. */
    private fun notPassed() {
        if (shown) {
            end(null)
            return
        }
        shown = true
        reloads = 0
        web.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
        status.text = check.optString("shown_said")
        web.loadUrl(check.getString("url"))
        next(Step.LOADING)
    }

    /** Hands the token to Tin Pan's code, or tells it there's none, and closes. */
    private fun end(token: String?) {
        if (over) return
        over = true
        // Whoever asked for the check is told: Create's songs, or a Listen for Credits rating.
        val done = check.optString("done_op", "captcha_done")
        val failed = check.optString("failed_op", "captcha_failed")
        Core.send(if (token == null) JSONObject().put("op", failed) else JSONObject().put("op", done).put("token", token))
        finish()
    }

    companion object {
        const val CHECK = "check"
        private const val LOOK_EVERY_MS = 500L
        private const val PAGE_LOAD_MS = 90_000L
        private const val SCRIPT_LOAD_MS = 20_000L
        private const val SETTLE_MS = 2_000L
        private const val RELOADS = 3
        private const val HIDDEN_SOLVE_MS = 20_000L
        private const val SHOWN_SOLVE_MS = 180_000L
    }
}
