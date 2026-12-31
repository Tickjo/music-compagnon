package com.musiccompagnon.app

import android.content.ComponentName
import android.content.Context
import androidx.core.app.NotificationManagerCompat
import android.graphics.Bitmap
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.service.notification.NotificationListenerService
import com.musiccompagnon.core.Providers
import com.musiccompagnon.core.Selector
import com.musiccompagnon.core.Track

/**
 * Lit les sessions média des applications de musique (Deezer, Spotify) grâce à l'accès aux notifications accordé par l'utilisateur.
 * Aucune notification n'est lue : seules les sessions média sont consultées. Tout reste sur le téléphone.
 */
class MusicListenerService : NotificationListenerService() {
    private val main = Handler(Looper.getMainLooper())
    private var manager: MediaSessionManager? = null
    private var connected = false
    private val callbacks = HashMap<MediaController, MediaController.Callback>()

    /** État précédent « un lecteur a une session » : le lien Discord n'est réajusté (notification, service) que quand il change. */
    private var playerActive: Boolean? = null

    private val sessionsListener = MediaSessionManager.OnActiveSessionsChangedListener { list -> bind(list ?: emptyList()) }

    override fun onListenerConnected() {
        super.onListenerConnected()
        connected = true
        instance = this
        NowPlaying.init(this)
        // Statut Discord désactivé et appli fermée : on ne lit rien (économie de batterie). L'activation ou l'ouverture de
        // l'appli le relie de nouveau (Link.refresh).
        if (!Prefs(this).discordEnabled && !uiVisible) {
            NowPlaying.listening = false
            connected = false
            requestUnbind()
            return
        }
        NowPlaying.listening = true
        val component = ComponentName(this, MusicListenerService::class.java)
        val msm = getSystemService(MediaSessionManager::class.java)
        manager = msm
        try {
            msm.addOnActiveSessionsChangedListener(sessionsListener, component)
            bind(msm.getActiveSessions(component))
        } catch (_: SecurityException) {
            NowPlaying.listening = false
        }
        Link.refresh(this)
        // le lecteur peut ne publier sa session / ses métadonnées qu'un instant après : on relit
        for (d in longArrayOf(800, 2_500)) main.postDelayed({ if (connected && NowPlaying.track?.playing != true) rescan() }, d)
    }

    override fun onListenerDisconnected() {
        connected = false
        playerActive = null
        if (instance === this) instance = null
        NowPlaying.listening = false
        manager?.removeOnActiveSessionsChangedListener(sessionsListener)
        unbindAll()
        NowPlaying.update(null, null, null)
        super.onListenerDisconnected()
    }

    override fun onDestroy() {
        connected = false
        if (instance === this) instance = null
        NowPlaying.listening = false
        unbindAll()
        super.onDestroy()
    }

    companion object {
        @Volatile private var instance: MusicListenerService? = null

        /** L'écran de l'appli est affiché : le lecteur y marche même sans statut Discord. */
        @Volatile var uiVisible = false

        /** Relie (si besoin) la lecture des sessions média, quand le statut Discord est activé. */
        fun ensureBound(context: Context) {
            if (instance != null) return
            val pkg = context.packageName
            if (pkg !in NotificationManagerCompat.getEnabledListenerPackages(context)) return // accès aux notifications pas encore accordé
            runCatching { requestRebind(ComponentName(context, MusicListenerService::class.java)) }
        }

        private val retryHandler = Handler(Looper.getMainLooper())
        private var lastKick = 0L

        /**
         * Activation (tuile, bouton) : relie la lecture des sessions ET s'assure qu'elle aboutit. Android peut tarder à reconnecter le
         * service d'accès aux notifications, ou le laisser sans voir la session déjà en cours : on réessaie donc à 1, 2,5, 5, 10 et 20 s
         * (relecture des sessions, et si le service n'est toujours pas relié, on le réactive côté système) jusqu'à ce qu'un titre soit vu.
         */
        fun kick(context: Context) {
            val app = context.applicationContext
            lastKick = SystemClock.elapsedRealtime()
            ensureBound(app)
            retryHandler.removeCallbacksAndMessages(null)
            for ((i, delay) in longArrayOf(1_000, 2_500, 5_000, 10_000, 20_000).withIndex()) {
                retryHandler.postDelayed({
                    if (!Prefs(app).discordEnabled) return@postDelayed
                    val svc = instance
                    when {
                        svc == null || !svc.connected -> {
                            if (i >= 1) runCatching { toggleComponent(app) } // le système ne l'a pas relié : on le réactive
                            ensureBound(app)
                        }
                        NowPlaying.track?.playing != true -> svc.rescan()
                    }
                }, delay)
            }
        }

        private fun toggleComponent(app: Context) {
            val pm = app.packageManager
            val cn = ComponentName(app, MusicListenerService::class.java)
            pm.setComponentEnabledSetting(cn, android.content.pm.PackageManager.COMPONENT_ENABLED_STATE_DISABLED, android.content.pm.PackageManager.DONT_KILL_APP)
            pm.setComponentEnabledSetting(cn, android.content.pm.PackageManager.COMPONENT_ENABLED_STATE_ENABLED, android.content.pm.PackageManager.DONT_KILL_APP)
        }

        /** Vrai si un lecteur de musique a une session média (ou si on ne sait pas encore : le service n'est pas relié). */
        fun hasPlayer(): Boolean {
            val i = instance ?: return true
            return i.callbacks.isNotEmpty()
        }

        /** Délie la lecture des sessions média : plus aucun réveil tant que le statut Discord est désactivé. */
        fun release() {
            if (!uiVisible) instance?.requestUnbind()
        }
    }

    /** Relit les sessions média en cours (un lecteur déjà en train de jouer n'a envoyé aucun événement depuis l'activation). */
    fun rescan() {
        if (!connected) return
        val msm = manager ?: return
        try { bind(msm.getActiveSessions(ComponentName(this, MusicListenerService::class.java))) } catch (_: SecurityException) { }
    }

    private fun unbindAll() {
        callbacks.forEach { (c, cb) -> runCatching { c.unregisterCallback(cb) } }
        callbacks.clear()
    }

    private fun bind(controllers: List<MediaController>) {
        unbindAll()
        NowPlaying.seenSessions = controllers.joinToString(", ") { it.packageName }
        for (c in controllers) {
            if (Providers.forPackage(c.packageName) == null) continue
            val cb = object : MediaController.Callback() {
                override fun onMetadataChanged(metadata: MediaMetadata?) = publish()
                override fun onPlaybackStateChanged(state: PlaybackState?) = publish()
                override fun onSessionDestroyed() = publish()
            }
            c.registerCallback(cb, main)
            callbacks[c] = cb
        }
        publish()
        // Économie de batterie : la notification et le service au premier plan suivent la présence d'un lecteur.
        val active = callbacks.isNotEmpty()
        if (active != playerActive) {
            playerActive = active
            if (Prefs(this).batterySaver) Link.refresh(this)
        }
    }

    private var lastKey: String? = null
    private val followUp = Runnable { publish() }

    private fun publish() {
        val pairs = callbacks.keys.mapNotNull { c -> toTrack(c)?.let { it to c } }
        val pick = Selector.pick(pairs.map { it.first })
        val ctl = pairs.firstOrNull { it.first === pick }?.second
        NowPlaying.update(pick, ctl, ctl?.let { art(it) })
        // Au changement de morceau, les lecteurs publient d'abord le nouveau titre avec l'ANCIENNE position et ne la corrigent
        // qu'ensuite, sans événement : on relit donc tout de suite après plutôt que d'attendre le battement régulier.
        val key = pick?.let { it.provider + "|" + it.title + "|" + it.artist }
        if (key != lastKey) {
            lastKey = key
            main.removeCallbacks(followUp)
            for (d in longArrayOf(300, 900, 2_000)) main.postDelayed(followUp, d)
        }
    }

    private fun art(c: MediaController): Bitmap? {
        val md = c.metadata ?: return null
        return md.getBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART) ?: md.getBitmap(MediaMetadata.METADATA_KEY_ART)
    }

    private fun toTrack(c: MediaController): Track? {
        val provider = Providers.forPackage(c.packageName) ?: return null
        val md = c.metadata ?: return null
        val title = md.getString(MediaMetadata.METADATA_KEY_TITLE)?.takeIf { it.isNotBlank() } ?: return null
        val state = c.playbackState
        val playing = state?.state == PlaybackState.STATE_PLAYING || state?.state == PlaybackState.STATE_BUFFERING
        var position = state?.position ?: 0L
        if (state != null && state.state == PlaybackState.STATE_PLAYING && state.lastPositionUpdateTime > 0) {
            position += ((SystemClock.elapsedRealtime() - state.lastPositionUpdateTime) * state.playbackSpeed).toLong()
        }
        val duration = md.getLong(MediaMetadata.METADATA_KEY_DURATION).coerceAtLeast(0)
        if (duration > 0) position = position.coerceAtMost(duration)
        return Track(
            provider = provider,
            title = title,
            artist = md.getString(MediaMetadata.METADATA_KEY_ARTIST) ?: md.getString(MediaMetadata.METADATA_KEY_ALBUM_ARTIST),
            album = md.getString(MediaMetadata.METADATA_KEY_ALBUM),
            cover = md.getString(MediaMetadata.METADATA_KEY_ALBUM_ART_URI) ?: md.getString(MediaMetadata.METADATA_KEY_ART_URI),
            playing = playing,
            positionMs = position,
            durationMs = duration,
        )
    }
}
