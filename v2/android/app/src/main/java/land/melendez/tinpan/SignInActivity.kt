package land.melendez.tinpan

import android.annotation.SuppressLint
import android.app.Activity
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.webkit.CookieManager
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import org.json.JSONObject

/**
 * Suno's own sign-in page. Once the page holds a signed-in Clerk "__client" cookie, the cookies are tried,
 * and the page closes by itself when they work, as on the desktop.
 */
class SignInActivity : Activity() {
    private lateinit var web: WebView
    private val handler = Handler(Looper.getMainLooper())
    private var tried = ""
    private var trying = false

    private val check = object : Runnable {
        override fun run() {
            tryCookies()
            handler.postDelayed(this, CHECK_EVERY_MS)
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        title = Core.text("sign_in_to_suno")
        web = WebView(this)
        web.settings.javaScriptEnabled = true
        web.settings.domStorageEnabled = true
        // Google turns away sign-ins from pages inside apps, which it tells by these two marks in the name.
        web.settings.userAgentString = web.settings.userAgentString.replace("; wv", "").replace(Regex("Version/\\S+ "), "")
        CookieManager.getInstance().setAcceptThirdPartyCookies(web, true)
        web.webViewClient = WebViewClient()
        // Keeps the page clear of the phone's own bars and the keyboard.
        setContentView(FrameLayout(this).apply {
            fitsSystemWindows = true
            addView(web)
        })
        web.loadUrl("https://suno.com/sign-in")
        Core.listen(heard)
    }

    override fun onResume() {
        super.onResume()
        handler.post(check)
    }

    override fun onPause() {
        handler.removeCallbacks(check)
        super.onPause()
    }

    override fun onDestroy() {
        Core.unlisten(heard)
        handler.removeCallbacksAndMessages(null)
        web.destroy()
        super.onDestroy()
    }

    @Suppress("OVERRIDE_DEPRECATION", "DEPRECATION")
    override fun onBackPressed() {
        if (web.canGoBack()) web.goBack() else super.onBackPressed()
    }

    private fun tryCookies() {
        // Later sites win a name clash; this order is the one sign-in works with on the desktop.
        val jar = LinkedHashMap<String, String>()
        for (site in COOKIE_SITES) {
            for (cookie in CookieManager.getInstance().getCookie(site)?.split(";").orEmpty()) {
                val name = cookie.substringBefore('=').trim()
                if (name.isNotEmpty() && cookie.contains('=')) jar[name] = cookie.substringAfter('=').trim()
            }
        }
        val client = jar["__client"] ?: return
        // Other cookies change all the time; only a new __client, or a session appearing, is worth a try.
        val state = client + ("__session" in jar)
        if (trying || state == tried) return
        tried = state
        trying = true
        val cookies = jar.entries.joinToString("; ") { "${it.key}=${it.value}" }
        Core.send(JSONObject().put("op", "sign_in").put("cookies", cookies).put("device_id", Secrets.deviceId).put("fresh", true))
    }

    /** The cookies worked (Core saves them, and the library hears it too), or they didn't: the page stays open. */
    private val heard: (JSONObject) -> Unit = { event ->
        when (event.optString("event")) {
            "signed_in" -> finish()
            "sign_in_failed" -> {
                trying = false
                // It wasn't Suno that said no (the network was away): the same cookies are worth another try.
                if (!event.optBoolean("sign_in_needed")) handler.postDelayed({ tried = "" }, TRY_AGAIN_AFTER_MS)
            }
            "failed" -> trying = false
        }
    }

    companion object {
        private const val CHECK_EVERY_MS = 1000L
        private const val TRY_AGAIN_AFTER_MS = 5000L
        private val COOKIE_SITES = listOf("https://suno.com", "https://auth.suno.com", "https://clerk.suno.com")
    }
}
