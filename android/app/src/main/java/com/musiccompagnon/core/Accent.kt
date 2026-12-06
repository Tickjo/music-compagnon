package com.musiccompagnon.core

/** Couleur d'accent tirée d'une pochette (comme « couleur de la pochette » sur le PC). */
object Accent {
    /**
     * Couleur dominante (ARGB) d'une petite image : moyenne des pixels pondérée par leur saturation (les couleurs vives comptent plus
     * que le gris), éclaircie si elle est trop sombre pour rester lisible sur fond sombre. `null` si l'image est vide.
     */
    fun fromPixels(px: IntArray): Int? {
        if (px.isEmpty()) return null
        var r = 0.0; var g = 0.0; var b = 0.0; var wsum = 0.0
        for (p in px) {
            val pr = (p shr 16) and 0xFF; val pg = (p shr 8) and 0xFF; val pb = p and 0xFF
            val mx = maxOf(pr, pg, pb); val mn = minOf(pr, pg, pb)
            val sat = if (mx == 0) 0.0 else (mx - mn).toDouble() / mx
            val w = sat * sat + 0.02
            r += pr * w; g += pg * w; b += pb * w; wsum += w
        }
        var cr = r / wsum; var cg = g / wsum; var cb = b / wsum
        val top = maxOf(cr, cg, cb)
        if (top in 1.0..139.0) { val k = 140.0 / top; cr *= k; cg *= k; cb *= k }
        fun ch(v: Double) = v.coerceIn(0.0, 255.0).toInt()
        return (0xFF shl 24) or (ch(cr) shl 16) or (ch(cg) shl 8) or ch(cb)
    }
}
