package com.musiccompagnon.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.Handler
import android.os.Looper
import com.musiccompagnon.core.Lrc
import com.musiccompagnon.core.Titles
import com.musiccompagnon.core.Track
import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

/** Cherche la pochette (Deezer) et les paroles synchronisées (LRCLIB) d'un morceau, sans compte ni clé. */
object Enrich {
    private val io = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())
    @Volatile private var latest: Track? = null

    private val retries = Executors.newSingleThreadScheduledExecutor()

    fun load(context: Context, t: Track) {
        latest = t
        io.execute {
            if (!t.sameSong(latest)) return@execute
            coverAttempt(t, 0)
            if (!t.sameSong(latest)) return@execute
            val (lines, status) = runCatching { lyrics(t) }.getOrElse { emptyList<com.musiccompagnon.core.LrcLine>() to Tr.t("Paroles indisponibles (réseau ?)") }
            main.post { NowPlaying.setLyrics(t, lines, status) }
        }
    }

    /** Cherche la pochette ; en cas d'échec (réseau, titre introuvable) on réessaie après 8 s, 25 s puis 60 s. */
    private fun coverAttempt(t: Track, n: Int) {
        val url = t.cover?.takeIf { it.startsWith("https://") } ?: runCatching { findCover(t) }.getOrNull()
        val bmp = url?.let { runCatching { bitmap(it) }.getOrNull() }
        main.post { NowPlaying.setEnriched(t, url, bmp) }
        if (url == null && n < 3) {
            retries.schedule({ if (t.sameSong(latest)) io.execute { if (t.sameSong(latest)) coverAttempt(t, n + 1) } }, longArrayOf(8, 25, 60)[n], TimeUnit.SECONDS)
        }
    }

    private fun get(url: String): String? {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 8_000
        c.readTimeout = 8_000
        c.setRequestProperty("User-Agent", "MusicCompagnon-Android/1.4 (https://github.com/Tickjo/music-compagnon)")
        return try {
            if (c.responseCode != 200) null else c.inputStream.bufferedReader().use { it.readText() }
        } finally { c.disconnect() }
    }

    private fun enc(s: String) = URLEncoder.encode(s, "UTF-8")

    /** Plusieurs tentatives de plus en plus souples : Deezer exact, Deezer avec titre nettoyé, Deezer libre, iTunes. */
    private fun findCover(t: Track): String? {
        val artist = t.artist?.replace("\"", "")?.trim().orEmpty()
        val first = Titles.firstArtist(t.artist).replace("\"", "")
        val title = t.title.replace("\"", "")
        val clean = Titles.clean(t.title).replace("\"", "")
        if (artist.isEmpty()) return null
        deezer("artist:\"$artist\" track:\"$title\"", first, strict = true)?.let { return it }
        deezer("artist:\"$first\" track:\"$clean\"", first, strict = true)?.let { return it }
        deezer("$first $clean", first, strict = false)?.let { return it }
        t.album?.takeIf { it.isNotBlank() }?.let { al ->
            deezer("artist:\"$first\" album:\"${Titles.clean(al).replace("\"", "")}\"", first, strict = true)?.let { return it }
        }
        return itunes("$first $clean", first)
    }

    private fun deezer(q: String, artist: String, strict: Boolean): String? {
        val body = get("https://api.deezer.com/search?limit=5&q=${enc(q)}") ?: return null
        val data = JSONObject(body).optJSONArray("data") ?: return null
        for (i in 0 until data.length()) {
            val o = data.getJSONObject(i)
            val name = o.optJSONObject("artist")?.optString("name").orEmpty()
            // Une recherche exacte fait confiance au premier résultat ; une recherche libre vérifie l'artiste.
            if (!strict && !Titles.sameArtist(artist, name)) continue
            val album = o.optJSONObject("album") ?: continue
            val url = album.optString("cover_xl").ifBlank { album.optString("cover_big") }
            // Deezer renvoie « …/images/cover//1000x1000… » (hash vide) quand il n'a pas de pochette : à ignorer.
            if (url.startsWith("https://") && !url.contains("/images/cover//")) return url
        }
        return null
    }

    private fun itunes(q: String, artist: String): String? {
        val body = get("https://itunes.apple.com/search?media=music&entity=song&limit=5&term=${enc(q)}") ?: return null
        val res = JSONObject(body).optJSONArray("results") ?: return null
        for (i in 0 until res.length()) {
            val o = res.getJSONObject(i)
            if (!Titles.sameArtist(artist, o.optString("artistName"))) continue
            val art = o.optString("artworkUrl100")
            if (art.startsWith("https://")) return art.replace("100x100bb", "600x600bb")
        }
        return null
    }

    private fun bitmap(url: String): Bitmap? {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 8_000
        c.readTimeout = 8_000
        return try {
            val raw = BitmapFactory.decodeStream(c.inputStream) ?: return null
            if (raw.width > 400) Bitmap.createScaledBitmap(raw, 400, 400 * raw.height / raw.width, true) else raw
        } finally { c.disconnect() }
    }

    private fun lyrics(t: Track): Pair<List<com.musiccompagnon.core.LrcLine>, String> {
        val artist = t.artist ?: ""
        val dur = if (t.durationMs > 0) "&duration=${t.durationMs / 1000}" else ""
        val exact = get("https://lrclib.net/api/get?track_name=${enc(t.title)}&artist_name=${enc(artist)}&album_name=${enc(t.album ?: "")}$dur")
        val meta = "${t.title} $artist ${t.album ?: ""}"
        val cands = ArrayList<String>()
        exact?.let { runCatching { JSONObject(it).optString("syncedLyrics") }.getOrNull() }?.takeIf { it.isNotBlank() }?.let { cands += it }
        if (Lrc.wantsMore(cands, meta)) {
            val list = get("https://lrclib.net/api/search?track_name=${enc(t.title)}&artist_name=${enc(artist)}")
                ?: get("https://lrclib.net/api/search?q=${enc("$artist ${t.title}".trim())}")
            if (list != null) runCatching {
                val arr = JSONArray(list)
                for (i in 0 until arr.length()) {
                    val o = arr.getJSONObject(i)
                    val d = o.optDouble("duration", 0.0)
                    if (t.durationMs > 0 && d > 0 && Math.abs(d - t.durationMs / 1000.0) > 3.0) continue
                    o.optString("syncedLyrics").takeIf { it.isNotBlank() }?.let { cands += it }
                }
            }
        }
        val synced = Lrc.pick(cands, meta)
        val lines = Lrc.parse(synced)
        return lines to if (lines.isEmpty()) Tr.t("Pas de paroles synchronisées pour ce morceau") else ""
    }
}
