package com.musiccompagnon.app

import android.content.Context
import android.content.Intent
import android.Manifest
import android.app.StatusBarManager
import android.content.ComponentName
import android.content.pm.PackageManager
import android.graphics.drawable.Icon
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.horizontalScroll
import androidx.compose.material3.AssistChip
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.TextButton
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.AssistChipDefaults
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.ui.focus.onFocusChanged
import androidx.core.content.ContextCompat
import com.musiccompagnon.core.LineTemplates
import com.musiccompagnon.core.PresenceMapper
import com.musiccompagnon.core.Template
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
    var listenerOn by remember { mutableStateOf(isListenerEnabled(context)) }

    // Android 13+ : la notification persistante demande une autorisation.
    val askNotif = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { Link.refresh(context) }
    LaunchedEffect(Unit) {
        if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            askNotif.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    // Les accès se règlent dans Android : on relit leur état au retour dans l'application.
    val owner = LocalLifecycleOwner.current
    DisposableEffect(owner) {
        val obs = LifecycleEventObserver { _, e ->
            if (e == Lifecycle.Event.ON_RESUME) {
                listenerOn = isListenerEnabled(context)
                discordOn = prefs.discordEnabled
                Link.refresh(context)
            }
        }
        owner.lifecycle.addObserver(obs)
        onDispose { owner.lifecycle.removeObserver(obs) }
    }
    // Fait avancer la barre de progression et la parole en cours.
    // L'horloge est un état lu par la barre et par les paroles elles-mêmes : seules elles se redessinent (les autres éléments sont ignorés).
    LaunchedEffect(Unit) { while (true) { delay(400); NowPlaying.clock = System.currentTimeMillis() } }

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
                    Text(Tr.t("Autoriser la lecture de la musique"), fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
                    Spacer(Modifier.height(6.dp))
                    Text(
                        Tr.t("Android demande l'accès aux notifications pour voir ce que joue Deezer ou Spotify. Aucune notification n'est lue."),
                        color = Dim, fontSize = 13.sp,
                    )
                    Spacer(Modifier.height(12.dp))
                    Button(
                        onClick = { context.startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)) },
                        colors = ButtonDefaults.buttonColors(containerColor = accent),
                        shape = RoundedCornerShape(14.dp),
                    ) { Text(Tr.t("Autoriser l'accès")) }
                }
            }

            Appear(1) { PlayerCard(accent) }

            Appear(2) {
                SectionCard(accent) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(Tr.t("Statut Discord"), fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
                            Text(Tr.t("Affiche ta musique sur ton profil, depuis ce téléphone."), color = Dim, fontSize = 13.sp)
                        }
                        Switch(
                            checked = discordOn,
                            onCheckedChange = { discordOn = it; Link.setEnabled(context, it) },
                            colors = SwitchDefaults.colors(checkedTrackColor = accent),
                        )
                    }
                    Spacer(Modifier.height(10.dp))
                    StatusPill(Discord.status, if (!discordOn) Dim else if (Discord.statusGood) Good else Warn)
                    Text(Tr.t("L'application Discord doit être installée et connectée sur ce téléphone."), color = Dim, fontSize = 12.sp, modifier = Modifier.padding(top = 8.dp))
                }
            }

            Appear(3) { LinesCard(accent) }

            Appear(4) { TileCard(accent) }

            Appear(5) { BatteryCard(accent) }

            Appear(6) { UpdateCard(accent) }

            Text(
                Tr.t("Si le statut s'arrête écran éteint, retire Music Compagnon des optimisations de batterie dans les réglages d'Android."),
                color = Dim, fontSize = 12.sp, modifier = Modifier.padding(horizontal = 4.dp),
            )
        }
    }
}

/** Choix de ce qui s'affiche sur chaque ligne du statut Discord, avec un aperçu en direct. */
@Composable
private fun LinesCard(accent: Color) {
    val context = LocalContext.current
    val prefs = remember { Prefs(context) }
    val start = remember { prefs.lines }
    var details by remember { mutableStateOf(start.details) }
    var state by remember { mutableStateOf(start.state) }
    var tooltip by remember { mutableStateOf(start.tooltip) }
    var focused by remember { mutableIntStateOf(0) }
    val current = LineTemplates(details, state, tooltip)

    // On enregistre et on renvoie le statut une fois la saisie terminée (pas à chaque lettre).
    LaunchedEffect(current) {
        if (current == prefs.lines) return@LaunchedEffect
        delay(700)
        prefs.lines = current
        Discord.sync(context)
    }

    val sample = com.musiccompagnon.core.Track("deezer", Tr.t("Titre du morceau"), Tr.t("Artiste"), Tr.t("Album"), null, true, 30_000, 200_000)
    val shown = NowPlaying.track?.takeIf { it.playing } ?: sample
    val lyric = if (current.usesLyric()) (NowPlaying.currentLyric().ifBlank { if (NowPlaying.track == null) Tr.t("Les paroles défilent ici") else "" }) else ""
    val preview = PresenceMapper.map(shown, null, System.currentTimeMillis(), current, lyric)

    SectionCard(accent) {
        Text(Tr.t("Affichage du statut"), fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
        Text(Tr.t("Choisis ce qui s'affiche sur chaque ligne. Touche une variable pour l'ajouter."), color = Dim, fontSize = 13.sp)
        Spacer(Modifier.height(12.dp))
        LineField("Ligne 1", details, 0, accent, { details = it }) { focused = 0 }
        Spacer(Modifier.height(8.dp))
        LineField("Ligne 2", state, 1, accent, { state = it }) { focused = 1 }
        Spacer(Modifier.height(8.dp))
        LineField(Tr.t("Info-bulle de la pochette"), tooltip, 2, accent, { tooltip = it }) { focused = 2 }
        Spacer(Modifier.height(10.dp))
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (t in Template.TOKENS) {
                AssistChip(
                    onClick = {
                        val add = "{$t}"
                        when (focused) { 0 -> details += add; 1 -> state += add; else -> tooltip += add }
                    },
                    label = { Text(if (t == "lyric") "{lyric} paroles" else "{$t}", fontSize = 13.sp) },
                    colors = AssistChipDefaults.assistChipColors(labelColor = Color.White),
                )
            }
        }
        Spacer(Modifier.height(12.dp))
        Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Night.copy(alpha = 0.6f)).padding(12.dp)) {
            Text(Tr.t("Aperçu"), color = Dim, fontSize = 11.sp)
            Text(preview?.details ?: "—", fontWeight = FontWeight.Bold, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(preview?.state ?: "—", color = Dim, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text("Pochette : " + (preview?.largeText ?: "—"), color = Dim, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
            TextButton(onClick = {
                val d = LineTemplates(); details = d.details; state = d.state; tooltip = d.tooltip
            }) { Text(Tr.t("Rétablir"), color = accent) }
        }
        if (current.usesLyric()) {
            Text(
                Tr.t("Les paroles en direct changent le statut à chaque ligne, avec au moins 4 secondes entre deux envois (limite de Discord)."),
                color = Dim, fontSize = 12.sp,
            )
        }
    }
}

@Composable
private fun LineField(label: String, value: String, index: Int, accent: Color, onChange: (String) -> Unit, onFocus: () -> Unit) {
    OutlinedTextField(
        value = value,
        onValueChange = { onChange(it.take(Template.MAX_LEN)) },
        label = { Text(label) },
        singleLine = true,
        shape = RoundedCornerShape(14.dp),
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = accent, cursorColor = accent, focusedLabelColor = accent,
            unfocusedBorderColor = Dim.copy(alpha = 0.4f), unfocusedLabelColor = Dim,
        ),
        modifier = Modifier.fillMaxWidth().onFocusChanged { if (it.isFocused) onFocus() },
    )
}

/** Économie de batterie : la notification et le service au premier plan ne restent que tant qu'un lecteur de musique est actif. */
@Composable
private fun BatteryCard(accent: Color) {
    val context = LocalContext.current
    val prefs = remember { Prefs(context) }
    var on by remember { mutableStateOf(prefs.batterySaver) }
    SectionCard(accent) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(Tr.t("Économie de batterie"), fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
                Text(
                    Tr.t("La notification et le service ne tournent que lorsque Deezer ou Spotify a une session ouverte ; ils s'éteignent seuls sinon et reviennent dès qu'un lecteur démarre."),
                    color = Dim, fontSize = 13.sp,
                )
            }
            Switch(
                checked = on,
                onCheckedChange = { on = it; prefs.batterySaver = it; Link.refresh(context) },
                colors = SwitchDefaults.colors(checkedTrackColor = accent),
            )
        }
    }
}

/** Mise à jour de l'application depuis GitHub : détection, téléchargement vérifié, installation. */
@Composable
private fun UpdateCard(accent: Color) {
    val context = LocalContext.current
    val prefs = remember { Prefs(context) }
    var auto by remember { mutableStateOf(prefs.autoUpdate) }
    LaunchedEffect(Unit) { Updater.check(context) }
    val offer = Updater.offer
    SectionCard(accent) {
        Text(Tr.t("Mises à jour"), fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
        Text(Tr.t("Version installée : ") + Updater.installedName(context), color = Dim, fontSize = 13.sp, modifier = Modifier.padding(top = 2.dp))
        if (offer != null) {
            Spacer(Modifier.height(10.dp))
            Text(Tr.f("Version {} disponible", offer.meta.versionName), color = Good, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
            Spacer(Modifier.height(8.dp))
            Button(
                onClick = { Updater.install(context) },
                enabled = !Updater.busy,
                colors = ButtonDefaults.buttonColors(containerColor = accent),
                shape = RoundedCornerShape(14.dp),
            ) { Text(Tr.t("Télécharger et installer")) }
            if (Updater.progress >= 0f) {
                LinearProgressIndicator(progress = { Updater.progress }, color = accent, modifier = Modifier.fillMaxWidth().padding(top = 10.dp))
            }
        } else {
            TextButton(onClick = { Updater.check(context, force = true) }, enabled = !Updater.busy) { Text(Tr.t("Rechercher maintenant"), color = accent) }
        }
        if (Updater.message.isNotEmpty()) Text(Updater.message, color = Dim, fontSize = 12.5.sp, modifier = Modifier.padding(top = 4.dp))
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(top = 6.dp)) {
            Text(Tr.t("Rechercher automatiquement"), color = Dim, fontSize = 13.sp, modifier = Modifier.weight(1f))
            Switch(
                checked = auto,
                onCheckedChange = { auto = it; prefs.autoUpdate = it },
                colors = SwitchDefaults.colors(checkedTrackColor = accent),
            )
        }
    }
}

/** Android ne permet pas une icône cliquable dans la barre d'état : la tuile des réglages rapides joue ce rôle. */
@Composable
private fun TileCard(accent: Color) {
    val context = LocalContext.current
    var asked by remember { mutableStateOf<String?>(null) }
    SectionCard(accent) {
        Text(Tr.t("Activer / désactiver d'un geste"), fontWeight = FontWeight.SemiBold, fontSize = 17.sp)
        Text(
            Tr.t("Ajoute la tuile « Statut Discord » à tes réglages rapides (balaye l'écran vers le bas). Tant que le statut est actif, une notification avec son icône reste affichée, avec un bouton « Désactiver »."),
            color = Dim, fontSize = 13.sp, modifier = Modifier.padding(top = 4.dp),
        )
        if (Build.VERSION.SDK_INT >= 33) {
            Spacer(Modifier.height(12.dp))
            Button(
                onClick = {
                    val sbm = context.getSystemService(StatusBarManager::class.java)
                    sbm.requestAddTileService(
                        ComponentName(context, MusicTileService::class.java), Tr.t("Statut Discord"),
                        Icon.createWithResource(context, R.drawable.ic_stat), context.mainExecutor,
                    ) { result -> asked = if (result == StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ADDED || result == StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ALREADY_ADDED) Tr.t("Tuile ajoutée") else null }
                },
                colors = ButtonDefaults.buttonColors(containerColor = accent),
                shape = RoundedCornerShape(14.dp),
            ) { Text(Tr.t("Ajouter la tuile")) }
            asked?.let { Text(it, color = Good, fontSize = 12.sp, modifier = Modifier.padding(top = 6.dp)) }
        } else {
            Text(Tr.t("Ouvre les réglages rapides, touche le crayon et glisse « Statut Discord » dans ta barre."), color = accent, fontSize = 12.5.sp, modifier = Modifier.padding(top = 8.dp))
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
                Text(Tr.t("Rien ne joue"), fontWeight = FontWeight.SemiBold, fontSize = 18.sp)
                Text(Tr.t("Lance un morceau dans Deezer ou Spotify."), color = Dim, fontSize = 13.sp, modifier = Modifier.padding(top = 4.dp))
                Text(
                    Tr.t("Diagnostic : accès ") + (if (NowPlaying.listening) Tr.t("actif") else Tr.t("inactif")) +
                        Tr.t(" · sessions vues : ") + NowPlaying.seenSessions.ifBlank { Tr.t("aucune") },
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
            Image(bmp.asImageBitmap(), contentDescription = Tr.t("Pochette"), contentScale = ContentScale.Crop, modifier = mod)
        } else {
            Box(mod.background(Color(0xFF2D2445)), contentAlignment = Alignment.Center) { Text("♪", fontSize = 40.sp, color = Dim) }
        }
    }
}

@Composable
private fun Progress(accent: Color, durationMs: Long) {
    val pos = remember(NowPlaying.clock, NowPlaying.track) { NowPlaying.positionMs() }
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
    val index = remember(NowPlaying.clock, lines) { Lrc.indexAt(lines, NowPlaying.positionMs()) }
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
