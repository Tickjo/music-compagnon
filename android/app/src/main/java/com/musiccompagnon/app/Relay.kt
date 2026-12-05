package com.musiccompagnon.app

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.musiccompagnon.core.Payload
import com.musiccompagnon.core.PcAddressParser
import com.musiccompagnon.core.SendPolicy
import com.musiccompagnon.core.Track
import java.net.HttpURLConnection
import java.net.URL
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.Executors

/** Envoi de ce qui joue vers le PC (réseau local). Un seul fil d'envoi : les messages partent dans l'ordre. */
object Relay {
    private val executor = Executors.newSingleThreadExecutor()
    private val policy = SendPolicy()
    private var announcedProvider: String? = null

    /** Message d'état affiché dans l'application. */
    var status by mutableStateOf("Relais arrêté")
        private set

    /** Dernier titre vu sur le téléphone (affiché même sans relais, pour vérifier que la lecture est bien détectée). */
    var current by mutableStateOf<Track?>(null)
        private set

    @Synchronized
    fun submit(context: Context, track: Track?) {
        current = track
        val prefs = Prefs(context)
        val address = PcAddressParser.parse(prefs.address)
        if (!prefs.enabled) {
            clearIfNeeded(address?.baseUrl, prefs.token)
            status = "Relais arrêté"
            return
        }
        if (address == null || !PcAddressParser.isValidToken(prefs.token)) {
            status = "Adresse du PC ou jeton invalide"
            return
        }
        val provider = policy.lastProvider()
        if (!policy.shouldSend(track, System.currentTimeMillis())) return
        val body = if (track != null) Payload.state(track) else Payload.cleared(provider ?: return)
        announcedProvider = track?.provider ?: announcedProvider
        val url = address.baseUrl
        val token = prefs.token
        executor.execute {
            val result = post("$url/phone/state", token, body)
            status = result ?: "Envoyé à ${SimpleDateFormat("HH:mm:ss", Locale.FRANCE).format(Date())}"
        }
    }

    /** Relais coupé alors que le PC affichait la musique du téléphone : on lui dit d'arrêter. */
    private fun clearIfNeeded(baseUrl: String?, token: String) {
        val provider = announcedProvider ?: return
        announcedProvider = null
        policy.reset()
        if (baseUrl == null || !PcAddressParser.isValidToken(token)) return
        executor.execute { post("$baseUrl/phone/state", token, Payload.cleared(provider)) }
    }

    /** Message d'état venant d'ailleurs dans l'application (service). */
    fun report(message: String) {
        status = message
    }

    /** Teste la connexion (bouton de l'écran principal). */
    fun test(context: Context) {
        val prefs = Prefs(context)
        val address = PcAddressParser.parse(prefs.address)
        if (address == null) {
            status = "Adresse invalide : saisis l'adresse du PC (ex. 192.168.1.20)"
            return
        }
        if (!PcAddressParser.isValidToken(prefs.token)) {
            status = "Jeton invalide : copie les 32 caractères affichés par Music Compagnon sur le PC"
            return
        }
        status = "Test en cours…"
        executor.execute {
            status = get("${address.baseUrl}/phone/ping", prefs.token) ?: "Connexion réussie : le PC répond"
        }
    }

    /** `null` = succès, sinon le message d'erreur. */
    private fun post(url: String, token: String, body: String): String? = call("POST", url, token, body)

    private fun get(url: String, token: String): String? = call("GET", url, token, null)

    private fun call(method: String, url: String, token: String, body: String?): String? {
        var c: HttpURLConnection? = null
        return try {
            c = URL(url).openConnection() as HttpURLConnection
            c.requestMethod = method
            c.connectTimeout = 3000
            c.readTimeout = 3000
            c.instanceFollowRedirects = false
            c.setRequestProperty("Authorization", "Bearer $token")
            if (body != null) {
                c.doOutput = true
                c.setRequestProperty("Content-Type", "application/json; charset=utf-8")
                c.outputStream.use { it.write(body.toByteArray(Charsets.UTF_8)) }
            }
            when (val code = c.responseCode) {
                in 200..299 -> null
                401 -> "Jeton refusé par le PC : copie-le à nouveau depuis Music Compagnon"
                403 -> "Le PC refuse cette connexion (réseau non local)"
                else -> "Réponse inattendue du PC (HTTP $code)"
            }
        } catch (e: java.net.SocketTimeoutException) {
            "Le PC ne répond pas : même Wi-Fi ? fonction Téléphone activée ? pare-feu Windows ?"
        } catch (e: java.io.IOException) {
            "PC injoignable : ${e.message ?: "erreur réseau"}"
        } finally {
            c?.disconnect()
        }
    }
}
