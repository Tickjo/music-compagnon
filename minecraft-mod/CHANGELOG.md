# Version 1.2.0 (mod) — personnalisation

- Styles d'overlay : Compact, Minimaliste, Classique (apparence d'origine, par défaut), Étendu, Moderne. Changement dans Paramètres > Overlay, avec aperçu en direct.
- Position libre : Paramètres > Overlay > « Déplacer à la souris » (écran dédié, aimantation aux marges/centre, clic droit ou Échap pour terminer). Position enregistrée en fraction de l'écran : identique à toutes les résolutions et échelles d'interface. Le déplacement n'est possible que dans cet écran.
- Couleurs : 10 presets (violet, bleu, cyan, vert, jaune, orange, rouge, rose, blanc, personnalisée avec teinte réglable) appliqués à l'overlay ET à tous les écrans (accent, fonds, bordures, barres, boutons, sélections). Aperçu dans Paramètres > Couleurs.
- Sauvegarde automatique : à chaque réglage (relâchement de la souris), à la fermeture des écrans et à l'arrêt du jeu ; config/musicoverlay.json, version 3 (anciens fichiers migrés sans perte).
- L'échelle de l'overlay est réduite automatiquement s'il ne tient pas dans l'écran.
- Clics : les zones cliquables sont désormais enregistrées pendant le rendu de chaque style (la géométrie des clics est toujours celle de l'affichage).
- Compact / Minimaliste : clic = lecture/pause, clic droit = menu.
Fichiers : hud/Overlay.java (réécrit : 5 styles), hud/Placement.java, screens/OverlayMoveScreen.java, screens/SettingsScreen.java, screens/ModScreen.java, ui/Theme.java, ui/Ui.java, ui/Widgets.java, config/ModConfig.java, config/ColorPreset.java, MusicOverlayClient.java, lang en/fr.

# Version 1.4.0 — temps par titre et volume synchronisé

Temps cumulés (6:15 / 7:59 pour un titre de 3 min) : l'élément média de Deezer enchaîne les titres sans coupure, son currentTime/duration cumulent donc les titres. Désormais : lecteur interne Deezer (getDuration/getPosition) en priorité, puis Media Session du titre courant (ignorée si périmée), puis élément média seulement s'il est cohérent avec elle.
Volume : lu et écrit via dzPlayer.getVolume/setVolume quand disponible (relu après écriture), sinon curseur, sinon élément média. Le curseur de volume n'étant dans la page qu'au survol, la lecture seule du curseur ne pouvait pas suivre le site.
Fichiers : extension/page/hook.js, tests, manifest (1.4.0).

# Version 1.3.3 — pause détectée sans délai

Échantillonnage rapide (0,3 s) avec envoi immédiat dès que l'état de lecture ou le titre change ; événements média (play/pause/ended/seeked) écoutés en capture ; fenêtre « temps figé » ramenée à 0,9 s (élément média) / 1,8 s (barre ou texte). Test : pause faite dans Deezer détectée < 0,9 s.
Fichiers : extension/page/hook.js, tests, manifest (1.3.3).

# Version 1.3.2 — pause : état de lecture sans décalage

Cause : l'état « lecture » était déduit en priorité du bouton puis du temps qui avance (fenêtre de 4,5 s). Après une pause, le lecteur restait « en lecture » plusieurs secondes : la barre continuait d'avancer côté mod puis sautait en arrière, l'icône changeait en retard, et la vérification de la commande pouvait échouer.
Correction : ordre des sources = Media Session (playbackState) > élément média réel (paused) > bouton exact > temps (fenêtre 2,2 s). Choix de l'élément média : celui qui joue, sinon le dernier lancé. Ligne « Sources » enrichie (session/media/bouton).
Fichiers : extension/page/hook.js, tests, manifest (1.3.2).

# Version 1.3.1 — bouton lecture/pause

Cause : les boutons « Écouter <titre> par <artiste> » des lignes visibles en bas de la page étaient pris pour le bouton du lecteur (zone « barre du bas » = 30 % inférieurs de l'écran). Lire l'état dessus donnait « en pause » en permanence, la commande n'était pas confirmée, puis le script cliquait ce bouton de ligne et lançait ce titre.
Correction : libellés exacts (Lecture/Pause…) uniquement. Fichiers : extension/page/hook.js, tests, manifest (1.3.1).

# Version 1.3 — lancement d'un titre sans toucher à la navigation

Problème : choisir un titre dans le menu Playlist faisait naviguer la page Deezer (pushState/popstate simulés),
cliquer des lignes et appeler history.back() : rechargements en boucle, titres qui changent seuls.
Correction : extension/page/hook.js appelle désormais directement le lecteur exposé par la page (`window.dzPlayer.play`),
sans navigation, sans clic sur la liste, avec index calculé depuis la playlist et résultat vérifié sur le titre réellement joué.
Si le lecteur n'est pas exposé : erreur « no_page_api » (rien n'est modifié). Un seul lancement à la fois (« busy »).
Fichiers : extension/page/hook.js, extension/tests/hook.test.js, extension/manifest.json (1.3.0), lang en/fr.

# Version 1.2 — détection d'extension obsolète (popup + Paramètres > Deezer)

# Version 1.1 — audit et corrections
