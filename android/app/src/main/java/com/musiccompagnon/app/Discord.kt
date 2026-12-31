package com.musiccompagnon.app

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.musiccompagnon.core.PresenceMapper
import com.musiccompagnon.core.RateLimit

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
    var status by mutableStateOf(Tr.t("Désactivé")); private set
    /** Vrai quand le statut est « Prêt » ou « Envoyé » (sert à la couleur de la pastille, indépendamment de la langue). */
    var statusGood by mutableStateOf(false); private set

    private fun st(text: String, good: Boolean = false) { status = text; statusGood = good }
    private val main = Handler(Looper.getMainLooper())
    private var ready = false
    private var shown = false
    private var initFor = 0L

    private val tick = object : Runnable {
        override fun run() {
            if (!ready) return
            runCatching { DiscordNative.nativeTick() }
            refreshLyric()
            val err = runCatching { DiscordNative.nativeLastError() }.getOrDefault("")
            if (err.isNotEmpty()) {
                st(Tr.f("Erreur Discord : {}", err))
                // Discord fermé ou pas encore lancé au moment de l'envoi : sans nouvel essai, le statut restait vide
                // jusqu'au morceau suivant.
                if (shown && SystemClock.elapsedRealtime() - lastSentAt > RETRY_MS) app?.let { sync(it) }
            }
            // 4 fois par seconde seulement quand une ligne de paroles doit suivre la chanson ; sinon une fois par seconde (batterie).
            val fast = shown && app?.let { Prefs(it).lines.usesLyric() } == true
            main.postDelayed(this, if (fast) 250 else 1_000)
        }
    }

    private const val RETRY_MS = 15_000L
    private var activityAttached = false
    /** Vrai quand le SDK a reçu son Activity (ouverture de l'appli, ou passage éclair par [AttachActivity] depuis la tuile). */
    val attached: Boolean get() = activityAttached
    private var lastSent: List<String?> = emptyList()
    private var lastSentAt = 0L
    private var app: Context? = null
    private var ticks = 0

    /** Discord limite les mises à jour de statut (environ 5 par 20 s) : une ligne de paroles ne se renvoie pas plus vite. */
    private val sendTimes = ArrayDeque<Long>()

    /** Appelé toutes les 250 ms : renvoie le statut quand la ligne de parole affichée a changé. */
    private fun refreshLyric() {
        val ctx = app ?: return
        if (!shown) return
        val lines = Prefs(ctx).lines
        if (!lines.usesLyric()) return
        val now = SystemClock.elapsedRealtime()
        if (now < RateLimit.nextAllowed(sendTimes, true)) return
        val model = PresenceMapper.map(NowPlaying.track, NowPlaying.coverUrl, System.currentTimeMillis(), lines, NowPlaying.currentLyric()) ?: return
        if (listOf(model.details, model.state, model.largeText) != lastSent) sync(ctx)
    }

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
        app = context.applicationContext
        val prefs = Prefs(context)
        if (!prefs.discordEnabled) { stop(); st(Tr.t("Désactivé")); return }
        if (!DiscordNative.loaded) { st(Tr.t("SDK Discord non inclus dans cette version de l'appli (voir le README)")); return }
        if (!activityAttached) { st(Tr.t("Ouvre l'appli Music Compagnon une fois après chaque redémarrage du téléphone pour activer Discord")); return }
        val provider = NowPlaying.track?.provider
        if (provider == null) {
            // Rien ne joue : on efface ce qui était affiché.
            if (shown) runCatching { DiscordNative.nativeClear() }
            shown = false
            st(Tr.t("Prêt — rien ne joue"), true)
            return
        }
        val id = prefs.discordId(provider)
        if (id == null) { st(Tr.f("Pas d'identifiant Discord pour {} dans cette version de l'appli", com.musiccompagnon.core.Providers.label(provider))); return }
        if (!ready || initFor != id) {
            // Changement de lecteur : on retire la présence de l'ancienne application Discord avant d'utiliser la nouvelle.
            if (ready && shown) runCatching { DiscordNative.nativeClear() }
            shown = false
            ready = runCatching { DiscordNative.nativeInit(id) }.getOrDefault(false)
            initFor = id
            if (!ready) { st(Tr.t("Le SDK Discord n'a pas pu démarrer")); return }
            main.removeCallbacks(tick)
            main.post(tick)
        }
        val lines = prefs.lines
        val lyric = if (lines.usesLyric()) NowPlaying.currentLyric() else ""
        val model = PresenceMapper.map(NowPlaying.track, NowPlaying.coverUrl, System.currentTimeMillis(), lines, lyric)
        if (model == null) {
            if (shown) runCatching { DiscordNative.nativeClear() }
            shown = false
            st(Tr.t(if (NowPlaying.track == null) "Prêt — rien ne joue" else "Prêt — en pause"), true)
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
        lastSent = listOf(model.details, model.state, model.largeText)
        lastSentAt = SystemClock.elapsedRealtime()
        sendTimes.addLast(lastSentAt)
        while (sendTimes.size > 8) sendTimes.removeFirst()
        st(Tr.f("Envoyé à Discord : {}", model.details), true)
        Link.refreshNotification(context)
    }

    fun stop() {
        if (ready && shown) clearAndFlush()
        shown = false
        ready = false
        main.removeCallbacks(tick)
    }

    /**
     * Retire le statut ET laisse le SDK l'envoyer : nativeClear() ne fait que mettre la demande en file, elle part au tour de
     * boucle suivant (nativeTick). Arrêter la boucle tout de suite après (désactivation depuis la tuile) laissait le statut figé
     * sur Discord ; on fait donc tourner la boucle quelques instants de plus, même si le reste est déjà arrêté.
     */
    private fun clearAndFlush() {
        runCatching { DiscordNative.nativeClear() }
        flush(12)
    }

    private fun flush(left: Int) {
        runCatching { DiscordNative.nativeTick() }
        if (left > 0) main.postDelayed({ flush(left - 1) }, 150)
    }
}
