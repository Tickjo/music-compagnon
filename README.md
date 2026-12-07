# Music Compagnon

Application Windows qui affiche ta musique partout : **statut Discord**, **overlay sur le bureau**, **panneau dans la barre des tâches** et **overlay dans Minecraft**. Elle lit la musique une seule fois, dans ton navigateur (Deezer, Spotify, YouTube ou Twitch), et la distribue à tout le reste. On lance l'application et tout démarre.


## Ce que ça fait

- **Discord** : ton titre en cours dans ton statut (« Écoute », « Joue à » ou « Regarde », au choix par plateforme), titre et pochette cliquables, pause visible.
- **Overlay Windows** : Toujours au premier plan. 5 styles, couleur unie, dégradé, arc-en-ciel ou couleur de la pochette, taille, opacité, position libre, boutons cliquables, paroles synchronisées. Tout est customisable.
- **Barre des tâches** : panneau de contrôle (pochette, titre, boutons précédent / lecture / suivant) et publication dans le panneau multimédia de Windows (touches média).
- **Minecraft** : overlay et menu de contrôle dans le jeu, avec les playlists Deezer.
- **Stream Deck** : touches de lecture, volume, interrupteurs, réglages de l'overlay.
- **Overlay de stream** : une page web locale (titre, pochette, paroles) à ajouter comme source navigateur dans OBS.
- **Spotify officiel** (optionnel) : lecture par ton compte Spotify, sans la page web.
- **Raccourcis clavier globaux** pour presque tout.
- **Mises à jour automatiques** : une bannière te propose la nouvelle version, un clic suffit.

## Installation

1. Télécharge **`Music-Compagnon-Setup.exe`** sur la page [Releases](https://github.com/Tickjo/music-compagnon/releases/latest) et lance-le : l'installation se fait pour ton compte Windows seulement (aucun droit administrateur), ajoute Music Compagnon au menu Démarrer (raccourci Bureau et lancement avec Windows en option), et il se désinstalle depuis *Paramètres → Applications*. L'application se met ensuite à jour toute seule. (`music-compagnon.exe` seul reste disponible, version portable.)
2. Lance Music Compagnon. Au premier lancement, un assistant te guide pas à pas :
   1. **Extension du navigateur** : clique sur « Télécharger l'extension », ouvre la page des extensions de ton navigateur (`brave://extensions`, `chrome://extensions`, `edge://extensions`…), active le mode développeur, puis « Charger l'extension non empaquetée » et choisis le dossier.
   2. **Connexion** : copie ton jeton dans l'application et colle-le une fois dans la fenêtre de l'extension.
   3. **Options** : mod Minecraft et plugin Stream Deck, si tu en as besoin.
3. Ouvre Deezer, Spotify, YouTube ou Twitch dans ce navigateur et lance une musique.

L'assistant reste disponible dans l'onglet **Tuto d'installation**.

> **Windows affiche un avertissement ?** L'application n'est pas signée par un éditeur reconnu, donc SmartScreen ou Defender peuvent la signaler. Clique sur « Informations complémentaires » puis « Exécuter quand même ». Si Defender la met en quarantaine, restaure-la depuis l'historique de protection et ajoute une exclusion pour son dossier.

### Mod Minecraft

Le mod (Fabric 1.21.11) est intégré à l'application. Dans l'assistant : « Installer le mod dans Minecraft » le copie dans `%APPDATA%\.minecraft\mods`. Avec un autre lanceur, utilise « Exporter le fichier .jar » et dépose-le dans le dossier `mods` de ton instance. L'application doit être lancée pour que le mod fonctionne.

### Plugin Stream Deck

Dans l'assistant (ou l'onglet Tuto), « Installer le plugin dans Stream Deck », puis relance le logiciel Stream Deck : les touches sont dans la catégorie « Music Compagnon ». Stream Deck 6.4 ou plus récent. Aucune configuration : le plugin trouve tout seul le port et le jeton.

## Utilisation

- **Tableau de bord** : état de la connexion avec le navigateur, Discord et Minecraft, musique en cours, boutons de lecture et volume. C'est ici que tu choisis les **plateformes actives** (Deezer, Spotify, YouTube, Twitch).
- **Fonctionnalités** : interrupteurs de Discord, Minecraft, de l'overlay Windows et de la barre des tâches, avec leurs réglages juste dessous. L'overlay et la barre des tâches sont désactivés par défaut.
- **Paramètres** : démarrage, communication avec l'extension, Discord, raccourcis clavier, thème de l'application, mises à jour.
- **Journal** : ce qui se passe en coulisses, utile en cas de souci.

Tout est enregistré automatiquement dans `%USERPROFILE%\.music-overlay\`.

### Plusieurs plateformes à la fois

Active autant de plateformes que tu veux dans le tableau de bord. Tout (Discord, overlay, barre des tâches, Minecraft, Stream Deck) suit **celle qui a démarré une lecture en dernier** ; elle reste la source tant qu'elle joue. Les commandes (lecture, suivant, volume) vont à cette plateforme. Les playlists sont réservées à Deezer. Seul l'onglet **au premier plan** du navigateur est pris en compte quand plusieurs fenêtres sont ouvertes.

### Discord

Il faut l'application Discord (pas la version navigateur) ouverte. Discord affiche le nom de l'« application » liée au statut : Music Compagnon en fournit une par plateforme. Pour utiliser les tiennes, crée-les sur le [portail développeur Discord](https://discord.com/developers/applications) (le nom de l'application est le texte affiché), puis colle l'identifiant dans *Paramètres → Discord*. Discord ne gère pas la pause : en pause, le statut indique « ⏸ En pause » avec le temps écrit dans le texte.

### Overlay Windows

*Fonctionnalités → Overlay*. Styles : Compact, Minimaliste, Classique, Étendu, Moderne. Réglages : couleur (unie, dégradé avec sens haut/bas ou gauche/droite, arc-en-ciel animé, ou « Couleur de la pochette » qui suit chaque morceau), taille 60–200 %, opacité 20–100 %, position (6 préréglages ou libre), police, éléments affichés, animations, paroles. Par défaut, maintiens le clic gauche sur l'overlay pour le déplacer ; décoche cette option pour que les clics le traversent. Un aperçu en direct est affiché dans les réglages.

Un jeu en **plein écran exclusif** peut masquer l'overlay ; il reste visible en fenêtré ou en plein écran sans bordure.

### Paroles

Les paroles synchronisées sont demandées à [LRCLIB](https://lrclib.net) (service public, sans compte) : titre, artiste, album et durée sont envoyés, rien d'autre. Elles s'affichent sous l'overlay (styles Classique, Étendu et Moderne). Interrupteur dans *Fonctionnalités*.

### Overlay de stream (OBS)

*Fonctionnalités → Streaming*, active l'interrupteur et copie l'adresse. Dans OBS : Sources → + → Navigateur, colle l'adresse (largeur 520, hauteur 220). Le fond est transparent. Options à ajouter à l'adresse (`?cover=0&lyrics=0`…) : `cover=0` (sans pochette), `lyrics=0` (sans paroles), `bar=0` (sans barre), `accent=0` (sans couleur de pochette), `color=ff8800` (couleur fixe), `size=1.5` (taille), `bg=0.3` (opacité du fond), `align=right`, `always=1` (visible même sans musique). La page n'est accessible que depuis ton PC. L'interrupteur existe aussi dans le Stream Deck et les raccourcis clavier.

### Spotify officiel (optionnel)

*Paramètres → Spotify (compte)*. Pour lire Spotify sans la page web (application Spotify sur PC ou téléphone) : crée gratuitement une application sur [developer.spotify.com/dashboard](https://developer.spotify.com/dashboard) avec l'adresse de retour affichée dans l'application, colle son Client ID, puis « Se connecter ». Les commandes (pause, suivant, volume) demandent un compte Spotify Premium ; la lecture seule fonctionne sans. Seul un jeton révocable est enregistré (pas de mot de passe). Les playlists restent propres à Deezer.

### Raccourcis clavier

*Paramètres → Raccourcis clavier* : clique sur « Définir » puis appuie sur la combinaison (Échap annule). Elle doit contenir Ctrl, Alt ou Win, ou être une touche F1 à F24. Un raccourci déjà pris par une autre application est signalé en rouge.

### Mises à jour

L'application cherche une nouvelle version peu après son démarrage, puis toutes les heures. Quand il y en a une, une notification Windows (désactivable) et une bannière apparaissent : **Installer**, puis **Redémarrer maintenant**. Le fichier est vérifié avant d'être installé (signature et empreinte), et l'exécutable est remplacé à sa place, donc ton raccourci ou ton icône sur le Bureau ne bougent pas. Réglage et bouton « Rechercher maintenant » : *Paramètres → Mises à jour*.

## Dépannage

| Symptôme | Piste |
|---|---|
| « Le port 47653 est déjà utilisé » | Une autre instance tourne : ferme-la, puis « Réessayer ». |
| Rien ne s'affiche | Ouvre la plateforme dans le navigateur de l'extension et lance une musique ; recharge l'onglet (F5). |
| Extension refusée | Jeton incorrect : copie-le à nouveau depuis *Paramètres* et colle-le dans l'extension. |
| Pas de statut Discord | Discord (application) ouvert ? « Discord » activé dans *Fonctionnalités* ? Regarde le Journal. |
| Mod : « Music Compagnon non lancé » | Lance l'application, vérifie que « Minecraft » est activé et que les services sont démarrés. |
| Pas de pochette | Problème réseau : le reste fonctionne. |
| Le lancement avec Windows ou la mise à jour rate | Onglet *Journal* → « Exporter un rapport », puis envoie le fichier créé (jetons masqués). |
| Bannière « extension pas à jour » | Clique sur « Mettre à jour l'extension » : les fichiers sont remplacés et l'extension se recharge. |

Windows peut afficher deux entrées dans son panneau multimédia (« Brave » et « Music Compagnon ») : le navigateur publie la sienne en plus. Les sites changent parfois leur page : si Spotify, YouTube ou Twitch cessent de répondre, ouvre la console de l'onglet et lance `__MO_DIAG__()` pour obtenir un diagnostic à transmettre.

## Confidentialité et sécurité

- Tout reste sur ton PC : le serveur local écoute uniquement `127.0.0.1`, protégé par un jeton, et n'accepte que les extensions et les clients autorisés.
- Aucune API ni compte Spotify, YouTube ou Twitch : l'extension lit seulement ce que le lecteur de la page affiche.
- Seuls les paroles (LRCLIB), les pochettes (sites des plateformes) et les mises à jour (GitHub) font des requêtes sur Internet.
- Les mises à jour ne s'installent que si elles sont signées par la clé de l'éditeur.


## Retours, statut personnalisable, application téléphone

- **Paramètres → Aide et retours** : « Votre avis », « Signaler un bug » et « Suggestion » envoient le message directement à l'auteur sur Discord (webhook intégré à la compilation via le secret GitHub `MC_FEEDBACK_WEBHOOK` ; sans lui, l'envoi est indisponible).
- **Discord Rich Presence → Texte du statut** (PC) et **Affichage du statut** (téléphone) : un modèle par ligne avec `{title}` `{artist}` `{album}` `{service}` `{lyric}`. `{lyric}` affiche la parole chantée en ce moment (fonctionnalité Paroles requise sur PC) ; le statut est renvoyé à chaque ligne, au plus toutes les ~4 s (limite de Discord).
- **Application téléphone** : ne fait plus que le lien Discord. Notification persistante tant qu'il est actif (bouton « Désactiver ») et tuile « Statut Discord » dans les réglages rapides.

## Code signing policy / Politique de signature

Les exécutables Windows des releases sont destinés à être signés gratuitement par [SignPath.io](https://about.signpath.io) avec un
certificat de la [SignPath Foundation](https://signpath.org) (signature en cours de mise en place : voir `docs/SIGNPATH.md`).
Seuls les binaires compilés par GitHub Actions à partir de ce dépôt sont signés.

- **Auteur, relecteur et approbateur des releases** : [Tickjo](https://github.com/Tickjo).
- **Confidentialité** : l'application ne transmet rien à un tiers sans que la fonctionnalité correspondante soit activée. Discord reçoit
  le statut musical (Rich Presence) ; LRCLIB reçoit titre, artiste, album et durée pour les paroles ; GitHub est interrogé pour les
  mises à jour. Un message de « Aide et retours » n'est envoyé que lorsque tu cliques sur « Envoyer » (message, pseudo facultatif,
  version et système). Chaque fonctionnalité se désactive dans l'application, qui se désinstalle en supprimant son dossier.
