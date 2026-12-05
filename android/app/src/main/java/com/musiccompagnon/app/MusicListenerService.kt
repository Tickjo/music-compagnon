package com.musiccompagnon.app

import android.content.ComponentName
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
 * Lit les sessions média des applications de musique (Deezer, Spotify) grâce à l'accès aux notifications accordé par l'utilisateur,
 * puis transmet le morceau en cours au relais. Aucune notification n'est lue : seules les sessions média sont consultées.
 */
class MusicListenerService : NotificationListenerService() {
    private val main = Handler(Looper.getMainLooper())
    private var manager: MediaSessionManager? = null
    private var connected = false
    private val callbacks = HashMap<MediaController, MediaController.Callback>()

    private val sessionsListener = MediaSessionManager.OnActiveSessionsChangedListener { list -> bind(list ?: emptyList()) }

    /** Signe de vie : la position est renvoyée régulièrement et le PC sait que le téléphone est toujours là. */
    private val heartbeat = object : Runnable {
        override fun run() {
            if (!connected) return
            publish()
            main.postDelayed(this, 5_000)
        }
    }

    override fun onListenerConnected() {
        super.onListenerConnected()
        connected = true
        val component = ComponentName(this, MusicListenerService::class.java)
        val msm = getSystemService(MediaSessionManager::class.java)
        manager = msm
        try {
            msm.addOnActiveSessionsChangedListener(sessionsListener, component)
            bind(msm.getActiveSessions(component))
        } catch (e: SecurityException) {
            Relay.report("Accès aux notifications refusé : autorise-le dans les réglages d'Android")
        }
        main.post(heartbeat)
    }

    override fun onListenerDisconnected() {
        connected = false
        main.removeCallbacks(heartbeat)
        manager?.removeOnActiveSessionsChangedListener(sessionsListener)
        unbindAll()
        Relay.submit(this, null)
        super.onListenerDisconnected()
    }

    override fun onDestroy() {
        connected = false
        main.removeCallbacks(heartbeat)
        unbindAll()
        super.onDestroy()
    }

    private fun unbindAll() {
        callbacks.forEach { (c, cb) -> runCatching { c.unregisterCallback(cb) } }
        callbacks.clear()
    }

    private fun bind(controllers: List<MediaController>) {
        unbindAll()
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
    }

    private fun publish() {
        val tracks = callbacks.keys.mapNotNull { toTrack(it) }
        Relay.submit(this, Selector.pick(tracks))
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
