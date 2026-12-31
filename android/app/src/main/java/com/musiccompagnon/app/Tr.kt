package com.musiccompagnon.app

import java.util.Locale

/**
 * Langue de l'interface : français si le téléphone est en français, anglais sinon. Les textes du code sont écrits en français ;
 * `t` renvoie l'anglais du dictionnaire (ou le français lui-même s'il n'y figure pas). `f` remplace les `{}` du modèle, dans l'ordre.
 */
object Tr {
    @Volatile var english: Boolean = !Locale.getDefault().language.equals("fr", ignoreCase = true)

    fun t(fr: String): String = if (english) EN[fr] ?: fr else fr

    fun f(fr: String, vararg args: Any?): String {
        var out = t(fr)
        for (a in args) out = out.replaceFirst("{}", a.toString())
        return out
    }

    fun known(): Set<String> = EN.keys

    private val EN = mapOf(
        "Désactivé" to "Disabled",
        "Activé" to "Enabled",
        "Erreur Discord : {}" to "Discord error: {}",
        "SDK Discord non inclus dans cette version de l'appli (voir le README)" to "Discord SDK not included in this version of the app (see the README)",
        "Ouvre l'appli Music Compagnon une fois après chaque redémarrage du téléphone pour activer Discord" to "Open the Music Compagnon app once after every phone restart to enable Discord",
        "Prêt — rien ne joue" to "Ready — nothing playing",
        "Prêt — en pause" to "Ready — paused",
        "Pas d'identifiant Discord pour {} dans cette version de l'appli" to "No Discord ID for {} in this version of the app",
        "Le SDK Discord n'a pas pu démarrer" to "The Discord SDK couldn't start",
        "Envoyé à Discord : {}" to "Sent to Discord: {}",
        "Paroles indisponibles (réseau ?)" to "Lyrics unavailable (network?)",
        "Pas de paroles synchronisées pour ce morceau" to "No synced lyrics for this track",
        "Recherche des paroles…" to "Searching for lyrics…",
        "Reste affichée tant que ta musique est partagée sur Discord." to "Stays shown while your music is shared on Discord.",
        "Lien Discord" to "Discord link",
        "Prêt : lance un morceau dans Deezer ou Spotify" to "Ready: play a track in Deezer or Spotify",
        "Statut Discord activé" to "Discord status on",
        "Statut Discord" to "Discord status",
        "Désactiver" to "Turn off",
        "Autoriser la lecture de la musique" to "Allow reading the music",
        "Android demande l'accès aux notifications pour voir ce que joue Deezer ou Spotify. Aucune notification n'est lue." to "Android asks for notification access to see what Deezer or Spotify is playing. No notification is read.",
        "Autoriser l'accès" to "Allow access",
        "Affiche ta musique sur ton profil, depuis ce téléphone." to "Shows your music on your profile, from this phone.",
        "L'application Discord doit être installée et connectée sur ce téléphone." to "The Discord app must be installed and signed in on this phone.",
        "Si le statut s'arrête écran éteint, retire Music Compagnon des optimisations de batterie dans les réglages d'Android." to "If the status stops while the screen is off, remove Music Compagnon from battery optimizations in Android's settings.",
        "Titre du morceau" to "Track title",
        "Artiste" to "Artist",
        "Album" to "Album",
        "Les paroles défilent ici" to "The lyrics scroll here",
        "Affichage du statut" to "Status display",
        "Choisis ce qui s'affiche sur chaque ligne. Touche une variable pour l'ajouter." to "Choose what shows on each line. Tap a variable to add it.",
        "Info-bulle de la pochette" to "Cover tooltip",
        "Aperçu" to "Preview",
        "Rétablir" to "Restore",
        "Les paroles en direct changent le statut à chaque ligne, avec au moins 4 secondes entre deux envois (limite de Discord)." to "Live lyrics change the status on every line, with at least 4 seconds between updates (Discord's limit).",
        "Économie de batterie" to "Battery saver",
        "La notification et le service ne tournent que lorsque Deezer ou Spotify a une session ouverte ; ils s'éteignent seuls sinon et reviennent dès qu'un lecteur démarre." to "The notification and service only run while Deezer or Spotify has an open session; otherwise they turn off by themselves and come back as soon as a player starts.",
        "Mises à jour" to "Updates",
        "Version installée : " to "Installed version: ",
        "Version {} disponible" to "Version {} available",
        "Télécharger et installer" to "Download and install",
        "Rechercher maintenant" to "Check now",
        "Rechercher automatiquement" to "Check automatically",
        "Recherche…" to "Checking…",
        "L'application est à jour." to "The app is up to date.",
        "Recherche impossible (réseau ?)" to "Check failed (network?)",
        "Autorise l'installation depuis Music Compagnon, puis reviens et appuie de nouveau." to "Allow installs from Music Compagnon, then come back and tap again.",
        "Téléchargement…" to "Downloading…",
        "Téléchargé : confirme l'installation." to "Downloaded: confirm the installation.",
        "Échec du téléchargement : " to "Download failed: ",
        "empreinte incorrecte" to "checksum mismatch",
        "Activer / désactiver d'un geste" to "Turn on / off with one gesture",
        "Ajoute la tuile « Statut Discord » à tes réglages rapides (balaye l'écran vers le bas). Tant que le statut est actif, une notification avec son icône reste affichée, avec un bouton « Désactiver »." to "Adds the \"Discord status\" tile to your quick settings (swipe down). While the status is on, a notification with its icon stays shown, with a \"Turn off\" button.",
        "Tuile ajoutée" to "Tile added",
        "Ajouter la tuile" to "Add the tile",
        "Ouvre les réglages rapides, touche le crayon et glisse « Statut Discord » dans ta barre." to "Open quick settings, tap the pencil and drag \"Discord status\" into your bar.",
        "Rien ne joue" to "Nothing playing",
        "Lance un morceau dans Deezer ou Spotify." to "Play a track in Deezer or Spotify.",
        "Diagnostic : accès " to "Diagnostics: access ",
        "actif" to "on",
        "inactif" to "off",
        " · sessions vues : " to " · sessions seen: ",
        "aucune" to "none",
        "Pochette" to "Cover",
        "Accueil" to "Home",
        "Réglages" to "Settings",
        "Batterie" to "Battery",
        "Aucune notification n'est lue." to "No notification is read.",
        "Tout s'arrête quand aucun lecteur n'est ouvert." to "Everything stops when no player is open.",
        "Un bouton dans les réglages rapides du téléphone." to "A button in the phone's quick settings.",
    )
}
