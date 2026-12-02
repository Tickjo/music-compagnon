# Music Compagnon

Application de bureau en Rust (avec interface graphique) qui remplace les deux anciens bridges Node.js :
**Discord Rich Presence** + **mod Minecraft Music Overlay**, à partir de **Deezer Web dans Brave**.
Plus de Node.js, de terminal ni de `start-bridge` : on lance l'application, tout démarre.

```
Deezer Web (Brave) ── extension Brave ── ws://127.0.0.1:47653 ──► Music Compagnon
                                                                    ├─► Discord (Rich Presence)
Mod Minecraft Fabric 1.21.11 ◄──────── ws://127.0.0.1:47653 ───────┘
```

Deezer n'est lu qu'**une seule fois** (par l'extension) ; l'état est distribué à Discord et à Minecraft.

## Interface

- **Tableau de bord** : état de Brave (extension), de Deezer, de Discord et du mod Minecraft ; musique en cours (pochette, titre,
  artiste, album, progression) ; boutons Précédent / Lecture-Pause / Suivant et volume.
- **Fonctionnalités** : interrupteurs ON/OFF pour *Discord Rich Presence* et *Intégration Minecraft* (la communication avec Deezer et la
  synchronisation musicale ne se désactivent plus : elles sont toujours actives), l'overlay et la barre des tâches Windows, puis
  *Démarrage automatique des services*, *Rester en arrière-plan* et *Lancer avec Windows*.
- **Paramètres** : port local et identifiant d'application Discord (marqués « ne pas modifier »), jeton de l'extension (afficher / copier / régénérer), type d'affichage du statut, **couleur du thème de l'application** (10 préréglages + teinte libre, mêmes couleurs et mêmes formules de palette que l'overlay Minecraft) (les réglages de l'overlay Windows, avec aperçu en direct, sont dans *Fonctionnalités*, juste sous son interrupteur).
- **Tuto d'installation** : pas à pas illustré de l'extension Brave au mod Minecraft (boutons « Préparer l'extension » — elle est embarquée dans l'exécutable —, « Copier mon jeton », « Installer le mod dans Minecraft » — le .jar du mod est embarqué lui aussi et copié dans `%APPDATA%\\.minecraft\\mods`, ancienne version remplacée —, « Exporter le fichier .jar » pour les autres lanceurs, « Ouvrir le dossier mods »), avec des « ✔ fait » en direct (extension, Discord, mod connectés).
- **Journal** : les événements récents (plus besoin de console). Sous Windows, aucune fenêtre de terminal ne s'ouvre.
- Bouton **Démarrer / Arrêter les services** (en bas à gauche) : coupe tout d'un coup.

Tout est enregistré automatiquement (`%USERPROFILE%\.music-overlay\compagnon.json`) et retrouvé au lancement suivant.

### Ce que fait réellement chaque interrupteur

| Interrupteur sur OFF | Effet réel |
|---|---|
| Discord Rich Presence | statut vidé, connexion à Discord fermée, plus aucune tentative de reconnexion |
| Intégration Minecraft | les connexions du mod sont fermées et refusées |
| Démarrage automatique | au lancement, les services restent arrêtés jusqu'au bouton « Démarrer » |

Le serveur local reste toujours ouvert (l'extension Brave s'y connecte en permanence). Désactiver un service n'affecte pas les autres.

## Plusieurs plateformes en même temps (Deezer, Spotify, YouTube, Twitch)

*Tableau de bord → Plateformes musicales* : une pastille par plateforme, que l'on active / désactive librement (au moins une reste active). Les changements sont immédiats et sauvegardés (`deezer_enabled`, `spotify_enabled`, `youtube_enabled`, `twitch_enabled` dans `compagnon.json`). Par défaut : Deezer et Spotify activés, YouTube et Twitch désactivés. Seul le tableau de bord permet de les activer ou désactiver (plus d'interrupteurs dans *Fonctionnalités*).

- **Source affichée** : overlay Windows, barre des tâches, Discord, mod Minecraft et Stream Deck suivent UNE source : la plateforme qui a **démarré une lecture en dernier**. Elle reste la source tant qu'elle joue (aucun va-et-vient quand l'autre plateforme envoie ses mises à jour) ; si elle se met en pause et qu'une autre joue, celle-ci prend le relais ; si tout est en pause, la source courante reste affichée. La pastille « · source » l'indique.
- **Discord** : l'identifiant d'application (donc le nom affiché par Discord) suit la source. Valeurs par défaut : Spotify `1572584915520716850`, YouTube `1572724079423787198`, Twitch `1572724280112980119` ; une valeur vidée revient à celle de la plateforme.
- **Commandes** (lecture, suivant, volume…) : envoyées à la plateforme source. **Playlists** : toujours Deezer, même quand une autre plateforme est la source.
- **Aucun mélange** : un état d'une plateforme non activée est ignoré (champ `provider`, absent = Deezer pour les anciens scripts) ; désactiver la source efface son état partout.
- **Anciens réglages** : un fichier sans ces champs garde son comportement (Deezer + Spotify actifs ; YouTube / Twitch seulement si c'était la plateforme choisie).
- **Protocole** : `platform` (source ; champ `playlists` en plus quand Deezer est actif sans être la source) et `platforms` (liste des actives, envoyé à l'extension). Le mod et l'extension ignorent ce qu'ils ne connaissent pas.

## Détails Spotify Web et YouTube / Twitch

*Tableau de bord → Plateforme musicale* : un bouton **Deezer** / **Spotify**. Le choix s'applique tout de suite (sans redémarrage) à **toutes** les intégrations — overlay Windows, barre des tâches, Discord Rich Presence, mod Minecraft — et est sauvegardé (`platform` dans `compagnon.json`, `deezer` par défaut).

- **Une seule extension Brave** : elle injecte `page/hook.js` sur deezer.com et `page/spotify.js` sur open.spotify.com. L'application lui indique la plateforme active ; seuls les onglets de cette plateforme sont relayés (commandes comprises).
- **Aucun mélange** : à la bascule, l'état, les paroles et le statut Discord de l'ancienne plateforme sont effacés partout immédiatement ; un état tardif de l'autre plateforme est ignoré par le cœur Rust (champ `provider`, absent = Deezer pour les anciens scripts).
- **Spotify : ce qui est utilisé** — uniquement ce que le lecteur web expose : Media Session du navigateur + éléments `data-testid` du lecteur (titre, artiste, pochette, temps, boutons, curseurs). **Pas d'API Spotify, pas de compte développeur, pas de jeton Spotify.** Lecture/pause, suivant/précédent, seek et volume sont vérifiés par l'état réel (échec explicite sinon).
- **Playlists : uniquement Deezer.** Avec Spotify, le menu Playlists du mod affiche seulement « Uniquement disponible pour Deezer » (le cœur Rust répond `unsupported_platform` et ne transmet rien à l'extension, qui refuse aussi ces commandes). Une tentative de lecture des playlists dans l'interface web de Spotify a été essayée puis **retirée** : elle déclenchait des lectures parasites.
- **Autres limites Spotify** : les sélecteurs du lecteur peuvent changer — console de l'onglet : `__MO_DIAG__()`. La pochette Spotify est acceptée depuis `scdn.co` / `spotifycdn.com` (HTTPS).
- Déconnexion / indisponibilité : onglet fermé → état vidé ; aucun onglet de la plateforme → le tableau de bord indique « Ouvre open.spotify.com dans Brave », les commandes répondent `no_spotify_tab`.
- Protocole : nouveau message `{"type":"platform","platform":"deezer|spotify"}` (envoyé à la connexion et à chaque changement) ; les anciens clients l'ignorent.

## YouTube et Twitch (nouvelles plateformes)

Même principe que Spotify : *Tableau de bord → Plateforme musicale* propose maintenant **Deezer / Spotify / YouTube / Twitch** ; on les active ou désactive uniquement depuis le tableau de bord. Désactivée, une plateforme disparaît du sélecteur, ses états sont ignorés, et si c'était la source choisie l'application repasse tout de suite sur Deezer (sauvegardé, même après redémarrage).
- **Une seule extension** : `page/video.js` (moteur commun) + `page/youtube.js` (youtube.com et music.youtube.com) / `page/twitch.js` (twitch.tv). **Aucune API ni clé YouTube/Twitch, aucun compte** : métadonnées du lecteur de la page (`#movie_player.getVideoData()`, Media Session du navigateur, titre de l'onglet, `[data-a-target="stream-title"]` sur Twitch) et élément `<video>` standard.
- **YouTube** : titre, chaîne (en « artiste »), pochette `i.ytimg.com`, lecture/pause, position/durée, volume, seek ; suivant/précédent via les boutons du lecteur de la page (visibles seulement) ; publicités : le titre du contenu est conservé, pas de position pendant la pub ; directs : pas de barre de position.
- **Twitch** : on affiche ce que tu regardes — titre du direct, chaîne en « artiste », miniature du direct (`static-cdn.jtvnw.net`), lecture/pause, volume ; seek seulement pour les rediffusions ; **pas de suivant/précédent** (erreur explicite). Playlists : Deezer uniquement.
- Chaque commande est vérifiée par l'état réel (échec explicite sinon, jamais de faux succès). Console de l'onglet : `__MO_DIAG__()`.
- **Discord** : comme pour Spotify, un identifiant d'application par plateforme (*Paramètres → Identifiant YouTube / Twitch*), nom Discord « YouTube » / « Twitch » ; vide = identifiant par défaut de la plateforme.
- **Mod Minecraft** : textes « Ouvre YouTube/Twitch dans Brave », nom du service dans l'overlay, pochettes YouTube/Twitch autorisées ; playlists « Uniquement disponible pour Deezer ».
- **Non vérifié** : les vrais sites. Les tests (`extension/tests/video.test.js`, 19 groupes) utilisent des **faux lecteurs** ; les sélecteurs de YouTube/Twitch ne sont pas garantis (ils peuvent changer) et la miniature Twitch suit un format d'adresse connu mais non testé en réel.

## Assistant de première installation

Au tout premier lancement (pas de `compagnon.json`), une fenêtre plein écran remplace le menu. Écrans (textes imposés, avec captures dans `assets/tuto/`) : **1. Installer l'extension dans le navigateur** (« Télécharger l'extension » dépose le dossier `music-compagnon-extension` dans Téléchargements, sinon Documents, sinon `~/.music-overlay/extension` ; l'étape b indique d'entrer `[navigateur]://extensions` dans le navigateur (adresses copiables ; l'ouverture automatique de la page des extensions n'a pas fonctionné chez l'utilisateur, les boutons ont été retirés)) → **2. Connecter l'extension** (copier le jeton, statut « Bridge : connecté ») → **3. Options facultatives** (deux cases : mod Minecraft, Stream Deck ; la case faite passe en vert ; « Ignorer » termine) → **4 / 4 bis** (mod : « Télécharger le mod » ; Stream Deck : installation automatique du plugin), retour à l'écran 3 → **5. Terminé**. « Suivant » est toujours cliquable (le bridge n'est plus un verrou). La progression est sauvegardée (`setup_step`) ; l'onglet *Tuto d'installation* affiche les mêmes écrans, avec « Relancer l'assistant ». Les anciens boutons « installer dans mods » / « exporter le jar » ne sont plus dans l'interface (texte imposé) ; leurs fonctions restent dans `extension_pack.rs`. Non vérifié sur Windows : détection des navigateurs via le registre (App Paths), ouverture de l'explorateur, dossier Téléchargements localisé.

## Nom affiché sur Discord (Deezer / Spotify / YouTube / Twitch)

Discord affiche le **nom de l'application Discord** (« Écoute Deezer »). Pour que Spotify s'affiche correctement :
1. <https://discord.com/developers/applications> → *New Application* → nom **Spotify** (la bannière et le texte viennent de ce nom).
2. Copie son *Application ID*, colle-le dans *Paramètres → Identifiant Spotify* puis *Appliquer*.
L'application bascule toute seule d'identifiant selon la plateforme choisie. (Renommer l'unique application en « Music Compagnon » est l'autre option, mais le nom ne suit alors pas la plateforme.)

## Version 2 : raccourcis clavier et Discord

- **Raccourcis clavier globaux** (*Paramètres → Raccourcis clavier*), vides par défaut : lecture/pause, suivant/précédent, ±10 s, volume (pas réglable, barre affichée sur l'overlay), silence, chaque interrupteur (Discord, overlay, Minecraft, paroles, barre des tâches, plateformes), chaque option de l'overlay, taille / opacité / style / déplacement de l'overlay, menu des playlists. Cliquer « Définir » puis presser la combinaison (Échap annule). Une combinaison doit contenir Ctrl, Alt ou Win (ou être une touche F1–F24). Un raccourci déjà pris (autre application ou autre action) est signalé en rouge sans bloquer les autres. Windows : `RegisterHotKey` ; les raccourcis sont suspendus pendant la saisie.
- **Statut Discord « Regarde »** en plus de « Joue à » / « Écoute », au choix **par plateforme**.
- **Pause visible** : « ⏸ En pause · Artiste » au lieu de retirer le statut (case à décocher pour l'ancien comportement). Lecteur fermé / aucun titre : le statut est toujours retiré après 5 s.
- **Titres cliquables** : le titre (`details_url`) et la pochette (`large_url`) de l'activité Discord ouvrent le titre Spotify/Deezer, la vidéo YouTube ou la chaîne Twitch. Lien Deezer : identifiant du titre si le lecteur le donne, sinon recherche du titre sur Deezer.

## Version 27 : type de couleur de l'overlay Windows
Réglages de l'overlay (onglet Fonctionnalités) → **Type de couleur** : *Couleur unie* (comme avant, par défaut), *Dégradé de couleur* (deux couleurs au choix + sens haut/bas ou gauche/droite ; couleur 1 en haut ou à gauche) et *Arc en ciel* (bandes qui défilent, un tour en 8 s ; immobile si « Animations » est décoché). Concerne l'overlay Windows uniquement (le mod Minecraft garde sa couleur unie). Les fenêtres annexes (playlists, barre des tâches) gardent la couleur 1.

## Version 28 : mises à jour, démarrage Windows, Defender
**Mises à jour (tu décides quand les pousser à tout le monde).** Chaque installation lit une annonce `update.json` (au démarrage puis toutes les 6 h), affiche un bandeau « Mise à jour disponible » avec un bouton *Installer* (télécharge, vérifie, remplace l'exécutable, puis *Redémarrer maintenant*). Réglage : Paramètres → Mises à jour. Sécurité : l'annonce est signée (Ed25519) avec TA clé secrète ; le programme refuse toute annonce ou tout fichier dont la signature ou l'empreinte SHA-256 ne correspond pas.
Mise en place (une seule fois) :
1. `cargo run --release --bin mc-release -- keygen` → crée `update_secret_key.txt` (à garder pour toi, JAMAIS dans le zip ni sur GitHub) et affiche la clé publique.
2. Écrire la clé publique dans `assets/update_public_key.txt` et l'adresse de l'annonce (ex. `https://github.com/TOI/music-compagnon/releases/latest/download/update.json`) dans `assets/update_url.txt`, puis recompiler. Tant que l'un des deux est vide, les mises à jour sont désactivées. Cette première version doit être donnée à tout le monde à la main ; ensuite tout passe par les mises à jour.
Pour chaque nouvelle version : augmenter `version` dans `Cargo.toml` (ex. 1.4.0), compiler en release, puis `mc-release sign --exe target/release/music-compagnon.exe --version 1.4.0 --url https://…/music-compagnon.exe --notes "ce qui change"` → publier l'exécutable à l'adresse `--url`, PUIS `update.json` à l'adresse des mises à jour (GitHub Releases convient : https, gratuit). Les installations existantes la proposent dans les 6 h (ou « Rechercher maintenant »).
**Démarrage avec Windows.** L'entrée de démarrage est écrite par l'API du registre (plus de `reg.exe`) et ré-inscrite à chaque lancement (répare un exécutable déplacé / renommé, ou une entrée retirée par un antivirus). Un lancement automatique ou après mise à jour attend jusqu'à 10 s que l'ancienne instance se termine ; la détection « déjà lancée » libérait mal ses poignées (corrigé). `startup.log` (dossier de configuration) note chaque étape du démarrage : à m'envoyer si ça rate encore.
**Windows Defender.** Le panneau de la barre des tâches lançait un PowerShell masqué (`-ExecutionPolicy Bypass -EncodedCommand`, `Add-Type`) en boucle : c'est exactement le profil de comportement que Defender juge malveillant. Il est remplacé par l'API UI Automation native (aucun processus lancé). Infos de version ajoutées à l'exécutable.

## Correctifs v22

- **Plusieurs fenêtres YouTube** (ou Deezer, Spotify, Twitch) : c'est l'onglet **au premier plan** du navigateur qui est pris en compte (puis celui qui joue, puis le plus récent). Fini la bascule en boucle. Aller dans un jeu ne change rien : le dernier onglet vu reste la référence.
- **Fenêtre « egui window »** : un redessin demandé vers l'overlay ou le panneau de la barre des tâches alors que cette fenêtre n'existait pas faisait créer à egui une fenêtre vide par défaut. Le redessin n'est plus demandé que si la fenêtre existe.
- **Playlists** : à la fermeture, la fenêtre est cachée tout de suite (plus de clignotement).
- **Discord en pause** : le chrono est écrit dans le texte (« ⏸ En pause 0:33 / 3:21 · Artiste »). Discord n'a pas de pause : sa barre de progression avance toute seule dès qu'elle reçoit des horodatages ; il est donc impossible de la figer, d'où le texte.
- **Overlay cliquable** activé par défaut (nouvelles installations) ; bouton « Réinitialiser » à côté de chaque identifiant Discord.
- **Tuto / assistant** : boutons « Installer dans Brave / Chrome / Edge » : prépare l'extension, copie son dossier et ouvre la page des extensions. Un navigateur interdit qu'un programme installe une extension à sa place : il reste à activer le mode développeur et à coller le chemin.

## Plugin Stream Deck

Dossier `streamdeck/com.musiccompagnon.deck.sdPlugin` (SDK Elgato v2, Node 20 fourni par Stream Deck, aucune configuration : le plugin lit `bridge.json`, port et jeton, dans `%USERPROFILE%\.music-overlay`).
- **Installation** : étape « Stream Deck (facultatif) » de l'assistant et du tuto, bouton **« Installer le plugin dans Stream Deck »** : le plugin (embarqué dans l'exécutable, avec sa dépendance `ws`) est copié dans `%APPDATA%\Elgato\StreamDeck\Plugins\com.musiccompagnon.deck.sdPlugin` (version précédente remplacée) ; quitte puis relance Stream Deck, catégorie « Music Compagnon ». À la main : copie le dossier au même endroit. (Ou zippe le dossier et renomme en `.streamDeckPlugin`.) Stream Deck 6.4+ requis.
- **Touches de lecture** : Lecture/Pause (icône selon l'état), Suivant, Précédent, « En cours de lecture » (titre + pochette ; appuyer = lecture/pause), **Volume + / −** avec un **pas réglable** (1 à 50 %, 10 % par défaut, dans les options de la touche). Quand tu changes le volume depuis le Stream Deck, l'**overlay** (tous les styles, même Compact et Minimaliste) affiche sa barre de volume pendant ~2 s, même s'il n'est pas cliquable. Marche avec toutes les plateformes ; touche « Appli ? » / « Brave ? » = Music Compagnon ou l'extension non connectés ; alerte (croix) si une commande échoue.
- **Touches regroupées, avec options** (inspecteur de propriétés de la touche, `pi/settings.html`) :
  - **Plateforme** : Deezer, Spotify, YouTube ou Twitch au choix ; ON/OFF en direct ; refuse de couper la dernière plateforme active (alerte).
  - **Option de l'overlay** : une touche, une option au choix parmi les 12 interrupteurs (animations, seulement en lecture, pochette, titre, artiste, album, progression, boutons, service, paroles, cliquable, déplacer au clic gauche).
  - **Taille de l'overlay** et **Opacité de l'overlay** : valeur affichée en direct, sens (+ / −) et **pas** (1 à 50 %) au choix ; bornes 60–200 % et 20–100 %. Mets deux touches (une « + », une « − »).
  - **Style de l'overlay** : suivant ou précédent, en boucle (Compact, Minimaliste, Classique, Étendu, Moderne) ; la touche affiche le style courant.
  - **Déplacer l'overlay** : active / termine le mode déplacement (barre « Glisse l'overlay… Terminé »). Réservé au cas où « Déplacer en maintenant le clic gauche » est **désactivé** et l'overlay activé : sinon la touche affiche « Clic gauche » / « Overlay OFF » et l'appui donne une alerte.
  - **Menu playlists** : ouvre le menu, ou le ramène au premier plan s'il est déjà ouvert.
- **Touches « Interrupteur : … »** (5) : Overlay Windows, Discord, Minecraft, Paroles, Barre des tâches (ON / OFF en direct, même code que *Fonctionnalités*, sauvegarde comprise). Les interrupteurs « Démarrage automatique », « Arrière-plan » et « Lancer avec Windows » ne sont plus proposés sur le Stream Deck (le pont les accepte encore, pour les anciens plugins).
- **Côté application** : nouveau rôle `streamdeck` sur le pont local (mêmes jeton et localhost), actif tant que l'interrupteur Deezer/Spotify est actif ; il peut envoyer lecture/pause/suivant/précédent/volume/position `{"type":"set","feature":…}` (liste blanche d'interrupteurs) et `{"type":"deck","op":…}` (`platform`, `option`, `adjust` taille/opacité, `style`, `ui` playlists/déplacer ; tout est validé et borné côté application), jamais les commandes de playlists elles-mêmes.
- **Vérifié ici** : 2 tests du pont (rôle, refus, relais, résultats isolés du mod) + tests avec le vrai gestionnaire (chaque interrupteur, plateforme, option, taille/opacité bornées, style en boucle, demandes playlists/déplacer et clignotement du volume agissent sur le vrai réglage et la sauvegarde) + test de bout en bout avec le VRAI plugin, le vrai pont Rust, une fausse extension et un **faux** logiciel Stream Deck. **Non vérifié** : un vrai Stream Deck / le logiciel Elgato (manifeste et inspecteur de propriétés conformes à la documentation mais jamais chargés par le logiciel ; l'inspecteur a été vérifié dans un navigateur avec une fausse socket).

## Playlists (overlay Windows et Minecraft)

Un bouton « playlists » (à gauche du bouton menu, **au même endroit** sur l'overlay Windows et sur l'overlay Minecraft, styles Classique / Étendu / Moderne) ouvre l'écran des playlists. La fenêtre Windows reprend la mise en page de l'écran du mod : colonne de gauche = playlists (« Liste de lecture actuelle » en tête, pochette, titre, nombre de titres), colonne de droite = titres (pochette, titre, artiste, durée, titre en cours en surbrillance), boutons Aléatoire / Réessayer / Fermer, clic sur un titre = lecture à partir de ce titre, molette pour défiler. Le même bouton existe dans le Tableau de bord (« Playlists »). Elle passe par l'extension Brave (Deezer ouvert et connecté) et explique clairement quand Deezer n'est pas activé, que Brave n'est pas connecté ou que Deezer n'est pas prêt.

## Discord : plusieurs applications, aucun changement de connexion

Une connexion Discord par plateforme active reste ouverte en permanence (une par application Discord : Deezer, Spotify…). Quand la source change (Spotify démarre pendant que Deezer jouait), seul le statut change de connexion : l'ancienne est vidée tout de suite, la nouvelle affiche le morceau — plus de déconnexion / reconnexion qui prenait plusieurs secondes.

## Correctifs de cette version

- **Pause / lecture** : l'ordre est explicite (jamais « inverser ») ; les clics répétés ne s'empilent plus ; l'extension revérifie l'état réel du lecteur avant chaque essai (une étiquette de bouton périmée ne provoque plus « 3 s de lecture puis pause »).
- **Paroles en retard** : la latence de l'extension (horodatage `ts`) est rattrapée ; le lissage du mod converge au lieu de garder indéfiniment un retard ; l'overlay se redessine toutes les 100 ms quand une ligne est affichée.
- **Déplacement dans le morceau** : la clé des paroles n'inclut plus la durée (que le lecteur corrige en cours de morceau) : les paroles ne disparaissent plus / ne sont plus redemandées.
- **Overlay compact** : la barre de progression reste mais n'est plus cliquable.
- **Volume Spotify** : plusieurs méthodes (champ natif, glissé souris, clavier) selon ce que la page accepte.

## Overlay musical Windows et barre des tâches (nouveautés)

Deux interrupteurs **indépendants** (onglet *Fonctionnalités → Affichage sur Windows*), désactivés par défaut, sauvegardés et restaurés au lancement.
Ils réutilisent le même `Hub` que Discord et Minecraft : **aucune seconde lecture de Deezer**, et une pochette n'est téléchargée qu'une fois pour toutes les fenêtres.

### Overlay musical permanent — identique à celui du mod Minecraft
Fenêtre indépendante (sans bordure, fond transparent, toujours au premier plan, absente de la barre des tâches) qui reprend **le même overlay que le mod** : mêmes réglages, mêmes plages, mêmes valeurs par défaut, mêmes formules de couleurs, mêmes dimensions (portage de `Overlay.java`, `Placement.java`, `Theme.java`, `Icon.java`).
- **5 styles** : Compact, Minimaliste, Classique (défaut), Étendu, Moderne (dégradé, halo de pochette, tête de barre lumineuse).
- **7 positions** : 6 préréglages (marge 6, « bas centre » relevé de 46) + position libre (fraction de l'espace libre de l'écran principal, donc conservée si la résolution change).
- **Couleur** : 10 préréglages + teinte libre ; **taille** 60–200 % (réduite automatiquement si elle ne tient pas à l'écran) ; **opacité** 20–100 % ; animations (apparition/glissement, fondu au changement de morceau, égaliseur, pulsation, survol) ; « seulement pendant la lecture » (4 s de grâce) ; afficher/masquer pochette, titre, artiste, album, progression, boutons, nom du service.
- **Boutons** (option « Overlay cliquable ») : précédent, lecture/pause, suivant, volume (popup réglable), barre de progression cliquable, menu (rouvre Music Compagnon) ; clic sur le panneau des styles compact/minimaliste = lecture/pause, clic droit = menu. Par défaut les clics **traversent** l'overlay tant que « Déplacer en maintenant le clic gauche » est décoché (voir plus bas). En mode cliquable, la fenêtre épouse exactement le panneau.
- **Déplacement libre** (case « Déplacer en maintenant le clic gauche », **activée par défaut**) : clic gauche maintenu sur le panneau puis glisse, à tout moment, sans passer par les réglages ; la position est enregistrée et l'overlay s'aimante aux marges. Les boutons et les barres gardent leur clic. Contrepartie : l'overlay capte alors les clics sur son panneau ; décoche la case pour qu'ils le traversent.
- **Police** : liste des polices installées (Windows : `C:\Windows\Fonts`) dans les réglages de l'overlay, bouton « Réinitialiser la police » (retour à la police par défaut de l'application). Ne change que l'overlay ; la police par défaut sert de secours pour les caractères absents de la police choisie.
- **Titre / Artiste** : les cases fonctionnent maintenant dans les 5 styles (avant, seul le style Classique les respectait).
- **Opacité** : sous Windows, le rendu est maintenant en DirectX 12 avec composition transparente (avant : fenêtre opaque, fond transparent = noir, d'où l'overlay « plus sombre » au lieu d'être transparent ; l'avertissement `Transparent window was requested…` du journal le signalait). Le contour du panneau n'est plus dessiné en plein sous le fond. Si DirectX 12 est indisponible, l'application se rabat sur le rendu par défaut (journal : « rendu DirectX 12 transparent indisponible ») et l'overlay n'est alors pas transparent.
- **Déplacer** : *Fonctionnalités → Overlay → Déplacer l'overlay* : glisse l'overlay (il s'aimante aux marges et au centre quand tu le lâches), « Réinitialiser » (haut droite), « Terminé ». Position enregistrée automatiquement. Un **aperçu en direct** est affiché dans les réglages.
- **ON** : la fenêtre est créée. **OFF** : elle est détruite. Sans effet sur Deezer, Discord, Minecraft, barre des tâches.
- Thème de l'overlay et thème de l'application sont deux réglages **indépendants**.

**Différences avec le mod (inévitables)** : la police est celle d'egui, pas la police pixel de Minecraft (largeurs de texte légèrement différentes, texte lissé) ; les coins sont lissés ; « Afficher dans les menus » n'a pas de sens hors du jeu ; l'overlay se place sur l'**écran principal** ; le menu du mod est remplacé par l'ouverture de la fenêtre de Music Compagnon. Le style Étendu reproduit à l'identique la disposition du mod, où les boutons chevauchent le bas de la pochette.

### Paroles (overlay Minecraft et overlay Windows)
Interrupteur *Fonctionnalités → Paroles* (activé par défaut) + case « Paroles » dans les réglages de chaque overlay. Quand le titre change, l'application demande les paroles **synchronisées** à [LRCLIB](https://lrclib.net) (service public, sans compte) et les transmet aux deux overlays, qui affichent la ligne en cours sous le panneau (styles Classique, Étendu et Moderne ; pas de place dans Compact et Minimaliste). Pas de paroles synchronisées trouvées (ou pas d'internet) : rien n'est affiché, sans erreur. Seules les paroles horodatées sont gérées. **Confidentialité** : LRCLIB reçoit le titre, l'artiste, l'album et la durée du morceau, rien d'autre ; OFF = plus aucune requête. Les paroles appartiennent à leurs ayants droit : elles sont affichées, jamais enregistrées sur le disque (simple cache mémoire de 64 morceaux).

**Limites Windows** : un jeu en **plein écran exclusif** peut masquer n'importe quelle fenêtre — l'overlay est alors invisible. Il reste visible en fenêtré et en **plein écran fenêtré sans bordure**. Il ne prend pas le focus à l'ouverture.

### Exécution en arrière-plan (zone de notification Windows)
Option **« Rester en arrière-plan »** (activée par défaut) : fermer la fenêtre la masque ; Music Compagnon continue dans les icônes à droite de la barre des tâches (Discord, Minecraft, overlay, barre des tâches restent actifs). Clic gauche sur l'icône : rouvre la fenêtre. Clic droit : *Ouvrir* / *Quitter*. « Lancer avec Windows » démarre maintenant directement masqué (`--minimized`). Option désactivée ou icône indisponible : fermer la fenêtre quitte l'application (jamais de fenêtre introuvable). Hors Windows : pas d'icône, fermer quitte.
**Non vérifié** : tout le code de l'icône est écrit pour Windows et n'a pas pu être compilé ni exécuté ici ; le démarrage masqué se fait après quelques images affichées (un bref éclair de fenêtre est possible).

### Panneau de contrôle dans la barre des tâches Windows
Un vrai panneau posé **dans** la barre des tâches (comme les flyouts multimédias) : pochette, titre, artiste (tronqués par « … »), boutons **précédent / lecture-pause / suivant**, fine ligne de progression. **Un clic sur le panneau ouvre un menu au-dessus de la barre** : l'overlay « moderne » (mêmes couleurs, police et échelle que ton overlay, avec boutons, barre de progression cliquable, volume, playlists et « Ouvrir Music Compagnon »). Il se referme en recliquant sur le panneau ou en cliquant ailleurs. Le panneau est transparent (seuls pochette, texte et boutons sont dessinés) ; le menu a le gris du thème Windows et la couleur d'accentuation de Windows. À chaque nouvelle musique, une carte « ♪ En lecture : » (pochette, titre, artiste) glisse au-dessus du panneau pendant ~4 s. Aucune bordure, croix ni ombre. Le texte suit le thème clair/sombre de Windows.
- **Fonctionnement** : petite fenêtre sans bordure, transparente, qui ne prend jamais le focus (`WS_EX_NOACTIVATE`, `WS_EX_TOOLWINDOW`), placée au-dessus de la partie libre de la barre (`Shell_TrayWnd`) et remise au premier plan toutes les ~500 ms (le menu aussi) (Windows remonte la barre au-dessus des fenêtres « toujours au premier plan » dès qu'on la clique). Aucune dépendance ajoutée.
- **Icônes de la barre** : un petit PowerShell masqué (UI Automation, relu ~5 fois par seconde, le panneau réagit dès qu'une fenêtre s'ouvre ou se ferme) mesure l'étendue des icônes d'applications. Si elles touchent le panneau (trop d'icônes), il **rétrécit** pour tenir dans la place libre (minimum 170 px à 100 % : pochette, début du titre, boutons ; l'animation « En lecture » suit la même largeur, sans le libellé quand elle est étroite). Côté gauche il reste avant les icônes si possible, sinon il se pose juste après ; côté droit il garde son bord droit. S'il n'y a vraiment plus la place avant la zone de notification, il se masque et la pastille indique « Masqué : barre trop remplie » (avec un conseil dans les réglages). Sans résultat (PowerShell bloqué), le panneau reste où tu l'as demandé.
- **Réglages** (*Fonctionnalités → Panneau de la barre des tâches*) : côté **Gauche** (défaut, la place libre de Windows 11 aux icônes centrées) ou **Droite** (avant la zone de notification), **distance au bord** en pixels (à augmenter si le panneau chevauche le bouton Widgets ou les icônes), ligne de progression.
- **Affichage** : seulement quand une musique est détectée ; masqué en plein écran / mode présentation, avec une barre verticale ou masquée automatiquement. Suit l'échelle d'affichage (DPI) et rétrécit si la barre est basse.
- **System Media Transport Controls (SMTC)**, conservé sous le même interrupteur : titre, artiste, pochette, durée, position et état dans le panneau multimédia de Windows (touches média, volume, écran de verrouillage).
- **Supprimé** : l'ancien système qui renommait la fenêtre principale en « ♪ Titre — Artiste ».
- **OFF** : le panneau est détruit, la session multimédia vidée puis retirée. Sous Linux (développement) SMTC passe par MPRIS et le panneau est simulé en bas de l'écran.
- **Limites** : Brave publie sa propre session multimédia (Windows peut afficher « Brave » et « Music Compagnon »). Sans interface (`--headless`), SMTC est indisponible. Le panneau n'est pas affiché avec une barre verticale. **Non testé sous Windows ici** : placement réel, ordre d'empilement, DPI multi-écrans, détection du plein écran, thème clair (voir le tableau de vérification).

## Plugin Stream Deck

Dossier `streamdeck/com.musiccompagnon.deck.sdPlugin` (SDK Elgato v2, Node 20 fourni par Stream Deck, aucune configuration : le plugin lit `bridge.json`, port et jeton, dans `%USERPROFILE%\.music-overlay`).
- **Installation** : copie le dossier `com.musiccompagnon.deck.sdPlugin` dans `%APPDATA%\Elgato\StreamDeck\Plugins\`, redémarre Stream Deck, catégorie « Music Compagnon ». (Ou zippe le dossier et renomme en `.streamDeckPlugin`.) Stream Deck 6.4+ requis.
- **Touches de lecture** : Lecture/Pause (icône selon l'état), Suivant, Précédent, Volume + / − (pas de 10 %), « En cours de lecture » (titre + pochette ; appuyer = lecture/pause). Marche avec toutes les plateformes, la barre de couleur indique la plateforme. Touche « Appli ? » / « Brave ? » = Music Compagnon ou l'extension non connectés ; alerte (croix) si une commande échoue.
- **Touches « Interrupteur : … »** (10) : Overlay Windows, Discord, Minecraft, Paroles, Barre des tâches, Démarrage automatique, Arrière-plan, Lancer avec Windows, YouTube, Twitch. Chacune affiche **ON / OFF en direct** (vert/rouge, y compris si tu changes l'option dans l'application) ; un appui inverse l'option exactement comme dans *Fonctionnalités* (même code, sauvegarde comprise). Fonctionne même sans extension Brave.
- **Côté application** : nouveau rôle `streamdeck` sur le pont local (mêmes jeton et localhost), actif tant que l'interrupteur Deezer/Spotify est actif ; il peut envoyer lecture/pause/suivant/précédent/volume/position et `{"type":"set","feature":…}` (liste blanche de 10 interrupteurs), jamais les playlists.
- **Vérifié ici** : 2 tests du pont (rôle, refus, relais, résultats isolés du mod) + 1 test avec le vrai gestionnaire (chaque interrupteur agit sur le vrai réglage et la sauvegarde) + test de bout en bout avec le VRAI plugin, le vrai pont Rust, une fausse extension et un **faux** logiciel Stream Deck. **Non vérifié** : un vrai Stream Deck / le logiciel Elgato (manifeste conforme à la documentation mais jamais chargé par le logiciel).

## Playlists (overlay Windows et Minecraft)

Un bouton « playlists » (à gauche du bouton menu, **au même endroit** sur l'overlay Windows et sur l'overlay Minecraft, styles Classique / Étendu / Moderne) ouvre l'écran des playlists. La fenêtre Windows reprend la mise en page de l'écran du mod : colonne de gauche = playlists (« Liste de lecture actuelle » en tête, pochette, titre, nombre de titres), colonne de droite = titres (pochette, titre, artiste, durée, titre en cours en surbrillance), boutons Aléatoire / Réessayer / Fermer, clic sur un titre = lecture à partir de ce titre, molette pour défiler. Le même bouton existe dans le Tableau de bord (« Playlists »). Elle passe par l'extension Brave (Deezer ouvert et connecté) et explique clairement quand Deezer n'est pas activé, que Brave n'est pas connecté ou que Deezer n'est pas prêt.

## Discord : plusieurs applications, aucun changement de connexion

Une connexion Discord par plateforme active reste ouverte en permanence (une par application Discord : Deezer, Spotify…). Quand la source change (Spotify démarre pendant que Deezer jouait), seul le statut change de connexion : l'ancienne est vidée tout de suite, la nouvelle affiche le morceau — plus de déconnexion / reconnexion qui prenait plusieurs secondes.

## Correctifs de cette version

- **Pause / lecture** : l'ordre est explicite (jamais « inverser ») ; les clics répétés ne s'empilent plus ; l'extension revérifie l'état réel du lecteur avant chaque essai (une étiquette de bouton périmée ne provoque plus « 3 s de lecture puis pause »).
- **Paroles en retard** : la latence de l'extension (horodatage `ts`) est rattrapée ; le lissage du mod converge au lieu de garder indéfiniment un retard ; l'overlay se redessine toutes les 100 ms quand une ligne est affichée.
- **Déplacement dans le morceau** : la clé des paroles n'inclut plus la durée (que le lecteur corrige en cours de morceau) : les paroles ne disparaissent plus / ne sont plus redemandées.
- **Overlay compact** : la barre de progression reste mais n'est plus cliquable.
- **Volume Spotify** : plusieurs méthodes (champ natif, glissé souris, clavier) selon ce que la page accepte.

## Overlay musical Windows et barre des tâches (nouveautés)

Deux interrupteurs **indépendants** (onglet *Fonctionnalités → Affichage sur Windows*), désactivés par défaut, sauvegardés et restaurés au lancement.
Ils réutilisent le même `Hub` que Discord et Minecraft : **aucune seconde lecture de Deezer**, et une pochette n'est téléchargée qu'une fois pour toutes les fenêtres.

### Overlay musical permanent — identique à celui du mod Minecraft
Fenêtre indépendante (sans bordure, fond transparent, toujours au premier plan, absente de la barre des tâches) qui reprend **le même overlay que le mod** : mêmes réglages, mêmes plages, mêmes valeurs par défaut, mêmes formules de couleurs, mêmes dimensions (portage de `Overlay.java`, `Placement.java`, `Theme.java`, `Icon.java`).
- **5 styles** : Compact, Minimaliste, Classique (défaut), Étendu, Moderne (dégradé, halo de pochette, tête de barre lumineuse).
- **7 positions** : 6 préréglages (marge 6, « bas centre » relevé de 46) + position libre (fraction de l'espace libre de l'écran principal, donc conservée si la résolution change).
- **Couleur** : 10 préréglages + teinte libre ; **taille** 60–200 % (réduite automatiquement si elle ne tient pas à l'écran) ; **opacité** 20–100 % ; animations (apparition/glissement, fondu au changement de morceau, égaliseur, pulsation, survol) ; « seulement pendant la lecture » (4 s de grâce) ; afficher/masquer pochette, titre, artiste, album, progression, boutons, nom du service.
- **Boutons** (option « Overlay cliquable ») : précédent, lecture/pause, suivant, volume (popup réglable), barre de progression cliquable, menu (rouvre Music Compagnon) ; clic sur le panneau des styles compact/minimaliste = lecture/pause, clic droit = menu. Par défaut les clics **traversent** l'overlay tant que « Déplacer en maintenant le clic gauche » est décoché (voir plus bas). En mode cliquable, la fenêtre épouse exactement le panneau.
- **Déplacement libre** (case « Déplacer en maintenant le clic gauche », **activée par défaut**) : clic gauche maintenu sur le panneau puis glisse, à tout moment, sans passer par les réglages ; la position est enregistrée et l'overlay s'aimante aux marges. Les boutons et les barres gardent leur clic. Contrepartie : l'overlay capte alors les clics sur son panneau ; décoche la case pour qu'ils le traversent.
- **Police** : liste des polices installées (Windows : `C:\Windows\Fonts`) dans les réglages de l'overlay, bouton « Réinitialiser la police » (retour à la police par défaut de l'application). Ne change que l'overlay ; la police par défaut sert de secours pour les caractères absents de la police choisie.
- **Titre / Artiste** : les cases fonctionnent maintenant dans les 5 styles (avant, seul le style Classique les respectait).
- **Opacité** : sous Windows, le rendu est maintenant en DirectX 12 avec composition transparente (avant : fenêtre opaque, fond transparent = noir, d'où l'overlay « plus sombre » au lieu d'être transparent ; l'avertissement `Transparent window was requested…` du journal le signalait). Le contour du panneau n'est plus dessiné en plein sous le fond. Si DirectX 12 est indisponible, l'application se rabat sur le rendu par défaut (journal : « rendu DirectX 12 transparent indisponible ») et l'overlay n'est alors pas transparent.
- **Déplacer** : *Fonctionnalités → Overlay → Déplacer l'overlay* : glisse l'overlay (il s'aimante aux marges et au centre quand tu le lâches), « Réinitialiser » (haut droite), « Terminé ». Position enregistrée automatiquement. Un **aperçu en direct** est affiché dans les réglages.
- **ON** : la fenêtre est créée. **OFF** : elle est détruite. Sans effet sur Deezer, Discord, Minecraft, barre des tâches.
- Thème de l'overlay et thème de l'application sont deux réglages **indépendants**.

**Différences avec le mod (inévitables)** : la police est celle d'egui, pas la police pixel de Minecraft (largeurs de texte légèrement différentes, texte lissé) ; les coins sont lissés ; « Afficher dans les menus » n'a pas de sens hors du jeu ; l'overlay se place sur l'**écran principal** ; le menu du mod est remplacé par l'ouverture de la fenêtre de Music Compagnon. Le style Étendu reproduit à l'identique la disposition du mod, où les boutons chevauchent le bas de la pochette.

### Paroles (overlay Minecraft et overlay Windows)
Interrupteur *Fonctionnalités → Paroles* (activé par défaut) + case « Paroles » dans les réglages de chaque overlay. Quand le titre change, l'application demande les paroles **synchronisées** à [LRCLIB](https://lrclib.net) (service public, sans compte) et les transmet aux deux overlays, qui affichent la ligne en cours sous le panneau (styles Classique, Étendu et Moderne ; pas de place dans Compact et Minimaliste). Pas de paroles synchronisées trouvées (ou pas d'internet) : rien n'est affiché, sans erreur. Seules les paroles horodatées sont gérées. **Confidentialité** : LRCLIB reçoit le titre, l'artiste, l'album et la durée du morceau, rien d'autre ; OFF = plus aucune requête. Les paroles appartiennent à leurs ayants droit : elles sont affichées, jamais enregistrées sur le disque (simple cache mémoire de 64 morceaux).

**Limites Windows** : un jeu en **plein écran exclusif** peut masquer n'importe quelle fenêtre — l'overlay est alors invisible. Il reste visible en fenêtré et en **plein écran fenêtré sans bordure**. Il ne prend pas le focus à l'ouverture.

### Exécution en arrière-plan (zone de notification Windows)
Option **« Rester en arrière-plan »** (activée par défaut) : fermer la fenêtre la masque ; Music Compagnon continue dans les icônes à droite de la barre des tâches (Discord, Minecraft, overlay, barre des tâches restent actifs). Clic gauche sur l'icône : rouvre la fenêtre. Clic droit : *Ouvrir* / *Quitter*. « Lancer avec Windows » démarre maintenant directement masqué (`--minimized`). Option désactivée ou icône indisponible : fermer la fenêtre quitte l'application (jamais de fenêtre introuvable). Hors Windows : pas d'icône, fermer quitte.
**Non vérifié** : tout le code de l'icône est écrit pour Windows et n'a pas pu être compilé ni exécuté ici ; le démarrage masqué se fait après quelques images affichées (un bref éclair de fenêtre est possible).

### Barre des tâches Windows (contrôles multimédias)
Windows **ne permet pas d'écrire du texte dans la barre des tâches elle-même** ; aucune fausse barre n'est créée. Ce qui est réellement fourni, avec les interfaces natives :
- **System Media Transport Controls (SMTC)** : titre, artiste, album, pochette, durée, position et état lecture/pause dans le panneau multimédia de Windows (touches média, réglage du volume, écran de verrouillage). Les boutons de ce panneau (lecture/pause, suivant, précédent, position) commandent Deezer.
- **Titre de la fenêtre** « ♪ Titre — Artiste · Music Compagnon », visible dans l'aperçu au survol du bouton de la barre des tâches et dans Alt+Tab.
- **OFF** : la session multimédia est vidée puis retirée, le titre redevient normal. Arrêt de la musique ou fermeture de Brave : état « arrêté », informations effacées.
- Sous Linux (développement), la même fonction passe par MPRIS.

**Limites** : Brave publie déjà sa propre session multimédia pour Deezer ; Windows peut donc afficher deux entrées (« Brave » et « Music Compagnon »). Le titre de fenêtre peut ne pas se rafraîchir tant que la fenêtre est réduite. Sans interface (`--headless`) la session SMTC est indisponible (elle exige une fenêtre).

### Précision de la position Spotify et rectangle blanc de l'overlay
- **Retard d'une seconde (Spotify)** : Spotify n'affiche le temps qu'en secondes entières ; l'extension utilise désormais l'élément média de la page (précision à la milliseconde) ou, à défaut, affine la lecture du compteur à chaque changement de seconde (écart mesuré ≤ 0,2 s sur le faux lecteur).
- **Rectangle blanc derrière l'overlay Windows (opacité < 1)** : sa taille correspondait exactement à la taille initiale de la fenêtre (232×40). La fenêtre est maintenant créée en 1×1 puis mise à sa vraie taille dès la première image. **Non vérifiable ici (Windows)** : à confirmer de ton côté.

### Ce qui a été vérifié (et ce qui ne l'a pas été)
| Vérifié ici (Linux, écran virtuel + gestionnaire de fenêtres, bus de session réel) | Non vérifié (aucun Windows disponible) |
|---|---|
| 87 tests Rust (logique, rendu sans fenêtre des 5 styles, clics, géométrie, intégration avec vrais WebSocket et faux Discord, non-régression) ; 18 groupes (Deezer) + 12 (Spotify, faux lecteur) + 7 (choix de plateforme du service worker) de tests de l'extension ; bascule Deezer↔Spotify vue en vrai dans l'application (écran virtuel) : bouton, persistance au redémarrage, overlay, rien de l'ancienne plateforme conservé | Compilation et exécution sous Windows (cible indisponible ici), SMTC réel, icône de zone de notification, démarrage masqué, transparence réelle sous Windows (réglage DirectX 12 + DirectComposition non testable ici ; mélange d'opacité vérifié au pixel sous Linux avec compositeur), liste des polices et glisser libre sous Windows (testés sous Linux : police, glisser, clics traversants) |
| Script Spotify sur un faux lecteur reprenant les `data-testid` connus (état, commandes vérifiées, échecs explicites), repli sans Media Session | **Le vrai open.spotify.com** (non accessible ici) : si Spotify a changé son DOM, la Media Session sert de repli et `__MO_DIAG__()` indique quoi corriger ; compte Spotify réel |
| Fenêtre overlay créée / détruite par l'interrupteur, tailles exactes des 5 styles, position par défaut, premier plan, clics traversants, mode cliquable (précédent/lecture/suivant/seek/volume envoyés à Deezer, popup de volume), mode déplacement (glisser, position libre enregistrée, Réinitialiser, Terminé), thème appliqué | Visibilité au-dessus des vrais jeux, plein écran exclusif, plusieurs écrans réels |
| Paroles : analyse LRC, clé de morceau, envoi au mod, retrait au changement de morceau et à OFF (zéro requête), bande de paroles de l'overlay Windows vue en vrai (3 styles) ; partie réseau du mod Java compilée avec des substituts Fabric et testée (12 vérifications, clé identique à l'application) | **Accès réel à lrclib.net** (le bac à sable n'y accède pas : le service a été simulé), **dessin des paroles dans Minecraft** et écran de paramètres du mod (le mod n'a pas pu être compilé avec Gradle/Fabric ici) |
| Session multimédia publiée (titre, artiste, album, durée, état), boutons système → commandes Deezer, retrait à OFF et à la fermeture, titre de fenêtre | Pochette dans le panneau Windows (téléchargée par Windows), rafraîchissement du titre fenêtre réduite |

## État d'avancement (honnête)

| Élément | État |
|---|---|
| Cœur Rust, protocole identique à l'ancien bridge, Discord, interrupteurs, sauvegarde | fait ; **tests Rust (`cargo test`) + tests de l'extension (`node extension/tests/{hook,spotify,video,background}.test.js`)** (dont 12 d'intégration sur les interrupteurs avec vrais WebSockets et faux Discord) |
| Interface graphique | fait ; lancée et vérifiée sous Linux (écran virtuel) avec de vrais clics ; **pas encore vue sous Windows** |
| Discord réel | testé uniquement avec un **faux Discord** — à valider avec ton Discord |
| Brave / extension, mod Minecraft | extension et mod **inchangés** (mêmes messages) ; **non lancés ici** (le mod : seuls des textes « bridge » → « Music Compagnon ») |
| Mod : bouton « Aléatoire » (menu playlists) | écrit ; extension (test OK) et validation Rust (test OK) vérifiées ; **code Java non compilé ici**. L'activation du mode aléatoire de Deezer pour la suite de la playlist est « au mieux » : départ aléatoire garanti, la suite dépend du bouton aléatoire de Deezer (non vérifié sur le vrai site) |
| Pochette | décodage testé ; téléchargement depuis Deezer **non testé ici** (réseau bloqué) |
| Exécutable Windows, JAR du mod | **non produits ici** → `build-windows.bat` / GitHub Actions |
| « Lancer avec Windows » | écrit mais **non testable sous Linux** (clé de registre `Run`) |
| Icône dans la zone de notification | écrite (crate `tray-icon`), logique « fermer = masquer » testée ; **jamais exécutée** (pas de Windows ici) |
| Mod : liste de lecture actuelle (menu playlists) | extension testée (lecture de la file du lecteur Deezer, noms d'API **devinés** avec plusieurs variantes, journalisés si introuvables) ; **Java non compilé** |
| Ancien code Node | conservé seulement pour le bridge : `legacy/bridge-node/` (à supprimer une fois tout validé) |

## Installation

1. **Compiler** (une fois) : installe Rust (https://rustup.rs) puis lance `build-windows.bat` → `target\release\music-compagnon.exe`, avec son icône (`assets/logo.ico`, intégrée par `build.rs` à la compilation ; si le compilateur de ressources manque, un avertissement s'affiche et l'exe est simplement sans icône).
   (Ou GitHub Actions : `.github/workflows/build.yml`, non testé.)
2. **Lancer** `music-compagnon.exe`. Au premier lancement il crée `%USERPROFILE%\.music-overlay\` :
   `bridge.json` (port 47653 + jeton, **même format que l'ancien bridge**, lu automatiquement par le mod) et `compagnon.json`.
3. **Extension Brave** : dossier `extension/` → `brave://extensions` → mode développeur → « Charger l'extension non empaquetée ».
   Dans l'application : *Paramètres → Jeton → Copier*, puis colle-le **une fois** dans le popup de l'extension.
   **Désactive l'ancienne extension Discord** : une seule extension doit lire Deezer.
4. **Mod Minecraft** : `cd minecraft-mod && gradlew build` (JDK 25) → `build/libs/*.jar` dans `mods/` (Fabric 1.21.11).

Options en ligne de commande (facultatif) : `--headless` (sans interface), `--show-token`, `--help`.

## Réglages (`compagnon.json`)

| Clé | Rôle |
|---|---|
| `platform` | `deezer` (défaut), `spotify`, `youtube` ou `twitch` : source de toutes les intégrations (retombe sur `deezer` si la plateforme est désactivée) |
| `deezer_enabled`, `spotify_enabled`, `youtube_enabled`, `twitch_enabled` | plateformes actives (plusieurs possibles ; Deezer et Spotify par défaut) |
| `setup_step` | assistant de première installation : 0-2 = étape en cours, 3 = terminé (absent = installation existante = terminé) |
| `discord_enabled`, `minecraft_enabled` | interrupteurs (les anciennes clés `deezer_enabled` / `sync_enabled` sont ignorées) |
| `autostart_services`, `launch_with_windows`, `run_in_background` | démarrage et arrière-plan |
| `theme_color`, `theme_hue` | couleur du thème de l'application |
| `lyrics_enabled` | paroles (activé par défaut) ; `overlay.show_lyrics` / `showLyrics` (mod) : case par overlay |
| `overlay_enabled`, `taskbar_enabled` | overlay Windows, barre des tâches (désactivés par défaut) |
| `overlay` (objet) | style, position, couleur, taille, opacité, animations, options d'affichage, `clickable` : mêmes champs que `ModConfig` du mod (anciennes clés `overlay_scale`, etc. ignorées) |
| `discord_client_id` | application Discord (Rich Presence) : son **nom** s'affiche sur Discord (« Écoute Deezer ») |
| `discord_client_id_spotify`, `_youtube`, `_twitch` | application Discord propre à la plateforme (nommée **Spotify** / **YouTube** / **Twitch**), valeurs par défaut fournies ; vide = valeur par défaut de la plateforme |
| `discord_activity_type` | Type d'activité par défaut : `2` = « Écoute », `0` = « Joue à », `3` = « Regarde ». |
| `discord_activity_types` | Type propre à une plateforme (`{"youtube": 3, "twitch": 3}`) ; absent = valeur par défaut ci-dessus. Réglé dans *Paramètres*. |
| `discord_show_paused` | `true` (défaut) : en pause, le statut reste affiché (« ⏸ En pause · Artiste »). `false` : retiré après 5 s (ancien comportement). |
| `hotkeys` | Raccourcis clavier globaux (`{"next": "Ctrl+Alt+Right"}`), vide par défaut. Réglés dans *Paramètres → Raccourcis clavier*. |
| `hotkey_volume_step` | Pas du volume des raccourcis, en % (1–25, défaut 5). |

## Différences volontaires avec l'ancien comportement

- Une reprise de lecture < 5 s après une pause annule bien le vidage du statut (avant, le statut pouvait disparaître en pleine lecture).
- Discord se reconnecte tout seul si on le ferme puis le rouvre.
- YouTube / YouTube Music et tout ce qui concernait le téléphone ont été retirés (Spotify revient, en version Spotify Web, voir plus haut) ; les anciens réglages téléphone d'un `compagnon.json` existant sont supprimés au premier lancement.

## Sécurité

Bridge local : `127.0.0.1` seulement, origine d'extension obligatoire pour les navigateurs, jeton (comparaison à temps constant), 4 Mo max,
commandes en liste blanche, aucun jeton dans le journal. Le jeton reste dans `bridge.json` (le mod Java doit pouvoir le lire ; fichier dans ton
profil utilisateur). Les pochettes ne sont téléchargées que depuis `*.dzcdn.net` / `*.deezer.com` en https.
**Les jetons des anciens fichiers fournis sont à considérer comme compromis** (le nouveau jeton se régénère dans *Paramètres*).

## Dépannage

| Symptôme | Piste |
|---|---|
| Bandeau « le port 47653 est déjà utilisé » | une 2e instance ou l'ancien bridge Node tourne : ferme-le, puis « Réessayer » |
| Mod : « Music Compagnon non lancé » | lance l'application, vérifie que *Intégration Minecraft* est sur ON et que les services sont démarrés |
| Mod : « Jeton introuvable » | lance l'application une fois (crée `bridge.json`) |
| Extension refusée (4403 / 4503) | jeton incorrect → copie-le depuis *Paramètres* ; |
| Pas de statut Discord | Discord Desktop ouvert ? (pas le navigateur) ; *Discord Rich Presence* sur ON ; onglet *Journal* |
| Statut « Joue à » au lieu de « Écoute » | *Paramètres → Affichage du statut* |
| Spotify : rien ne s'affiche | ouvre open.spotify.com dans Brave, lance une lecture, recharge l'onglet (F5) ; sinon console → `__MO_DIAG__()` |
| Pas de pochette | réseau / domaine non autorisé : le reste fonctionne |

## Développement

`cargo test`. Structure : `src/{bridge,config,feed,state,manager,gui,cover,logbuf,autostart,media,extension_pack}.rs`, `src/gui/{overlay,covers,tuto}.rs`, `src/discord/{ipc,presence}.rs`,
`tests/{bridge,manager,media_overlay}.rs`, `extension/tests/{hook,spotify,background}.test.js`, `assets/` (logo.svg/png/ico), `extension/`, `minecraft-mod/`, `legacy/bridge-node/`.
Le logo (casque + égaliseur) sert d'icône de fenêtre ; l'icône de l'`.exe` dans l'Explorateur n'est pas intégrée (`assets/logo.ico` est prêt pour ça).


## Instance unique
Relancer Music Compagnon alors qu'elle tourne déjà (même réduite dans la zone de notification) demande à l'instance existante de se montrer (comme « Ouvrir » dans l'icône de notification) au lieu d'en ouvrir une seconde (Windows ; pas d'effet avec `--minimized`).
