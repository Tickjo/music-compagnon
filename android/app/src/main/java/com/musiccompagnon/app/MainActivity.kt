package com.musiccompagnon.app

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.core.app.NotificationManagerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.compose.ui.platform.LocalLifecycleOwner
import com.musiccompagnon.core.Lrc
import com.musiccompagnon.core.Providers
import kotlinx.coroutines.delay

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        NowPlaying.init(this)
        setContent {
            MaterialTheme(colorScheme = darkColorScheme()) {
                Surface(modifier = Modifier.fillMaxSize()) { Screen() }
            }
        }
    }
}

@Composable
private fun Screen() {
    val context = LocalContext.current
    val prefs = remember { Prefs(context) }
    var appId by remember { mutableStateOf(prefs.discordAppId) }
    var discordOn by remember { mutableStateOf(prefs.discordEnabled) }
    var overlayOn by remember { mutableStateOf(prefs.overlayEnabled) }
    var listenerOn by remember { mutableStateOf(isListenerEnabled(context)) }
    var canDraw by remember { mutableStateOf(OverlayService.canDraw(context)) }
    var tick by remember { mutableLongStateOf(0L) }

    // Les accès se règlent dans Android : on relit leur état au retour dans l'application.
    val owner = LocalLifecycleOwner.current
    DisposableEffect(owner) {
        val obs = LifecycleEventObserver { _, e ->
            if (e == Lifecycle.Event.ON_RESUME) {
                listenerOn = isListenerEnabled(context)
                canDraw = OverlayService.canDraw(context)
                if (prefs.overlayEnabled && canDraw) OverlayService.start(context)
            }
        }
        owner.lifecycle.addObserver(obs)
        onDispose { owner.lifecycle.removeObserver(obs) }
    }
    // Fait avancer la parole en cours.
    LaunchedEffect(Unit) { while (true) { delay(400); tick = System.currentTimeMillis() } }

    val track = NowPlaying.track
    @Suppress("UNUSED_VARIABLE") val unused = tick

    Column(
        modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Text("Music Compagnon", style = MaterialTheme.typography.headlineSmall)

        if (!listenerOn) {
            Text("Pour lire Deezer et Spotify, Android demande l'accès aux notifications (aucune notification n'est lue).")
            Button(onClick = { context.startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)) }) { Text("Autoriser l'accès") }
        }

        // ── En cours de lecture ──
        if (track == null) {
            Text("Rien ne joue (Deezer ou Spotify).")
        } else {
            Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
                val bmp = NowPlaying.cover
                if (bmp != null) Image(bmp.asImageBitmap(), contentDescription = "Pochette", modifier = Modifier.size(110.dp))
                Column {
                    Text(track.title, style = MaterialTheme.typography.titleMedium)
                    Text(track.artist ?: Providers.label(track.provider))
                    Text(Providers.label(track.provider) + if (track.playing) "" else " · pause", style = MaterialTheme.typography.bodySmall)
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedButton(onClick = { NowPlaying.previous() }) { Text("⏮") }
                Button(onClick = { NowPlaying.playPause() }) { Text(if (track.playing) "⏸ Pause" else "▶ Lecture") }
                OutlinedButton(onClick = { NowPlaying.next() }) { Text("⏭") }
            }
            val lines = NowPlaying.lyrics
            if (lines.isEmpty()) {
                Text(NowPlaying.lyricsStatus, style = MaterialTheme.typography.bodySmall)
            } else {
                val i = Lrc.indexAt(lines, NowPlaying.positionMs())
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    for (k in (i - 1)..(i + 2)) {
                        val l = lines.getOrNull(k) ?: continue
                        Text(
                            l.text.ifBlank { "♪" },
                            style = if (k == i) MaterialTheme.typography.titleMedium else MaterialTheme.typography.bodyMedium,
                            color = if (k == i) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }

        // ── Discord ──
        Text("Statut Discord", style = MaterialTheme.typography.titleMedium)
        Text(
            "Publié directement depuis ce téléphone avec le SDK officiel de Discord. Il faut l'application Discord installée et connectée sur ce téléphone, " +
                "et l'identifiant d'une application créée sur discord.com/developers.",
            style = MaterialTheme.typography.bodySmall,
        )
        OutlinedTextField(
            value = appId,
            onValueChange = { appId = it.filter(Char::isDigit); prefs.discordAppId = appId; Discord.sync(context) },
            label = { Text("Identifiant d'application Discord") },
            singleLine = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
            modifier = Modifier.fillMaxWidth(),
        )
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Switch(checked = discordOn, onCheckedChange = { discordOn = it; prefs.discordEnabled = it; Discord.sync(context) })
            Text("Afficher ma musique sur Discord")
        }
        Text(Discord.status, style = MaterialTheme.typography.bodySmall)

        // ── Overlay flottant ──
        Text("Overlay flottant", style = MaterialTheme.typography.titleMedium)
        Text("Petite fenêtre par-dessus les autres applications : pochette, paroles et contrôles. Déplace-la au doigt.", style = MaterialTheme.typography.bodySmall)
        if (!canDraw) {
            Button(onClick = {
                context.startActivity(Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:${context.packageName}")))
            }) { Text("Autoriser l'affichage par-dessus les autres applis") }
        }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Switch(
                checked = overlayOn,
                enabled = canDraw,
                onCheckedChange = {
                    overlayOn = it; prefs.overlayEnabled = it
                    if (it) OverlayService.start(context) else OverlayService.stop(context)
                },
            )
            Text("Afficher l'overlay")
        }

        Text(
            "Si l'affichage s'arrête écran éteint, retire Music Compagnon des optimisations de batterie dans les réglages d'Android.",
            style = MaterialTheme.typography.bodySmall,
        )
    }
}

private fun isListenerEnabled(context: android.content.Context): Boolean =
    NotificationManagerCompat.getEnabledListenerPackages(context).contains(context.packageName)
