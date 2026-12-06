package com.musiccompagnon.app

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.app.NotificationManagerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import com.musiccompagnon.core.Lrc
import com.musiccompagnon.core.Providers
import kotlinx.coroutines.delay

private val Violet = Color(0xFFA238FF)
private val Night = Color(0xFF130F1E)
private val CardColor = Color(0xFF211A33)
private val Dim = Color(0xFFA9A3BD)
private val Good = Color(0xFF48C774)
private val Warn = Color(0xFFF5A623)

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        NowPlaying.init(this)
        Discord.attachActivity(this)
        setContent {
            MaterialTheme(
                colorScheme = darkColorScheme(
                    primary = Violet, background = Night, surface = CardColor,
                    onSurface = Color.White, onBackground = Color.White,
                ),
            ) {
                Surface(modifier = Modifier.fillMaxSize(), color = Night) { Screen() }
            }
        }
    }
}

/** Chaque bloc apparaît en fondu en glissant légèrement, l'un après l'autre. */
@Composable
private fun Appear(index: Int, content: @Composable () -> Unit) {
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { delay(index * 90L); shown = true }
    AnimatedVisibility(
        visible = shown,
        enter = fadeIn(tween(450)) + slideInVertically(animationSpec = tween(450), initialOffsetY = { it / 6 }),
    ) { content() }
}

@Composable
private fun Screen() {
    val context = LocalContext.current
    val prefs = remember { Prefs(context) }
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
    // Fait avancer la barre de progression et la parole en cours.
    LaunchedEffect(Unit) { while (true) { delay(400); tick = System.currentTimeMillis() } }
    @Suppress("UNUSED_VARIABLE") val unused = tick

    // Toute l'interface se teinte de la couleur de la pochette, en fondu.
    val accent by animateColorAsState(
        targetValue = NowPlaying.accent?.let { Color(it) } ?: Violet,
        animationSpec = tween(700),
        label = "accent",
    )

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Brush.verticalGradient(listOf(accent.copy(alpha = 0.38f), Night, Night))),
    ) {
        Column(
            modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 18.dp, vertical = 28.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Appear(0) {
                Column {
                    Text("Music", fontSize = 30.sp, fontWeight = FontWeight.Bold, color = Color.White)
                    Text("Compagnon", fontSize = 30.sp, fontWeight = FontWeight.Bold, color = accent)
                }
            }

            // Accès à accorder : n'apparaît que s'il manque quelque chose, et disparaît en douceur une fois fait.
            AnimatedVisibility(visible = !listenerOn, enter = fadeIn() , exit = fadeOut(tween(300))) {
                SectionCard(accent) {
                    Text("Autoriser la lecture de la musique", fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
                    Spacer(Modifier.height(6.dp))
                    Text(
                        "Android demande l'accès aux notifications pour voir ce que joue Deezer ou Spotify. Aucune notification n'est lue.",
                        color = Dim, fontSize = 13.sp,
                    )
                    Spacer(Modifier.height(12.dp))
                    Button(
                        onClick = { context.startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)) },
                        colors = ButtonDefaults.buttonColors(containerColor = accent),
                        shape = RoundedCornerShape(14.dp),
                    ) { Text("Autoriser l'accès") }
                }
            }

            Appear(1) { PlayerCard(accent) }

            Appear(2) {
                SectionCard(accent) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text("Statut Discord", fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
                            Text("Affiche ta musique sur ton profil, depuis ce téléphone.", color = Dim, fontSize = 13.sp)
                        }
                        Switch(
                            checked = discordOn,
                            onCheckedChange = { discordOn = it; prefs.discordEnabled = it; Discord.sync(context) },
                            colors = SwitchDefaults.colors(checkedTrackColor = accent),
                        )
                    }
                    Spacer(Modifier.height(10.dp))
                    StatusPill(Discord.status, if (!discordOn) Dim else if (Discord.status.startsWith("Envoy") || Discord.status.startsWith("Prêt")) Good else Warn)
                    Text("L'application Discord doit être installée et connectée sur ce téléphone.", color = Dim, fontSize = 12.sp, modifier = Modifier.padding(top = 8.dp))
                }
            }

            Appear(3) {
                SectionCard(accent) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text("Overlay flottant", fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
                            Text("Pochette, paroles et contrôles par-dessus les autres applis. Déplace-le au doigt.", color = Dim, fontSize = 13.sp)
                        }
                        Switch(
                            checked = overlayOn,
                            enabled = canDraw,
                            onCheckedChange = {
                                overlayOn = it; prefs.overlayEnabled = it
                                if (it) OverlayService.start(context) else OverlayService.stop(context)
                            },
                            colors = SwitchDefaults.colors(checkedTrackColor = accent),
                        )
                    }
                    AnimatedVisibility(visible = !canDraw) {
                        Column {
                            Spacer(Modifier.height(10.dp))
                            Button(
                                onClick = { context.startActivity(Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:${context.packageName}"))) },
                                colors = ButtonDefaults.buttonColors(containerColor = accent),
                                shape = RoundedCornerShape(14.dp),
                            ) { Text("Autoriser l'affichage par-dessus") }
                        }
                    }
                }
            }

            Text(
                "Si l'affichage s'arrête écran éteint, retire Music Compagnon des optimisations de batterie dans les réglages d'Android.",
                color = Dim, fontSize = 12.sp, modifier = Modifier.padding(horizontal = 4.dp),
            )
        }
    }
}

@Composable
private fun SectionCard(accent: Color, content: @Composable () -> Unit) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(22.dp),
        colors = CardDefaults.cardColors(containerColor = CardColor),
    ) { Column(Modifier.padding(18.dp)) { content() } }
}

/** Petite pastille d'état : le point et le texte changent de couleur en fondu. */
@Composable
private fun StatusPill(text: String, color: Color) {
    val c by animateColorAsState(color, tween(400), label = "pill")
    Row(
        modifier = Modifier.clip(RoundedCornerShape(50)).background(c.copy(alpha = 0.14f)).padding(horizontal = 12.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(8.dp).clip(CircleShape).background(c))
        Spacer(Modifier.width(8.dp))
        Text(text, color = c, fontSize = 12.5.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun PlayerCard(accent: Color) {
    val track = NowPlaying.track
    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(26.dp),
        colors = CardDefaults.cardColors(containerColor = CardColor),
    ) {
        Column(Modifier.padding(20.dp)) {
            if (track == null) {
                Text("Rien ne joue", fontWeight = FontWeight.SemiBold, fontSize = 18.sp)
                Text("Lance un morceau dans Deezer ou Spotify.", color = Dim, fontSize = 13.sp, modifier = Modifier.padding(top = 4.dp))
                Text(
                    "Diagnostic : accès " + (if (NowPlaying.listening) "actif" else "inactif") +
                        " · sessions vues : " + NowPlaying.seenSessions.ifBlank { "aucune" },
                    color = Dim, fontSize = 11.sp, modifier = Modifier.padding(top = 8.dp),
                )
                return@Column
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Cover(playing = track.playing)
                Spacer(Modifier.width(16.dp))
                AnimatedContent(
                    targetState = track.title + "\u0000" + (track.artist ?: ""),
                    transitionSpec = { fadeIn(tween(350)) togetherWith fadeOut(tween(200)) },
                    label = "titles",
                    modifier = Modifier.weight(1f),
                ) {
                    Column {
                        Text(track.title, fontSize = 20.sp, fontWeight = FontWeight.Bold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        Text(track.artist ?: Providers.label(track.provider), color = Dim, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Text(Providers.label(track.provider) + if (track.playing) "" else " · en pause", color = accent, fontSize = 12.sp, modifier = Modifier.padding(top = 4.dp))
                    }
                }
            }

            Spacer(Modifier.height(18.dp))
            Progress(accent, track.durationMs)

            Spacer(Modifier.height(8.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
                SkipButton(forward = false) { NowPlaying.previous() }
                Spacer(Modifier.width(22.dp))
                PlayPauseButton(playing = track.playing, accent = accent) { NowPlaying.playPause() }
                Spacer(Modifier.width(22.dp))
                SkipButton(forward = true) { NowPlaying.next() }
            }

            Spacer(Modifier.height(14.dp))
            Lyrics(accent)
        }
    }
}

@Composable
private fun Cover(playing: Boolean) {
    // La pochette « respire » légèrement : plus grande en lecture, un peu réduite en pause.
    val scale by animateFloatAsState(if (playing) 1f else 0.92f, spring(dampingRatio = Spring.DampingRatioMediumBouncy), label = "coverScale")
    Crossfade(targetState = NowPlaying.cover, animationSpec = tween(450), label = "cover") { bmp ->
        val shape = RoundedCornerShape(20.dp)
        val mod = Modifier.size(104.dp).graphicsLayer { scaleX = scale; scaleY = scale }.clip(shape)
        if (bmp != null) {
            Image(bmp.asImageBitmap(), contentDescription = "Pochette", contentScale = ContentScale.Crop, modifier = mod)
        } else {
            Box(mod.background(Color(0xFF2D2445)), contentAlignment = Alignment.Center) { Text("♪", fontSize = 40.sp, color = Dim) }
        }
    }
}

@Composable
private fun Progress(accent: Color, durationMs: Long) {
    val pos = NowPlaying.positionMs()
    val frac = if (durationMs > 0) (pos.toFloat() / durationMs).coerceIn(0f, 1f) else 0f
    val animated by animateFloatAsState(frac, tween(400, easing = LinearEasing), label = "progress")
    LinearProgressIndicator(
        progress = { animated },
        modifier = Modifier.fillMaxWidth().height(6.dp).clip(RoundedCornerShape(3.dp)),
        color = accent,
        trackColor = Color.White.copy(alpha = 0.12f),
    )
    Row(Modifier.fillMaxWidth().padding(top = 6.dp), horizontalArrangement = Arrangement.SpaceBetween) {
        Text(clock(pos), color = Dim, fontSize = 12.sp)
        Text(if (durationMs > 0) clock(durationMs) else "", color = Dim, fontSize = 12.sp)
    }
}

private fun clock(ms: Long): String {
    val s = (ms / 1000).coerceAtLeast(0)
    return "%d:%02d".format(s / 60, s % 60)
}

@Composable
private fun PlayPauseButton(playing: Boolean, accent: Color, onClick: () -> Unit) {
    val morph by animateFloatAsState(if (playing) 1f else 0f, tween(260), label = "playPause")
    Box(
        modifier = Modifier.size(68.dp).clip(CircleShape).background(accent).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Canvas(Modifier.size(28.dp)) {
            val w = size.width
            val h = size.height
            // lecture : triangle qui s'efface ; pause : deux barres qui apparaissent
            val tri = Path().apply { moveTo(w * 0.2f, 0f); lineTo(w, h / 2); lineTo(w * 0.2f, h); close() }
            drawPath(tri, Color.White, alpha = 1f - morph)
            val bw = w * 0.26f
            drawRect(Color.White, topLeft = Offset(w * 0.12f, 0f), size = Size(bw, h), alpha = morph)
            drawRect(Color.White, topLeft = Offset(w - w * 0.12f - bw, 0f), size = Size(bw, h), alpha = morph)
        }
    }
}

@Composable
private fun SkipButton(forward: Boolean, onClick: () -> Unit) {
    Box(
        modifier = Modifier.size(48.dp).clip(CircleShape).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Canvas(Modifier.size(22.dp)) {
            val w = size.width
            val h = size.height
            val tri = Path().apply {
                if (forward) { moveTo(0f, 0f); lineTo(w * 0.8f, h / 2); lineTo(0f, h) }
                else { moveTo(w, 0f); lineTo(w * 0.2f, h / 2); lineTo(w, h) }
                close()
            }
            drawPath(tri, Color.White)
            val bar = w * 0.16f
            drawRect(Color.White, topLeft = Offset(if (forward) w - bar else 0f, 0f), size = Size(bar, h))
        }
    }
}

@Composable
private fun Lyrics(accent: Color) {
    val lines = NowPlaying.lyrics
    if (lines.isEmpty()) {
        val status = NowPlaying.lyricsStatus
        AnimatedVisibility(visible = status.isNotBlank()) { Text(status, color = Dim, fontSize = 12.sp) }
        return
    }
    val index = Lrc.indexAt(lines, NowPlaying.positionMs())
    // À chaque changement de ligne, le bloc se renouvelle en fondu avec un petit glissement vers le haut.
    AnimatedContent(
        targetState = index,
        transitionSpec = {
            (fadeIn(tween(280)) + slideInVertically(animationSpec = tween(280), initialOffsetY = { it / 5 })) togetherWith fadeOut(tween(160))
        },
        label = "lyrics",
    ) { i ->
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            for (k in (i - 1)..(i + 2)) {
                val l = lines.getOrNull(k) ?: continue
                val current = k == i
                Text(
                    l.text.ifBlank { "♪" },
                    fontSize = if (current) 20.sp else 15.sp,
                    fontWeight = if (current) FontWeight.Bold else FontWeight.Normal,
                    color = if (current) accent else Dim.copy(alpha = 0.7f),
                )
            }
        }
    }
}

private fun isListenerEnabled(context: Context): Boolean =
    NotificationManagerCompat.getEnabledListenerPackages(context).contains(context.packageName)
