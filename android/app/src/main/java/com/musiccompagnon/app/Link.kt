package com.musiccompagnon.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.os.Build
import android.os.IBinder
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat

/**
 * Le « lien Discord » : activé ou non, avec une notification persistante tant qu'il est actif, et une tuile
 * des réglages rapides pour le basculer d'un geste (Android n'autorise pas une icône cliquable dans la barre d'état :
 * la tuile et le bouton de la notification en sont l'équivalent standard).
 */
object Link {
    const val CHANNEL = "discord_link"
    const val NOTIF_ID = 41
    const val ACTION_TOGGLE = "com.musiccompagnon.app.TOGGLE_DISCORD"

    fun enabled(context: Context) = Prefs(context).discordEnabled

    fun setEnabled(context: Context, on: Boolean) {
        Prefs(context).discordEnabled = on
        Discord.sync(context)
        refresh(context)
        if (on) MusicListenerService.kick(context) // détecte aussi le morceau DÉJÀ en cours, sans attendre que l'appli soit ouverte
    }

    /** Aligne la notification et la tuile sur l'état actuel. */
    fun refresh(context: Context) {
        val app = context.applicationContext
        if (enabled(app)) {
            MusicListenerService.ensureBound(app)
            if (Prefs(app).batterySaver && !MusicListenerService.hasPlayer()) {
                // Aucun lecteur : on libère le service au premier plan et la notification. La lecture des sessions reste active
                // (elle ne consomme rien tant qu'aucune session ne change) et les remet en route dès qu'un lecteur démarre.
                app.stopService(Intent(app, PresenceService::class.java))
                app.getSystemService(NotificationManager::class.java).cancel(NOTIF_ID)
                MusicTileService.refresh(app)
                return
            }
            try {
                app.startForegroundService(Intent(app, PresenceService::class.java))
            } catch (_: Exception) {
                // Android refuse parfois de démarrer un service au premier plan depuis l'arrière-plan : on se contente alors
                // d'une notification ordinaire, que l'ouverture de l'appli ou la tuile transformeront en service ensuite.
                notify(app, build(app))
            }
        } else {
            MusicListenerService.release()
            app.stopService(Intent(app, PresenceService::class.java))
            app.getSystemService(NotificationManager::class.java).cancel(NOTIF_ID)
            if (MusicListenerService.uiVisible) MusicListenerService.ensureBound(app)
        }
        MusicTileService.refresh(app)
    }

    /** Met à jour le texte de la notification (morceau affiché sur Discord) sans la recréer. */
    fun refreshNotification(context: Context) {
        val app = context.applicationContext
        if (!enabled(app)) return
        if (Prefs(app).batterySaver && !MusicListenerService.hasPlayer()) return
        notify(app, build(app))
    }

    private fun notify(app: Context, n: Notification) {
        try { app.getSystemService(NotificationManager::class.java).notify(NOTIF_ID, n) } catch (_: SecurityException) {}
    }

    fun build(app: Context): Notification {
        val nm = app.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL, Tr.t("Lien Discord"), NotificationManager.IMPORTANCE_LOW).apply {
                description = Tr.t("Reste affichée tant que ta musique est partagée sur Discord.")
                setShowBadge(false)
            },
        )
        val open = PendingIntent.getActivity(app, 0, Intent(app, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val off = PendingIntent.getBroadcast(
            app, 1, Intent(app, ToggleReceiver::class.java).setAction(ACTION_TOGGLE).putExtra("on", false),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val t = NowPlaying.track
        val text = when {
            t != null && t.playing -> "${t.title}${t.artist?.let { " — $it" } ?: ""}"
            else -> Tr.t("Prêt : lance un morceau dans Deezer ou Spotify")
        }
        return NotificationCompat.Builder(app, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat)
            .setContentTitle(Tr.t("Statut Discord activé"))
            .setContentText(text)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setContentIntent(open)
            .addAction(0, Tr.t("Désactiver"), off)
            .build()
    }
}

/** Service au premier plan : sa seule raison d'être est de garder la notification et le lien actifs. */
class PresenceService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (!Link.enabled(this)) { stopSelf(); return START_NOT_STICKY }
        val type = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0
        try {
            ServiceCompat.startForeground(this, Link.NOTIF_ID, Link.build(this), type)
        } catch (_: Exception) {
            stopSelf()
        }
        return START_STICKY
    }
}

/** Bouton « Désactiver » de la notification. */
class ToggleReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Link.ACTION_TOGGLE) return
        NowPlaying.init(context)
        Link.setEnabled(context, intent.getBooleanExtra("on", false))
    }
}

/** Tuile des réglages rapides : active / désactive le statut Discord. */
class MusicTileService : TileService() {
    override fun onStartListening() { paint(this) }

    override fun onClick() {
        NowPlaying.init(this)
        val turnOn = !Link.enabled(this)
        Link.setEnabled(this, turnOn)
        paint(this)
        // Le SDK Discord exige une Activity : sans elle (appli pas ouverte depuis le démarrage du téléphone), le statut n'est pas
        // publié avant que tu ouvres l'appli. On passe donc un instant par une activité invisible qui la lui donne.
        if (turnOn && DiscordNative.loaded && !Discord.attached) {
            val intent = Intent(this, AttachActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            try {
                if (Build.VERSION.SDK_INT >= 34) {
                    startActivityAndCollapse(PendingIntent.getActivity(this, 2, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
                } else {
                    @Suppress("DEPRECATION") startActivityAndCollapse(intent)
                }
            } catch (_: Exception) { /* au pire, le statut attendra l'ouverture de l'appli */ }
        }
    }

    private fun paint(context: Context) {
        val tile = qsTile ?: return
        val on = Link.enabled(context)
        tile.label = Tr.t("Statut Discord")
        tile.state = if (on) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        if (Build.VERSION.SDK_INT >= 29) tile.subtitle = if (on) Tr.t("Activé") else Tr.t("Désactivé")
        tile.icon = Icon.createWithResource(context, R.drawable.ic_stat)
        tile.updateTile()
    }

    companion object {
        fun refresh(context: Context) {
            try { requestListeningState(context, ComponentName(context, MusicTileService::class.java)) } catch (_: Exception) {}
        }
    }
}

/** Activité invisible lancée par la tuile : elle donne au SDK Discord l'Activity qu'il exige, puis se ferme aussitôt. */
class AttachActivity : android.app.Activity() {
    override fun onCreate(savedInstanceState: android.os.Bundle?) {
        super.onCreate(savedInstanceState)
        NowPlaying.init(this)
        Discord.attachActivity(this)
        // laisse au SDK le temps de s'accrocher avant de fermer
        window.decorView.postDelayed({ finish() }, 700)
    }
}
