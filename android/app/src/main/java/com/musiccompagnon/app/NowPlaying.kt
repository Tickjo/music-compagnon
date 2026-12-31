package com.musiccompagnon.app

import android.content.Context
import android.graphics.Bitmap
import android.media.session.MediaController
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.musiccompagnon.core.LrcLine
import com.musiccompagnon.core.Lrc
import com.musiccompagnon.core.PresenceMapper
import com.musiccompagnon.core.Track

/**
 * État partagé entre le service qui lit les lecteurs, l'écran de l'appli et le statut Discord.
 * Tout est modifié depuis le fil principal.
 */
object NowPlaying {
    var track by mutableStateOf<Track?>(null); private set
    /** Lien https de la pochette (sert à Discord) ; trouvé via Deezer si le lecteur n'en donne pas. */
    var coverUrl by mutableStateOf<String?>(null); private set
    var cover by mutableStateOf<Bitmap?>(null); private set
    /** Couleur dominante de la pochette (ARGB), pour teinter l'interface. */
    var accent by mutableStateOf<Int?>(null); private set
    var lyrics by mutableStateOf<List<LrcLine>>(emptyList()); private set
    var lyricsStatus by mutableStateOf("")
        private set
    /** Diagnostic : applications dont une session média est visible par l'appli (pour comprendre une non-détection). */
    var seenSessions by mutableStateOf("")
    /** Vrai tant que le service d'accès aux notifications tourne. */
    var listening by mutableStateOf(false)

    /** Horloge d'affichage (mise à jour par l'écran) : la barre de lecture et les paroles s'y abonnent pour avancer. */
    var clock by mutableStateOf(0L)

    private var controller: MediaController? = null
    private var trackAt = 0L
    private lateinit var app: Context

    fun init(context: Context) { app = context.applicationContext }

    /** Position actuelle estimée, entre deux relevés. */
    fun positionMs(): Long {
        val t = track ?: return 0
        if (!t.playing) return t.positionMs
        val p = t.positionMs + (SystemClock.elapsedRealtime() - trackAt)
        return if (t.durationMs > 0) p.coerceAtMost(t.durationMs) else p
    }

    /** [leadMs] : avance sur la ligne affichée (le temps que Discord reçoive et affiche le statut). */
    fun currentLine(leadMs: Long = 400): Int = Lrc.indexAt(lyrics, positionMs() + leadMs)

    /** Texte de la parole chantée en ce moment (vide avant la première ligne, ou sans paroles synchronisées). */
    fun currentLyric(): String = lyrics.getOrNull(currentLine())?.text?.trim().orEmpty()

    fun update(next: Track?, ctl: MediaController?, art: Bitmap?) {
        val prev = track
        val now = SystemClock.elapsedRealtime()
        val songChanged = !(next?.sameSong(prev) ?: (prev == null))
        val push = songChanged || PresenceMapper.needsUpdate(prev, next, now, trackAt)
        track = next
        trackAt = now
        controller = ctl
        if (songChanged) {
            coverUrl = next?.cover?.takeIf { it.startsWith("https://") }
            cover = art
            accent = art?.let { accentOf(it) }
            lyrics = emptyList()
            lyricsStatus = if (next == null) "" else Tr.t("Recherche des paroles…")
            if (next != null) Enrich.load(app, next)
        } else if (cover == null && art != null) {
            cover = art
            accent = accentOf(art)
        }
        if (push) Discord.sync(app)
    }

    fun setEnriched(forSong: Track, url: String?, bmp: Bitmap?) {
        if (!forSong.sameSong(track)) return
        if (url != null && coverUrl == null) { coverUrl = url; Discord.sync(app) }
        if (bmp != null && cover == null) { cover = bmp; accent = accentOf(bmp) }
    }

    fun setLyrics(forSong: Track, lines: List<LrcLine>, status: String) {
        if (!forSong.sameSong(track)) return
        lyrics = lines
        lyricsStatus = status
        if (lines.isNotEmpty()) Discord.sync(app) // les paroles viennent d'arriver : la ligne en direct peut s'afficher
    }

    private fun accentOf(b: Bitmap): Int? = try {
        val s = Bitmap.createScaledBitmap(b, 16, 16, true)
        val px = IntArray(256)
        s.getPixels(px, 0, 16, 0, 0, 16, 16)
        com.musiccompagnon.core.Accent.fromPixels(px)
    } catch (_: Throwable) { null }

    // Contrôles : on pilote directement l'application de musique via sa session média.
    fun playPause() { val c = controller ?: return; if (track?.playing == true) c.transportControls.pause() else c.transportControls.play() }
    fun next() { controller?.transportControls?.skipToNext() }
    fun seekTo(ms: Long) { controller?.transportControls?.seekTo(ms) }
    fun previous() { controller?.transportControls?.skipToPrevious() }
}
