package com.musiccompagnon.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.Handler
import android.os.Looper
import com.musiccompagnon.core.Lrc
import com.musiccompagnon.core.Track
import org.json.JSONArray
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.util.concurrent.Executors

/** Cherche la pochette (Deezer) et les paroles synchronisées (LRCLIB) d'un morceau, sans compte ni clé. */
object Enrich {
    private val io = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())
    @Volatile private var latest: Track? = null

    fun load(context: Context, t: Track) {
        latest = t
        io.execute {
            if (!t.sameSong(latest)) return@execute
            val url = t.cover?.takeIf { it.startsWith("https://") } ?: runCatching { deezerCover(t) }.getOrNull()
            val bmp = url?.let { runCatching { bitmap(it) }.getOrNull() }
            main.post { NowPlaying.setEnriched(t, url, bmp) }
            if (!t.sameSong(latest)) return@execute
            val (lines, status) = runCatching { lyrics(t) }.getOrElse { emptyList<com.musiccompagnon.core.LrcLine>() to "Paroles indisponibles (réseau ?)" }
            main.post { NowPlaying.setLyrics(t, lines, status) }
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

    private fun deezerCover(t: Track): String? {
        val artist = t.artist?.replace("\"", "") ?: return null
        val q = "artist:\"$artist\" track:\"${t.title.replace("\"", "")}\""
        val body = get("https://api.deezer.com/search?limit=1&q=${enc(q)}") ?: return null
        val data = JSONObject(body).optJSONArray("data") ?: return null
        if (data.length() == 0) return null
        val album = data.getJSONObject(0).optJSONObject("album") ?: return null
        return album.optString("cover_xl").ifBlank { album.optString("cover_big") }.takeIf { it.startsWith("https://") }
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
        var synced = exact?.let { runCatching { JSONObject(it).optString("syncedLyrics") }.getOrNull() }
        if (synced.isNullOrBlank()) {
            val list = get("https://lrclib.net/api/search?q=${enc("$artist ${t.title}".trim())}")
            if (list != null) {
                val arr = JSONArray(list)
                for (i in 0 until arr.length()) {
                    val s = arr.getJSONObject(i).optString("syncedLyrics")
                    if (s.isNotBlank()) { synced = s; break }
                }
            }
        }
        val lines = Lrc.parse(synced)
        return lines to if (lines.isEmpty()) "Pas de paroles synchronisées pour ce morceau" else ""
    }
}
