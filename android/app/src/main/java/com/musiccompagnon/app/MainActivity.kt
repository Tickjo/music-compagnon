package com.musiccompagnon.app

import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.core.app.NotificationManagerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalLifecycleOwner
import com.musiccompagnon.core.PcAddressParser

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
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
    var address by remember { mutableStateOf(prefs.address) }
    var token by remember { mutableStateOf(prefs.token) }
    var enabled by remember { mutableStateOf(prefs.enabled) }
    var listenerOn by remember { mutableStateOf(isListenerEnabled(context)) }

    // L'accès aux notifications se règle dans Android : on relit son état au retour dans l'application.
    val owner = LocalLifecycleOwner.current
    DisposableEffect(owner) {
        val obs = LifecycleEventObserver { _, e -> if (e == Lifecycle.Event.ON_RESUME) listenerOn = isListenerEnabled(context) }
        owner.lifecycle.addObserver(obs)
        onDispose { owner.lifecycle.removeObserver(obs) }
    }

    val addressOk = PcAddressParser.parse(address) != null
    val tokenOk = PcAddressParser.isValidToken(token.trim())

    Column(
        modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Text("Music Compagnon", style = MaterialTheme.typography.headlineSmall)
        Text(
            "Envoie ce qui joue sur ce téléphone (Deezer, Spotify) vers Music Compagnon sur ton PC : statut Discord, overlay, stream…",
            style = MaterialTheme.typography.bodyMedium,
        )

        Text("1. Sur le PC", style = MaterialTheme.typography.titleMedium)
        Text("Dans Music Compagnon : Fonctionnalités → Téléphone → active l'interrupteur, puis note l'adresse et le jeton affichés.")
        OutlinedTextField(
            value = address,
            onValueChange = { address = it; prefs.address = it },
            label = { Text("Adresse du PC (ex. 192.168.1.20)") },
            isError = address.isNotBlank() && !addressOk,
            singleLine = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
            modifier = Modifier.fillMaxWidth(),
        )
        OutlinedTextField(
            value = token,
            onValueChange = { token = it; prefs.token = it },
            label = { Text("Jeton (32 caractères)") },
            isError = token.isNotBlank() && !tokenOk,
            singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
            modifier = Modifier.fillMaxWidth(),
        )
        OutlinedButton(onClick = { Relay.test(context) }, enabled = addressOk && tokenOk) { Text("Tester la connexion") }

        Text("2. Sur le téléphone", style = MaterialTheme.typography.titleMedium)
        Text(
            if (listenerOn) "Accès aux notifications : autorisé" else "Accès aux notifications : à autoriser (Android l'exige pour lire les lecteurs de musique ; aucune notification n'est lue)",
        )
        if (!listenerOn) {
            Button(onClick = { context.startActivity(Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS)) }) {
                Text("Ouvrir les réglages d'accès")
            }
        }

        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Switch(checked = enabled, onCheckedChange = { enabled = it; prefs.enabled = it; Relay.submit(context, Relay.current) })
            Text("Envoyer ma musique au PC")
        }

        Text("État", style = MaterialTheme.typography.titleMedium)
        Text(Relay.status)
        val t = Relay.current
        Text(
            if (t == null) "Aucune lecture détectée (Deezer ou Spotify)" else "Détecté : ${t.title}${t.artist?.let { " — $it" } ?: ""}${if (t.playing) "" else " (pause)"}",
        )

        Text(
            "Conseils : le PC et le téléphone doivent être sur le même Wi-Fi. Si l'envoi s'arrête quand l'écran est éteint, " +
                "retire Music Compagnon des optimisations de batterie dans les réglages d'Android. " +
                "Les échanges restent sur ton réseau local, sans chiffrement : à utiliser chez toi.",
            style = MaterialTheme.typography.bodySmall,
        )
    }
}

private fun isListenerEnabled(context: android.content.Context): Boolean =
    NotificationManagerCompat.getEnabledListenerPackages(context).contains(context.packageName)
