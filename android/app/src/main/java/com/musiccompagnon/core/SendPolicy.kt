package com.musiccompagnon.core

/**
 * Quand envoyer au PC : tout de suite quand le morceau, l'état lecture/pause ou la position (saut) change, sinon un signe de vie
 * régulier (le PC retire la musique d'un téléphone muet depuis 30 s).
 */
class SendPolicy(private val heartbeatMs: Long = 10_000, private val minGapMs: Long = 400, private val seekToleranceMs: Long = 3_000) {
    private var last: Track? = null
    private var lastAt: Long = 0
    private var sentOnce = false

    fun shouldSend(now: Track?, nowMs: Long): Boolean {
        val prev = last
        val elapsed = nowMs - lastAt
        val send = when {
            !sentOnce -> now != null
            now == null && prev == null -> false
            now == null || prev == null -> elapsed >= minGapMs
            sameTrack(prev, now) && prev.playing == now.playing -> {
                val expected = prev.positionMs + if (prev.playing) elapsed else 0
                val jumped = kotlin.math.abs(now.positionMs - expected) > seekToleranceMs
                (jumped && elapsed >= minGapMs) || elapsed >= heartbeatMs
            }
            else -> elapsed >= minGapMs
        }
        if (send) {
            last = now
            lastAt = nowMs
            sentOnce = true
        }
        return send
    }

    /** Dernière plateforme envoyée (pour pouvoir dire « plus rien » à la bonne). */
    fun lastProvider(): String? = last?.provider

    fun reset() {
        last = null
        sentOnce = false
    }

    private fun sameTrack(a: Track, b: Track) = a.provider == b.provider && a.title == b.title && a.artist == b.artist
}
