package com.musiccompagnon.app

import android.content.Context
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.musiccompagnon.core.PresenceMapper

/** Pont JNI vers le SDK officiel Discord Social SDK (voir cpp/discord_jni.cpp). N'existe que si le SDK a été ajouté au projet. */
object DiscordNative {
    val loaded: Boolean = try { System.loadLibrary("mcdiscord"); true } catch (_: Throwable) { false }

    @JvmStatic external fun nativeInit(appId: Long): Boolean
    @JvmStatic external fun nativeUpdate(name: ByteArray, details: ByteArray, state: ByteArray, image: ByteArray?, imageText: ByteArray?, startMs: Long, endMs: Long)
    @JvmStatic external fun nativeClear()
    @JvmStatic external fun nativeTick()
    @JvmStatic external fun nativeLastError(): String
}

/** Statut Discord de l'utilisateur, publié depuis le téléphone (aucun PC impliqué). */
object Discord {
    var status by mutableStateOf("Désactivé"); private set
    private val main = Handler(Looper.getMainLooper())
    private var ready = false
    private var shown = false
    private var initFor = 0L

    private val tick = object : Runnable {
        override fun run() {
            if (!ready) return
            runCatching { DiscordNative.nativeTick() }
            val err = runCatching { DiscordNative.nativeLastError() }.getOrDefault("")
            if (err.isNotEmpty()) status = "Erreur Discord : $err"
            main.postDelayed(this, 250)
        }
    }

    private var activityAttached = false

    /**
     * Le SDK Android a besoin d'une Activity (DiscordSocialSdkInit.setEngineActivity) avant tout usage. Appelé à l'ouverture de l'appli.
     * Par réflexion pour que l'appli se compile aussi sans le SDK.
     */
    fun attachActivity(activity: android.app.Activity) {
        if (!DiscordNative.loaded) return
        activityAttached = runCatching {
            Class.forName("com.discord.socialsdk.DiscordSocialSdkInit")
                .getMethod("setEngineActivity", android.app.Activity::class.java)
                .invoke(null, activity)
            true
        }.getOrDefault(false)
        sync(activity)
    }

    fun sync(context: Context) {
        val prefs = Prefs(context)
        if (!prefs.discordEnabled) { stop(); status = "Désactivé"; return }
        if (!DiscordNative.loaded) { status = "SDK Discord non inclus dans cette version de l'appli (voir le README)"; return }
        if (!activityAttached) { status = "Ouvre l'appli Music Compagnon une fois après chaque redémarrage du téléphone pour activer Discord"; return }
        val provider = NowPlaying.track?.provider
        if (provider == null) {
            // Rien ne joue : on efface ce qui était affiché.
            if (shown) runCatching { DiscordNative.nativeClear() }
            shown = false
            status = "Prêt — rien ne joue"
            return
        }
        val id = prefs.discordId(provider)
        if (id == null) { status = "Pas d'identifiant Discord pour ${com.musiccompagnon.core.Providers.label(provider)} dans cette version de l'appli"; return }
        if (!ready || initFor != id) {
            // Changement de lecteur : on retire la présence de l'ancienne application Discord avant d'utiliser la nouvelle.
            if (ready && shown) runCatching { DiscordNative.nativeClear() }
            shown = false
            ready = runCatching { DiscordNative.nativeInit(id) }.getOrDefault(false)
            initFor = id
            if (!ready) { status = "Le SDK Discord n'a pas pu démarrer"; return }
            main.removeCallbacks(tick)
            main.post(tick)
        }
        val model = PresenceMapper.map(NowPlaying.track, NowPlaying.coverUrl, System.currentTimeMillis())
        if (model == null) {
            if (shown) runCatching { DiscordNative.nativeClear() }
            shown = false
            status = if (NowPlaying.track == null) "Prêt — rien ne joue" else "Prêt — en pause"
            return
        }
        val name = com.musiccompagnon.core.Providers.label(NowPlaying.track?.provider ?: "")
        val u = Charsets.UTF_8
        runCatching {
            DiscordNative.nativeUpdate(
                name.toByteArray(u), model.details.toByteArray(u), model.state.toByteArray(u),
                model.largeImage?.toByteArray(u), model.largeText?.toByteArray(u), model.startMs, model.endMs ?: 0L,
            )
        }
        shown = true
        status = "Envoyé à Discord : ${model.details}"
    }

    fun stop() {
        if (ready && shown) runCatching { DiscordNative.nativeClear() }
        shown = false
        ready = false
        main.removeCallbacks(tick)
    }
}
