package com.musiccompagnon.app

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.FileProvider
import com.musiccompagnon.core.Update
import org.json.JSONArray
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.util.concurrent.Executors

/**
 * Mise à jour de l'application depuis les releases GitHub : cherche la dernière release publique qui porte l'APK et son fichier de
 * version, télécharge l'APK, vérifie son empreinte SHA-256, puis ouvre l'installateur d'Android (qui exige la même clé de signature
 * que l'application installée : un APK d'une autre origine est refusé).
 */
object Updater {
    private const val REPO = "Tickjo/music-compagnon"
    private const val CHECK_EVERY_MS = 6L * 60 * 60 * 1000

    class Offer(val meta: Update.Meta, val apkUrl: String)

    var offer by mutableStateOf<Offer?>(null); private set
    /** Message affiché sous le bouton (vérification, erreur, téléchargement…). */
    var message by mutableStateOf(""); private set
    /** 0..1 pendant le téléchargement, -1 sinon. */
    var progress by mutableFloatStateOf(-1f); private set
    var busy by mutableStateOf(false); private set

    private val io = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())

    fun installedCode(context: Context): Int {
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        @Suppress("DEPRECATION") // longVersionCode demande Android 9 ; l'appli supporte Android 8
        return info.versionCode
    }

    fun installedName(context: Context): String =
        runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull().orEmpty()

    /** Vérification automatique : au plus une fois toutes les 6 h ; [force] pour le bouton « Rechercher ». */
    fun check(context: Context, force: Boolean = false) {
        val app = context.applicationContext
        val prefs = Prefs(app)
        if (busy) return
        if (!force && (!prefs.autoUpdate || System.currentTimeMillis() - prefs.lastUpdateCheck < CHECK_EVERY_MS)) return
        busy = true
        if (force) message = Tr.t("Recherche…")
        io.execute {
            val result = runCatching { find(app) }
            main.post {
                busy = false
                prefs.lastUpdateCheck = System.currentTimeMillis()
                result.onSuccess { found ->
                    offer = found?.takeIf { Update.isNewer(installedCode(app), it.meta.versionCode) }
                    message = if (offer != null) "" else if (force) Tr.t("L'application est à jour.") else ""
                }.onFailure { message = if (force) Tr.t("Recherche impossible (réseau ?)") else "" }
            }
        }
    }

    private fun get(url: String): String {
        val c = URL(url).openConnection() as HttpURLConnection
        c.connectTimeout = 8_000
        c.readTimeout = 12_000
        c.setRequestProperty("Accept", "application/vnd.github+json")
        c.setRequestProperty("User-Agent", "music-compagnon-android")
        try {
            if (c.responseCode !in 200..299) error("HTTP ${c.responseCode}")
            return c.inputStream.bufferedReader().use { it.readText() }
        } finally { c.disconnect() }
    }

    private fun find(app: Context): Offer? {
        val releases = JSONArray(get("https://api.github.com/repos/$REPO/releases?per_page=15"))
        for (i in 0 until releases.length()) {
            val r = releases.getJSONObject(i)
            val assets = r.getJSONArray("assets")
            val urls = HashMap<String, String>()
            for (j in 0 until assets.length()) {
                val a = assets.getJSONObject(j)
                urls[a.getString("name")] = a.getString("browser_download_url")
            }
            if (!Update.usable(urls.keys.toList(), r.optBoolean("prerelease"), r.optBoolean("draft"))) continue
            val meta = Update.parseMeta(get(urls.getValue(Update.META_ASSET))) ?: continue
            return Offer(meta, urls.getValue(Update.APK_ASSET))
        }
        return null
    }

    /** Télécharge l'APK proposé, vérifie son empreinte, puis lance l'installation. */
    fun install(context: Context) {
        val app = context.applicationContext
        val o = offer ?: return
        if (busy) return
        // Android demande une autorisation spéciale pour qu'une application en installe une autre (donc elle-même).
        if (!app.packageManager.canRequestPackageInstalls()) {
            message = Tr.t("Autorise l'installation depuis Music Compagnon, puis reviens et appuie de nouveau.")
            app.startActivity(
                Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${app.packageName}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
            return
        }
        busy = true
        progress = 0f
        message = Tr.t("Téléchargement…")
        io.execute {
            val outcome = runCatching { download(app, o) }
            main.post {
                busy = false
                progress = -1f
                outcome.onSuccess { file ->
                    message = Tr.t("Téléchargé : confirme l'installation.")
                    val uri = FileProvider.getUriForFile(app, "${app.packageName}.fileprovider", file)
                    app.startActivity(
                        Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/vnd.android.package-archive")
                            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK),
                    )
                }.onFailure { message = Tr.t("Échec du téléchargement : ") + (it.message ?: "") }
            }
        }
    }

    private fun download(app: Context, o: Offer): File {
        val dir = File(app.cacheDir, "updates").apply { mkdirs(); listFiles()?.forEach { it.delete() } }
        val file = File(dir, "music-compagnon-android.apk")
        val c = URL(o.apkUrl).openConnection() as HttpURLConnection
        c.connectTimeout = 10_000
        c.readTimeout = 20_000
        c.setRequestProperty("User-Agent", "music-compagnon-android")
        try {
            if (c.responseCode !in 200..299) error("HTTP ${c.responseCode}")
            val total = c.contentLengthLong
            val digest = MessageDigest.getInstance("SHA-256")
            var done = 0L
            c.inputStream.use { input ->
                file.outputStream().use { out ->
                    val buf = ByteArray(64 * 1024)
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        out.write(buf, 0, n)
                        digest.update(buf, 0, n)
                        done += n
                        if (total > 0) main.post { progress = (done.toFloat() / total).coerceIn(0f, 1f) }
                    }
                }
            }
            val hex = digest.digest().joinToString("") { "%02x".format(it) }
            if (hex != o.meta.sha256) { file.delete(); error(Tr.t("empreinte incorrecte")) }
        } finally { c.disconnect() }
        return file
    }
}
