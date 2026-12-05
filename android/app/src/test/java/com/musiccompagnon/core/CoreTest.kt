package com.musiccompagnon.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CoreTest {
    private fun track(
        title: String = "Titre", artist: String? = "Artiste", playing: Boolean = true, pos: Long = 0, provider: String = "spotify",
        cover: String? = null,
    ) = Track(provider, title, artist, "Album", cover, playing, pos, 200_000)

    @Test
    fun jsonEscapesEverythingDangerous() {
        assertEquals("\"a\\\"b\\\\c\\nd\"", Json.quote("a\"b\\c\nd"))
        assertEquals("\"\\u0007\"", Json.quote("\u0007"))
        assertEquals("\"é😀\"", Json.quote("é😀"))
        assertEquals("{\"a\":null,\"b\":true,\"c\":1,\"d\":\"x\"}", Json.obj("a" to null, "b" to true, "c" to 1, "d" to "x"))
        assertEquals("0", Json.value(Double.NaN))
    }

    @Test
    fun payloadMatchesWhatThePcExpects() {
        val p = Payload.state(track(cover = "https://i.scdn.co/image/x", pos = 12_500))
        assertEquals(
            "{\"provider\":\"spotify\",\"title\":\"Titre\",\"artist\":\"Artiste\",\"album\":\"Album\",\"cover\":\"https://i.scdn.co/image/x\",\"playing\":true,\"position\":12.5,\"duration\":200.0}",
            p,
        )
        // pochette non https (content://, spotify:image…) : jamais envoyée
        assertTrue(Payload.state(track(cover = "content://media/x")).contains("\"cover\":null"))
        assertTrue(Payload.state(track(cover = "http://i.scdn.co/x")).contains("\"cover\":null"))
        // texte trop long : coupé ; vide : null
        assertEquals(200 + 2, Json.quote(Payload.state(track(title = "x".repeat(500))).substringAfter("\"title\":\"").substringBefore("\"")).length)
        assertTrue(Payload.state(track(artist = "  ")).contains("\"artist\":null"))
        assertEquals("{\"provider\":\"deezer\",\"title\":\"\"}", Payload.cleared("deezer"))
        // position négative : 0
        assertTrue(Payload.state(track(pos = -5)).contains("\"position\":0.0"))
    }

    @Test
    fun addressesAreLocalNetworkOnly() {
        assertEquals(PcAddress("192.168.1.20", 47656), PcAddressParser.parse("192.168.1.20"))
        assertEquals(PcAddress("192.168.1.20", 50000), PcAddressParser.parse(" http://192.168.1.20:50000/ "))
        assertEquals(PcAddress("10.0.0.5", 47656), PcAddressParser.parse("10.0.0.5:47656"))
        assertEquals(PcAddress("172.31.255.1", 47656), PcAddressParser.parse("172.31.255.1"))
        assertEquals(PcAddress("mon-pc.local", 47656), PcAddressParser.parse("mon-pc.local"))
        assertEquals("http://192.168.1.20:47656", PcAddressParser.parse("192.168.1.20")!!.baseUrl)
        for (bad in listOf(
            "", "8.8.8.8", "172.32.0.1", "172.15.0.1", "192.169.1.1", "example.com", "192.168.1.20:80", "192.168.1.20:99999",
            "192.168.1.20:abc", "192.168.1", "192.168.1.256", "192.168.1.20/x", "user@192.168.1.20", "192.168.1.20 ", "a b.local",
            ".local", "https://192.168.1.20", "192.168.001.1x",
        )) {
            // « 192.168.1.20 » avec espace final est nettoyé par trim : on ne le teste pas comme erreur
            if (bad.trim() == "192.168.1.20") continue
            assertNull("devrait être refusé : '$bad'", PcAddressParser.parse(bad))
        }
    }

    @Test
    fun tokenFormat() {
        assertTrue(PcAddressParser.isValidToken("0123456789abcdef0123456789ABCDEF"))
        assertFalse(PcAddressParser.isValidToken("0123"))
        assertFalse(PcAddressParser.isValidToken("zz23456789abcdef0123456789abcdef"))
    }

    @Test
    fun selectorPrefersWhatIsPlaying() {
        val paused = track(title = "Pause", playing = false)
        val live = track(title = "En lecture", playing = true, provider = "deezer")
        assertEquals("En lecture", Selector.pick(listOf(paused, live))!!.title)
        assertEquals("Pause", Selector.pick(listOf(paused))!!.title)
        assertNull(Selector.pick(listOf(track(title = " "))))
        assertNull(Selector.pick(emptyList()))
        assertEquals("deezer", Providers.forPackage("deezer.android.app"))
        assertEquals("spotify", Providers.forPackage("com.spotify.music"))
        assertNull(Providers.forPackage("com.evil.app"))
    }

    @Test
    fun policySendsOnChangeSeekAndHeartbeatOnly() {
        val p = SendPolicy()
        assertFalse("rien à dire au départ", p.shouldSend(null, 0))
        assertTrue(p.shouldSend(track(pos = 0), 1_000))
        // même état quelques secondes plus tard, position cohérente : rien
        assertFalse(p.shouldSend(track(pos = 2_000), 3_000))
        assertFalse(p.shouldSend(track(pos = 6_000), 7_000))
        // signe de vie après 10 s
        assertTrue(p.shouldSend(track(pos = 10_000), 11_000))
        // pause : envoyé tout de suite (après l'écart minimal)
        assertTrue(p.shouldSend(track(pos = 10_500, playing = false), 11_600))
        assertFalse(p.shouldSend(track(pos = 10_500, playing = false), 14_000))
        // saut de position (seek)
        assertTrue(p.shouldSend(track(pos = 150_000, playing = false), 15_000))
        // nouveau morceau
        assertTrue(p.shouldSend(track(title = "Autre", pos = 0), 16_000))
        // rafale de changements : espacée de 400 ms
        assertFalse(p.shouldSend(track(title = "Encore", pos = 0), 16_100))
        assertTrue(p.shouldSend(track(title = "Encore", pos = 0), 16_500))
        // plus rien : annoncé une fois
        assertTrue(p.shouldSend(null, 17_000))
        assertFalse(p.shouldSend(null, 18_000))
        assertNull(p.lastProvider())
        // et ça repart
        assertTrue(p.shouldSend(track(), 19_000))
        assertNotNull(p.lastProvider())
    }
}
