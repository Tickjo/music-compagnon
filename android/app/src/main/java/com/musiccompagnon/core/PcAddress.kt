package com.musiccompagnon.core

const val DEFAULT_PORT = 47656

data class PcAddress(val host: String, val port: Int) {
    val baseUrl: String get() = "http://$host:$port"
}

/**
 * Adresse du PC saisie par l'utilisateur. Seuls les réseaux locaux sont acceptés (192.168.x.x, 10.x.x.x, 172.16-31.x.x,
 * 169.254.x.x ou un nom en « .local ») : la musique n'est jamais envoyée vers Internet par une faute de frappe.
 */
object PcAddressParser {
    fun parse(raw: String): PcAddress? {
        var s = raw.trim().removePrefix("http://").trimEnd('/')
        if (s.isEmpty() || s.contains('/') || s.contains('@') || s.contains(' ')) return null
        var port = DEFAULT_PORT
        val idx = s.lastIndexOf(':')
        if (idx >= 0) {
            port = s.substring(idx + 1).toIntOrNull() ?: return null
            s = s.substring(0, idx)
        }
        if (port !in 1024..65535) return null
        return if (isPrivateIpv4(s) || isLocalName(s)) PcAddress(s, port) else null
    }

    private fun octets(host: String): List<Int>? {
        val parts = host.split('.')
        if (parts.size != 4) return null
        val n = parts.map { p -> if (p.isEmpty() || p.length > 3 || !p.all { it.isDigit() }) return null else p.toInt() }
        return if (n.all { it in 0..255 }) n else null
    }

    fun isPrivateIpv4(host: String): Boolean {
        val o = octets(host) ?: return false
        return o[0] == 10 || (o[0] == 172 && o[1] in 16..31) || (o[0] == 192 && o[1] == 168) || (o[0] == 169 && o[1] == 254)
    }

    private fun isLocalName(host: String): Boolean =
        host.length in 7..100 && host.endsWith(".local") &&
            host.all { it.isLetterOrDigit() && it.code < 128 || it == '-' || it == '.' } &&
            !host.startsWith('.') && !host.contains("..")

    /** Jeton d'appairage affiché par le PC : 32 caractères hexadécimaux. */
    fun isValidToken(t: String): Boolean = t.length == 32 && t.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' }
}
