package land.melendez.tinpan

import android.app.PendingIntent
import android.content.Intent
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService

/**
 * Shows what's playing to the phone: the notification with its controls, the lock screen, and a headset's
 * or a car's buttons. While a song plays it keeps Tin Pan running with the app in the background. The
 * player itself is Playback's.
 */
class PlaybackService : MediaSessionService() {
    private var session: MediaSession? = null

    override fun onCreate() {
        super.onCreate()
        // Pressing the notification comes back to Tin Pan as its icon does, to whatever page was open.
        val asItsIcon = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER).setClass(this, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_RESET_TASK_IF_NEEDED)
        val open = PendingIntent.getActivity(this, 0, asItsIcon, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        // Added here, since no other app's controller asks for it: without this there's no notification, and the
        // phone may stop the song once Tin Pan is left.
        session = MediaSession.Builder(this, Playback.forPhone).setSessionActivity(open).build().also(::addSession)
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? = session

    override fun onDestroy() {
        session?.release()
        session = null
        super.onDestroy()
    }
}
