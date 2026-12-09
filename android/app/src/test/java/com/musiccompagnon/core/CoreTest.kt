package com.musiccompagnon.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CoreTest {
    private fun track(title: String = "Titre", playing: Boolean = true, pos: Long = 10_000, dur: Long = 200_000, cover: String? = null, artist: String? = "Artiste") =
        Track("deezer", title, artist, "Album", cover, playing, pos, dur)

    @Test fun lrcParsesTimestampsAndSorts() {
        val lines = Lrc.parse("[00:12.50] Deux\n[00:01.5]Un\nbruit\n[01:02.123]Trois")
        assertEquals(listOf("Un", "Deux", "Trois"), lines.map { it.text })
        assertEquals(listOf(1_500L, 12_500L, 62_123L), lines.map { it.timeMs })
    }

    @Test fun lrcHandlesMultipleStampsAndEmpty() {
        val lines = Lrc.parse("[00:10.00][00:20.00]Refrain")
        assertEquals(2, lines.size)
        assertEquals(20_000L, lines[1].timeMs)
        assertTrue(Lrc.parse(null).isEmpty())
        assertTrue(Lrc.parse("pas de paroles").isEmpty())
    }

    @Test fun lrcPickSkipsTranslations() {
        val ru = "[00:01.00]В смутном, полутёмном виварии"
        val ja = "[00:01.00]暗い部屋の中で"
        assertEquals(ja, Lrc.pick(listOf(ru, ja), "Vivarium Ado"))
        assertNull(Lrc.pick(listOf(ru), "Vivarium Ado"))
        assertEquals(ru, Lrc.pick(listOf(ru), "Кино Группа крови"))
    }

    @Test fun lrcPrefersRomaji() {
        val ja = "[00:01.00]暗い部屋の中で\n[00:05.00]また夢を見る"
        val ro = "[00:01.00]Kurai heya no naka de\n[00:05.00]Mata yume wo miru\n[00:09.00]Kimi no koe ga kikoeru\n[00:12.00]Sayonara shite shimatta"
        val en = "[00:01.00]In a dark room\n[00:05.00]I dream again and see you\n[00:09.00]Your voice reaches me\n[00:12.00]Goodbye and good night"
        assertTrue(Lrc.looksLikeRomaji(ro))
        assertTrue(!Lrc.looksLikeRomaji(en))
        assertEquals(ro, Lrc.pick(listOf(ja, ro), "Vivarium Ado"))
        assertEquals(ja, Lrc.pick(listOf(ja, en), "Vivarium Ado"))
        assertEquals(en, Lrc.pick(listOf(en, ja), "Vivarium Ado"))
        assertTrue(Lrc.wantsMore(listOf(ja), "x"))
        assertTrue(!Lrc.wantsMore(listOf(ro), "x"))
    }

    @Test fun lrcIndexAt() {
        val lines = Lrc.parse("[00:05.00]a\n[00:10.00]b\n[00:15.00]c")
        assertEquals(-1, Lrc.indexAt(lines, 4_999))
        assertEquals(0, Lrc.indexAt(lines, 5_000))
        assertEquals(1, Lrc.indexAt(lines, 14_999))
        assertEquals(2, Lrc.indexAt(lines, 999_999))
        assertEquals(-1, Lrc.indexAt(emptyList(), 100))
    }

    @Test fun presenceHiddenWhenPausedOrEmpty() {
        assertNull(PresenceMapper.map(null, null, 1_000))
        assertNull(PresenceMapper.map(track(playing = false), null, 1_000))
        assertNull(PresenceMapper.map(track(title = " "), null, 1_000))
    }

    @Test fun presenceTimestampsAndImage() {
        val m = PresenceMapper.map(track(pos = 30_000, dur = 180_000), "https://img/c.jpg", 1_000_000)!!
        assertEquals(970_000L, m.startMs)
        assertEquals(1_150_000L, m.endMs)
        assertEquals("https://img/c.jpg", m.largeImage)
        assertEquals("Titre", m.details)
        assertEquals("Artiste", m.state)
        assertEquals("Album", m.largeText)
    }

    @Test fun presenceRejectsNonHttpsImagesAndFillsGaps() {
        val m = PresenceMapper.map(track(artist = null, dur = 0), "spotify:image:abc", 5_000_000)!!
        assertNull(m.largeImage)
        assertNull(m.endMs)
        assertEquals("Deezer", m.state)
        assertEquals(2, PresenceMapper.clip("a").length)
        assertEquals(128, PresenceMapper.clip("x".repeat(300)).length)
    }

    @Test fun updateOnlyOnRealChanges() {
        val a = track(pos = 10_000)
        // lecture normale : 5 s plus tard la position a avancé de 5 s → rien à renvoyer
        assertFalse(PresenceMapper.needsUpdate(a, a.copy(positionMs = 15_000), 105_000, 100_000))
        // saut dans le morceau
        assertTrue(PresenceMapper.needsUpdate(a, a.copy(positionMs = 90_000), 105_000, 100_000))
        // pause, nouveau morceau
        assertTrue(PresenceMapper.needsUpdate(a, a.copy(playing = false), 105_000, 100_000))
        assertTrue(PresenceMapper.needsUpdate(a, a.copy(title = "Autre"), 105_000, 100_000))
        // en pause, aucun changement
        val p = track(playing = false)
        assertFalse(PresenceMapper.needsUpdate(p, p.copy(positionMs = 50_000), 105_000, 100_000))
    }

    @Test fun providersRecognizeDeezerVariants() {
        assertEquals("deezer", Providers.forPackage("deezer.android.app"))
        assertEquals("deezer", Providers.forPackage("deezer.android.app.hq"))
        assertEquals("spotify", Providers.forPackage("com.spotify.music"))
        assertNull(Providers.forPackage("deezer.android.appx"))
        assertNull(Providers.forPackage("com.google.android.youtube"))
    }

    @Test fun accentPrefersVividColors() {
        val gray = 0xFF808080.toInt()
        val red = 0xFFFF2020.toInt()
        // beaucoup de gris, quelques pixels rouges : le rouge l'emporte
        val c = Accent.fromPixels(IntArray(100) { if (it < 10) red else gray })!!
        assertTrue(((c shr 16) and 0xFF) > ((c shr 8) and 0xFF) + 30)
        assertNull(Accent.fromPixels(IntArray(0)))
        // image sombre : éclaircie
        val d = Accent.fromPixels(IntArray(10) { 0xFF200010.toInt() })!!
        assertTrue(maxOf((d shr 16) and 0xFF, (d shr 8) and 0xFF, d and 0xFF) >= 139)
    }

    @Test fun selectorPrefersPlaying() {
        val paused = track("A", playing = false)
        val playing = track("B")
        assertEquals("B", Selector.pick(listOf(paused, playing))!!.title)
        assertEquals("A", Selector.pick(listOf(paused))!!.title)
        assertNull(Selector.pick(listOf(track(" "))))
    }

    @Test fun templateRendersTokens() {
        val v = mapOf("title" to "Song", "artist" to "Art", "album" to "", "service" to "Deezer", "lyric" to "")
        assertEquals("Song — Art", Template.render("{title} — {artist}", v))
        assertEquals("Song", Template.render("{TITLE}", v))
        assertEquals("{inconnu}", Template.render("{inconnu}", v))
        // sans parole, le séparateur orphelin disparaît
        assertEquals("Song", Template.render("{title} — {lyric}", v))
        assertEquals("Song — la la", Template.render("{title} — {lyric}", v + ("lyric" to "la la")))
        assertEquals("", Template.render("{album}", v))
        assertTrue(LineTemplates(state = "♪ {lyric}").usesLyric())
        assertFalse(LineTemplates().usesLyric())
    }

    @Test fun mapUsesTemplatesAndNeverLeavesLinesEmpty() {
        val t = track("Song").copy(artist = "Art", album = null)
        val m = PresenceMapper.map(t, null, 1_000_000, LineTemplates("{artist}", "{lyric}", "{album}"), lyric = "hello there")!!
        assertEquals("Art", m.details)
        assertEquals("hello there", m.state)
        assertEquals("Deezer", m.largeText) // {album} vide → service
        val e = PresenceMapper.map(t, null, 1_000_000, LineTemplates("{album}", "{lyric}", "{lyric}"), lyric = "")!!
        assertEquals("Song", e.details) // ligne vide → titre
        assertEquals("Art", e.state)
        // valeurs par défaut = comportement d'origine
        val d = PresenceMapper.map(t, null, 1_000_000)!!
        assertEquals("Song", d.details); assertEquals("Art", d.state)
    }

    @Test fun lyricUpdatesBurstWithinDiscordWindow() {
        assertEquals(Long.MIN_VALUE, RateLimit.nextAllowed(emptyList(), true))
        assertEquals(1000 + RateLimit.MIN_GAP_MS, RateLimit.nextAllowed(listOf(1000L), false))
        assertEquals(1000 + RateLimit.LYRIC_MIN_GAP_MS, RateLimit.nextAllowed(listOf(1000L), true))
        assertEquals(20_250L, RateLimit.nextAllowed(listOf(0L, 1500L, 3000L, 4500L, 6000L), true))
        assertEquals(6000 + RateLimit.LYRIC_MIN_GAP_MS, RateLimit.nextAllowed(listOf(1500L, 3000L, 4500L, 6000L), true))
    }

    @Test fun titlesAreCleanedForCoverSearch() {
        assertEquals("Titre", Titles.clean("Titre (feat. X) - Remastered 2011"))
        assertEquals("Titre", Titles.clean("Titre [Live]"))
        assertEquals("Song", Titles.clean("Song feat. Someone"))
        assertEquals("(Intro)", Titles.clean("(Intro)"))
        assertEquals("A", Titles.firstArtist("A, B"))
        assertEquals("A", Titles.firstArtist("A & B"))
        assertEquals("Eminem", Titles.firstArtist("Eminem"))
        assertEquals("", Titles.firstArtist(null))
        assertTrue(Titles.sameArtist("Beyoncé", "BEYONCE"))
        assertTrue(Titles.sameArtist("Daft Punk", "Daft Punk, Pharrell"))
        assertFalse(Titles.sameArtist("Daft Punk", "Justice"))
        assertFalse(Titles.sameArtist("", "Justice"))
    }

    @Test fun updateMetaIsParsedStrictlyAndComparedByCode() {
        val sha = "a".repeat(64)
        val m = Update.parseMeta("""{"versionCode": 9, "versionName": "0.5.3", "sha256": "$sha"}""")!!
        assertEquals(9, m.versionCode); assertEquals("0.5.3", m.versionName); assertEquals(sha, m.sha256)
        assertNull(Update.parseMeta("""{"versionCode":9,"versionName":"0.5.3"}"""))           // empreinte absente
        assertNull(Update.parseMeta("""{"versionCode":9,"versionName":"x","sha256":"zz"}"""))  // empreinte invalide
        assertNull(Update.parseMeta("pas du json"))
        assertTrue(Update.isNewer(8, 9)); assertFalse(Update.isNewer(9, 9)); assertFalse(Update.isNewer(9, 8))
        assertEquals("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", Update.sha256Hex("abc".toByteArray()))
        assertTrue(Update.usable(listOf(Update.APK_ASSET, Update.META_ASSET), prerelease = false, draft = false))
        assertFalse(Update.usable(listOf(Update.APK_ASSET), prerelease = false, draft = false))
        assertFalse(Update.usable(listOf(Update.APK_ASSET, Update.META_ASSET), prerelease = true, draft = false))
    }

    /** Chaque texte passé à Tr.t / Tr.f dans l'application doit avoir sa traduction anglaise. */
    @Test fun everyTranslatedTextHasAnEnglishVersion() {
        val dir = java.io.File("src/main/java/com/musiccompagnon/app")
        val known = com.musiccompagnon.app.Tr.known()
        val missing = ArrayList<String>()
        for (f in dir.listFiles { x -> x.extension == "kt" && x.name != "Tr.kt" }!!) {
            for (m in Regex("Tr\\.[tf]\\(\"((?:[^\"\\\\]|\\\\.)*)\"").findAll(f.readText())) {
                val key = m.groupValues[1].replace("\\'", "'").replace("\\\"", "\"")
                if (key !in known) missing += f.name + ": " + key
            }
        }
        assertTrue("sans traduction : $missing", missing.isEmpty())
    }
}
