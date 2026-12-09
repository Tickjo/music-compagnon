package com.musiccompagnon.core

/** Mise à jour de l'application Android : lecture du petit fichier `music-compagnon-android.json` publié avec chaque APK. */
object Update {
    const val APK_ASSET = "music-compagnon-android.apk"
    const val META_ASSET = "music-compagnon-android.json"

    data class Meta(val versionCode: Int, val versionName: String, val sha256: String)

    /** Lit `{"versionCode":9,"versionName":"0.5.3","sha256":"…"}` ; null si le fichier est incomplet ou illisible. */
    fun parseMeta(text: String): Meta? {
        val code = Regex("\"versionCode\"\\s*:\\s*(\\d+)").find(text)?.groupValues?.get(1)?.toIntOrNull() ?: return null
        val name = Regex("\"versionName\"\\s*:\\s*\"([^\"]+)\"").find(text)?.groupValues?.get(1) ?: return null
        val sha = Regex("\"sha256\"\\s*:\\s*\"([0-9a-fA-F]{64})\"").find(text)?.groupValues?.get(1)?.lowercase() ?: return null
        return Meta(code, name, sha)
    }

    fun isNewer(installed: Int, offered: Int) = offered > installed

    fun sha256Hex(bytes: ByteArray): String =
        java.security.MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

    /** Une release convient si elle est publique et porte l'APK et son fichier de version. */
    fun usable(assetNames: List<String>, prerelease: Boolean, draft: Boolean) =
        !prerelease && !draft && APK_ASSET in assetNames && META_ASSET in assetNames
}
