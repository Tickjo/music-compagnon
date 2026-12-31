package com.musiccompagnon.app

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

// Style « Studio », comme l'application du PC : fonds presque neutres, le bleu ne colore que ce qui est actif.
internal val Bg = Color(0xFF12141D)
internal val Rail = Color(0xFF0D0F16)
internal val PanelHi = Color(0xFF181C28)
internal val Border = Color(0xFF2D3448)
internal val Accent = Color(0xFF3B82F6)
internal val Dim = Color(0xFF9AA1B4)
internal val Good = Color(0xFF48C774)
internal val Warn = Color(0xFFF5A623)

@Composable
internal fun StudioTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = darkColorScheme(
            primary = Accent, onPrimary = Color.White, background = Bg, onBackground = Color.White,
            surface = PanelHi, onSurface = Color.White, surfaceVariant = PanelHi, secondaryContainer = Accent,
        ),
        content = content,
    )
}

/** Icônes en tracés 24×24 (les mêmes que la page du téléphone de PhoneBox). */
private fun icon(name: String, path: String): ImageVector =
    ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).addPath(PathParser().parsePathString(path).toNodes(), fill = SolidColor(Color.White)).build()

internal object Icons {
    val Play = icon("play", "M8 5v14l11-7z")
    val Pause = icon("pause", "M6 5h4v14H6zM14 5h4v14h-4z")
    val Prev = icon("prev", "M6 6h2v12H6zM9.5 12L18 6v12z")
    val Next = icon("next", "M16 6h2v12h-2zM6 18V6l8.5 6z")
    val Note = icon("note", "M12 3v10.6A4 4 0 1014 17V7h4V3z")
    val Home = icon("home", "M12 3l9 8h-3v10h-4v-6h-4v6H6V11H3z")
    val Discord = icon("discord", "M19.3 5.3A17 17 0 0015 4l-.5 1.1a15 15 0 00-5 0L9 4a17 17 0 00-4.3 1.3C2 9.3 1.3 13.2 1.6 17a17 17 0 005.3 2.7l1.1-1.8-1.7-.8.4-.3a12 12 0 0010.6 0l.4.3-1.7.8 1.1 1.8a17 17 0 005.3-2.7c.4-4.4-.7-8.3-3.1-11.7zM8.7 14.6c-1 0-1.9-1-1.9-2.1s.8-2.1 1.9-2.1 1.9 1 1.9 2.1-.8 2.1-1.9 2.1zm6.6 0c-1 0-1.9-1-1.9-2.1s.8-2.1 1.9-2.1 1.9 1 1.9 2.1-.8 2.1-1.9 2.1z")
    val Sliders = icon("sliders", "M3 6h9v2H3zM16 6h5v2h-5zM12 4h3v6h-3zM3 16h5v2H3zM12 16h9v2h-9zM8 14h3v6H8z")
}

/** Une carte « Studio » : un titre court, et ce qu'elle règle. */
@Composable
internal fun Panel(title: String? = null, content: @Composable () -> Unit) {
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(PanelHi).padding(16.dp)) {
        if (title != null) {
            Text(title, fontWeight = FontWeight.SemiBold, fontSize = 16.sp)
            Spacer(Modifier.height(10.dp))
        }
        content()
    }
}

@Composable
internal fun switchColors() = SwitchDefaults.colors(
    checkedTrackColor = Accent, checkedThumbColor = Color.White, uncheckedTrackColor = Border, uncheckedBorderColor = Border, uncheckedThumbColor = Dim,
)

@Composable
internal fun Dot(color: Color) {
    Box(Modifier.size(8.dp).clip(CircleShape).background(color))
}
