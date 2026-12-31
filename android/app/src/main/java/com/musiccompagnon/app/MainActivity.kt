package com.musiccompagnon.app

import android.Manifest
import android.app.StatusBarManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.drawable.Icon
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AssistChip
import androidx.compose.material3.AssistChipDefaults
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon as Glyph
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import com.musiccompagnon.core.LineTemplates
import com.musiccompagnon.core.Lrc
import com.musiccompagnon.core.PresenceMapper
import com.musiccompagnon.core.Providers
import com.musiccompagnon.core.Template
import kotlinx.coroutines.delay

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        NowPlaying.init(this)
        Discord.attachActivity(this)
        window.statusBarColor = android.graphics.Color.parseColor("#12141D")
        window.navigationBarColor = android.graphics.Color.parseColor("#0D0F16")
        setContent { StudioTheme { Surface(modifier = Modifier.fillMaxSize(), color = Bg) { Screen() } } }
    }

    // Le lecteur de l'appli marche dès qu'elle est à l'écran, même sans statut Discord.
    override fun onStart() {
        super.onStart()
        MusicListenerService.uiVisible = true
        Link.refresh(this)
    }

    override fun onStop() {
        MusicListenerService.uiVisible = false
        if (!Link.enabled(this)) MusicListenerService.release()
        super.onStop()
    }
}

private enum class Tab { HOME, DISCORD, SETTINGS }

@Composable
private fun Screen() {
    val context = LocalContext.current
    val prefs = remember { Prefs(context) }
    var tab by remember { mutableStateOf(Tab.HOME) }
    var discordOn by remember { mutableStateOf(prefs.discordEnabled) }
    var listenerOn by remember { mutableStateOf(isListenerEnabled(context)) }

    // Android 13+ : la notification persistante demande une autorisation.
    val askNotif = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { Link.refresh(context) }
    LaunchedEffect(Unit) {
        if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            askNotif.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
        Updater.check(context)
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
    // L'horloge est un état lu par la barre et par les paroles elles-mêmes : seules elles se redessinent.
    LaunchedEffect(Unit) { while (true) { delay(400); NowPlaying.clock = System.currentTimeMillis() } }

    val toggleDiscord: (Boolean) -> Unit = { discordOn = it; Link.setEnabled(context, it) }

    Column(Modifier.fillMaxSize()) {
        Column(
            modifier = Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            when (tab) {
                Tab.HOME -> Home(listenerOn, discordOn, toggleDiscord)
                Tab.DISCORD -> {
                    DiscordCard(discordOn, toggleDiscord)
                    LinesCard()
                }
                Tab.SETTINGS -> {
                    BatteryCard()
                    TileCard()
                    UpdateCard()
                    DiagnosticCard()
                }
            }
        }
        NavigationBar(containerColor = Rail) {
            val colors = NavigationBarItemDefaults.colors(
                selectedIconColor = Color.White, unselectedIconColor = Dim, selectedTextColor = Color.White, unselectedTextColor = Dim, indicatorColor = Accent,
            )
            NavigationBarItem(tab == Tab.HOME, { tab = Tab.HOME }, { Glyph(Icons.Home, null) }, label = { Text(Tr.t("Accueil")) }, colors = colors)
            NavigationBarItem(tab == Tab.DISCORD, { tab = Tab.DISCORD }, { Glyph(Icons.Discord, null) }, label = { Text("Discord") }, colors = colors)
            NavigationBarItem(tab == Tab.SETTINGS, { tab = Tab.SETTINGS }, { Glyph(Icons.Sliders, null) }, label = { Text(Tr.t("Réglages")) }, colors = colors)
        }
    }
}

/** L'accueil : la musique d'abord, les interrupteurs en bas, comme sur le PC. */
@Composable
private fun Home(listenerOn: Boolean, discordOn: Boolean, toggleDiscord: (Boolean) -> Unit) {
    val context = LocalContext.current
    val prefs = remember { Prefs(context) }
    var saver by remember { mutableStateOf(prefs.batterySaver) }
    val track = NowPlaying.track

    // Accès à accorder : n'apparaît que s'il manque quelque chose.
    if (!listenerOn) {
        Panel(Tr.t("Autoriser la lecture de la musique")) {
            Text(Tr.t("Aucune notification n'est lue."), color = Dim, fontSize = 13.sp)
            Spacer(Modifier.height(10.dp))
            Button(
                onClick = { context.startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)) },
                colors = ButtonDefaults.buttonColors(containerColor = Accent),
                shape = RoundedCornerShape(12.dp),
            ) { Text(Tr.t("Autoriser l'accès")) }
        }
    }
    Updater.offer?.let { offer ->
        Panel(Tr.f("Version {} disponible", offer.meta.versionName)) { InstallButton() }
    }

    // Les lecteurs reconnus ; celui qui est suivi est mis en avant.
    Row(Modifier.clip(RoundedCornerShape(14.dp)).background(Rail).padding(4.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        for (id in listOf("deezer", "spotify")) {
            val active = track?.provider == id
            Text(
                Providers.label(id), fontSize = 13.sp, fontWeight = FontWeight.SemiBold, color = if (active) Color.White else Dim,
                modifier = Modifier.clip(RoundedCornerShape(10.dp)).background(if (active) PanelHi else Color.Transparent).padding(horizontal = 14.dp, vertical = 7.dp),
            )
        }
    }

    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        Cover()
        Spacer(Modifier.height(16.dp))
        Text(
            track?.title ?: Tr.t("Rien ne joue"), fontSize = 24.sp, fontWeight = FontWeight.Bold,
            maxLines = 2, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center,
        )
        Text(
            if (track == null) Tr.t("Lance un morceau dans Deezer ou Spotify.") else listOfNotNull(track.artist, track.album?.takeIf { it.isNotBlank() }).joinToString(" — "),
            color = Dim, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
    }

    if (track != null) {
        Progress(track.durationMs)
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
            RoundButton(Icons.Prev, Color.Transparent, Color.White, 52) { NowPlaying.previous() }
            Spacer(Modifier.width(24.dp))
            RoundButton(if (track.playing) Icons.Pause else Icons.Play, Color.White, Bg, 68) { NowPlaying.playPause() }
            Spacer(Modifier.width(24.dp))
            RoundButton(Icons.Next, Color.Transparent, Color.White, 52) { NowPlaying.next() }
        }
        Lyrics()
    }

    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Toggle("Discord", if (!discordOn) null else if (Discord.statusGood) Good else Warn, discordOn, Modifier.weight(1f), toggleDiscord)
        Toggle(Tr.t("Batterie"), null, saver, Modifier.weight(1f)) { saver = it; prefs.batterySaver = it; Link.refresh(context) }
    }
}

@Composable
private fun Toggle(label: String, dot: Color?, on: Boolean, modifier: Modifier, onChange: (Boolean) -> Unit) {
    Row(
        modifier.clip(RoundedCornerShape(14.dp)).background(PanelHi).padding(horizontal = 14.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, fontWeight = FontWeight.SemiBold, fontSize = 14.sp, maxLines = 1)
        if (dot != null) {
            Spacer(Modifier.width(8.dp))
            Dot(dot)
        }
        Spacer(Modifier.weight(1f))
        Switch(checked = on, onCheckedChange = onChange, colors = switchColors())
    }
}

@Composable
private fun Cover() {
    val bmp = NowPlaying.cover
    val mod = Modifier.widthIn(max = 320.dp).fillMaxWidth(0.85f).aspectRatio(1f).clip(RoundedCornerShape(18.dp))
    if (bmp != null) {
        Image(bmp.asImageBitmap(), contentDescription = Tr.t("Pochette"), contentScale = ContentScale.Crop, modifier = mod)
    } else {
        Box(mod.background(PanelHi), contentAlignment = Alignment.Center) { Glyph(Icons.Note, null, tint = Dim, modifier = Modifier.size(72.dp)) }
    }
}

@Composable
private fun RoundButton(glyph: androidx.compose.ui.graphics.vector.ImageVector, fill: Color, tint: Color, size: Int, onClick: () -> Unit) {
    Box(Modifier.size(size.dp).clip(CircleShape).background(fill).clickable(onClick = onClick), contentAlignment = Alignment.Center) {
        Glyph(glyph, null, tint = tint, modifier = Modifier.size((size * 0.5f).dp))
    }
}

@Composable
private fun Progress(durationMs: Long) {
    val pos = remember(NowPlaying.clock, NowPlaying.track) { NowPlaying.positionMs() }
    // tant que le doigt est posé, c'est lui qui déplace le curseur
    var dragged by remember { mutableStateOf<Float?>(null) }
    val frac = dragged ?: if (durationMs > 0) (pos.toFloat() / durationMs).coerceIn(0f, 1f) else 0f
    Column {
        Slider(
            value = frac,
            onValueChange = { dragged = it },
            onValueChangeFinished = {
                dragged?.let { if (durationMs > 0) NowPlaying.seekTo((it * durationMs).toLong()) }
                dragged = null
            },
            enabled = durationMs > 0,
            colors = SliderDefaults.colors(thumbColor = Accent, activeTrackColor = Accent, inactiveTrackColor = Border),
        )
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(clock(pos), color = Dim, fontSize = 12.sp)
            Text(if (durationMs > 0) clock(durationMs) else "", color = Dim, fontSize = 12.sp)
        }
    }
}

private fun clock(ms: Long): String {
    val s = (ms / 1000).coerceAtLeast(0)
    return "%d:%02d".format(s / 60, s % 60)
}

@Composable
private fun DiscordCard(on: Boolean, onChange: (Boolean) -> Unit) {
    Panel {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(Tr.t("Statut Discord"), fontWeight = FontWeight.SemiBold, fontSize = 16.sp, modifier = Modifier.weight(1f))
            Switch(checked = on, onCheckedChange = onChange, colors = switchColors())
        }
        val color = if (!on) Dim else if (Discord.statusGood) Good else Warn
        Row(Modifier.padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Dot(color)
            Spacer(Modifier.width(8.dp))
            Text(Discord.status, color = color, fontSize = 13.sp)
        }
        if (on && !Discord.statusGood) {
            Text(Tr.t("L'application Discord doit être installée et connectée sur ce téléphone."), color = Dim, fontSize = 12.sp, modifier = Modifier.padding(top = 8.dp))
        }
    }
}

/** Choix de ce qui s'affiche sur chaque ligne du statut Discord, avec un aperçu en direct. */
@Composable
private fun LinesCard() {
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

    Panel(Tr.t("Affichage du statut")) {
        LineField("Ligne 1", details, { details = it }) { focused = 0 }
        Spacer(Modifier.height(8.dp))
        LineField("Ligne 2", state, { state = it }) { focused = 1 }
        Spacer(Modifier.height(8.dp))
        LineField(Tr.t("Info-bulle de la pochette"), tooltip, { tooltip = it }) { focused = 2 }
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
        Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Rail).padding(12.dp)) {
            Text(Tr.t("Aperçu"), color = Dim, fontSize = 11.sp)
            Text(preview?.details ?: "—", fontWeight = FontWeight.Bold, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(preview?.state ?: "—", color = Dim, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text("Pochette : " + (preview?.largeText ?: "—"), color = Dim, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
            TextButton(onClick = {
                val d = LineTemplates(); details = d.details; state = d.state; tooltip = d.tooltip
            }) { Text(Tr.t("Rétablir"), color = Accent) }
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
private fun LineField(label: String, value: String, onChange: (String) -> Unit, onFocus: () -> Unit) {
    OutlinedTextField(
        value = value,
        onValueChange = { onChange(it.take(Template.MAX_LEN)) },
        label = { Text(label) },
        singleLine = true,
        shape = RoundedCornerShape(14.dp),
        colors = OutlinedTextFieldDefaults.colors(
            focusedBorderColor = Accent, cursorColor = Accent, focusedLabelColor = Accent,
            unfocusedBorderColor = Border, unfocusedLabelColor = Dim,
        ),
        modifier = Modifier.fillMaxWidth().onFocusChanged { if (it.isFocused) onFocus() },
    )
}

/** Économie de batterie : la notification et le service au premier plan ne restent que tant qu'un lecteur de musique est actif. */
@Composable
private fun BatteryCard() {
    val context = LocalContext.current
    val prefs = remember { Prefs(context) }
    var on by remember { mutableStateOf(prefs.batterySaver) }
    Panel {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(Tr.t("Économie de batterie"), fontWeight = FontWeight.SemiBold, fontSize = 16.sp)
                Text(Tr.t("Tout s'arrête quand aucun lecteur n'est ouvert."), color = Dim, fontSize = 13.sp)
            }
            Switch(checked = on, onCheckedChange = { on = it; prefs.batterySaver = it; Link.refresh(context) }, colors = switchColors())
        }
        Text(
            Tr.t("Si le statut s'arrête écran éteint, retire Music Compagnon des optimisations de batterie dans les réglages d'Android."),
            color = Dim, fontSize = 12.sp, modifier = Modifier.padding(top = 10.dp),
        )
    }
}

@Composable
private fun InstallButton() {
    val context = LocalContext.current
    Button(
        onClick = { Updater.install(context) },
        enabled = !Updater.busy,
        colors = ButtonDefaults.buttonColors(containerColor = Accent),
        shape = RoundedCornerShape(12.dp),
    ) { Text(Tr.t("Télécharger et installer")) }
    if (Updater.progress >= 0f) {
        LinearProgressIndicator(progress = { Updater.progress }, color = Accent, modifier = Modifier.fillMaxWidth().padding(top = 10.dp))
    }
    if (Updater.message.isNotEmpty()) Text(Updater.message, color = Dim, fontSize = 12.sp, modifier = Modifier.padding(top = 6.dp))
}

/** Mise à jour de l'application depuis GitHub : détection, téléchargement vérifié, installation. */
@Composable
private fun UpdateCard() {
    val context = LocalContext.current
    val prefs = remember { Prefs(context) }
    var auto by remember { mutableStateOf(prefs.autoUpdate) }
    val offer = Updater.offer
    Panel(Tr.t("Mises à jour")) {
        Text(Tr.t("Version installée : ") + Updater.installedName(context), color = Dim, fontSize = 13.sp)
        if (offer != null) {
            Text(Tr.f("Version {} disponible", offer.meta.versionName), color = Good, fontSize = 13.sp, modifier = Modifier.padding(vertical = 8.dp))
            InstallButton()
        } else {
            TextButton(onClick = { Updater.check(context, force = true) }, enabled = !Updater.busy) { Text(Tr.t("Rechercher maintenant"), color = Accent) }
            if (Updater.message.isNotEmpty()) Text(Updater.message, color = Dim, fontSize = 12.sp)
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(Tr.t("Rechercher automatiquement"), fontSize = 13.sp, modifier = Modifier.weight(1f))
            Switch(checked = auto, onCheckedChange = { auto = it; prefs.autoUpdate = it }, colors = switchColors())
        }
    }
}

/** Pour comprendre une musique non détectée. */
@Composable
private fun DiagnosticCard() {
    Text(
        Tr.t("Diagnostic : accès ") + (if (NowPlaying.listening) Tr.t("actif") else Tr.t("inactif")) +
            Tr.t(" · sessions vues : ") + NowPlaying.seenSessions.ifBlank { Tr.t("aucune") },
        color = Dim, fontSize = 11.sp,
    )
}

/** Android ne permet pas une icône cliquable dans la barre d'état : la tuile des réglages rapides joue ce rôle. */
@Composable
private fun TileCard() {
    val context = LocalContext.current
    var asked by remember { mutableStateOf<String?>(null) }
    Panel(Tr.t("Activer / désactiver d'un geste")) {
        Text(Tr.t("Un bouton dans les réglages rapides du téléphone."), color = Dim, fontSize = 13.sp)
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
                colors = ButtonDefaults.buttonColors(containerColor = Accent),
                shape = RoundedCornerShape(14.dp),
            ) { Text(Tr.t("Ajouter la tuile")) }
            asked?.let { Text(it, color = Good, fontSize = 12.sp, modifier = Modifier.padding(top = 6.dp)) }
        } else {
            Text(Tr.t("Ouvre les réglages rapides, touche le crayon et glisse « Statut Discord » dans ta barre."), color = Accent, fontSize = 12.5.sp, modifier = Modifier.padding(top = 8.dp))
        }
    }
}

@Composable
private fun Lyrics() {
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
        Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            for (k in (i - 1)..(i + 1)) {
                val l = lines.getOrNull(k) ?: continue
                val current = k == i
                Text(
                    l.text.ifBlank { "♪" },
                    fontSize = if (current) 19.sp else 14.sp,
                    textAlign = TextAlign.Center,
                    fontWeight = if (current) FontWeight.Bold else FontWeight.Normal,
                    color = if (current) Color.White else Dim.copy(alpha = 0.7f),
                )
            }
        }
    }
}

private fun isListenerEnabled(context: Context): Boolean =
    NotificationManagerCompat.getEnabledListenerPackages(context).contains(context.packageName)
