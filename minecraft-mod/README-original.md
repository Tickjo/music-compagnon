# Music Overlay — Deezer dans Minecraft (Fabric 1.21.11)

Contrôle **Deezer Web ouvert dans Brave** depuis Minecraft : overlay cliquable, menu musical, playlists de ton compte, raccourcis.

```
Deezer Web (Brave) ⇄ extension Brave ⇄ bridge local (Node) ⇄ mod Minecraft
                                    ws://127.0.0.1 uniquement
```

- **Version supportée : Minecraft 1.21.11 uniquement** (Fabric Loader ≥ 0.18, Fabric API 0.141.6+1.21.11, Java 21 pour jouer, JDK 25 pour compiler).
- **Spotify : pas encore implémenté.** L'interface `MusicProvider` est prête, rien n'est simulé.
- 26.2 : pas de build pour l'instant (voir « Autres versions »).

## ⚠️ État de vérification (à lire)

Ce qui a été **testé automatiquement** :
- Bridge Node : 11 groupes de tests (`bridge/test.js` : jeton, Origin, liste blanche, relais, reconnexion…).
- Script de page Deezer : 7 tests dans un faux navigateur (`extension/tests/hook.test.js`).
- Client Java + fournisseur Deezer ↔ vrai bridge ↔ extension simulée : état, commandes, playlists, titres, erreurs.
- Le code Java compile contre des stubs de l'API (cohérence interne).

Ce qui **n'a PAS pu être testé** (pas d'accès à Minecraft, au Maven de Fabric ni à Deezer depuis mon environnement) :
- **La compilation Gradle réelle** contre 1.21.11 : les signatures ont été relevées dans les sources de Fabric API 1.21.11, mais quelques-unes viennent de mon savoir : `DynamicTexture(Supplier<String>, NativeImage)`, `MouseButtonEvent.x()/y()/button()`, `KeyEvent.key()`, `TextureManager.release(Identifier)`. Si `gradlew build` échoue, l'erreur indiquera la ligne ; chaque usage est isolé (`CoverCache`, `ModScreen`, `Overlay`).
- Le **rendu** (alignements, animations) et les **clics** dans le jeu.
- Le comportement réel de **Deezer Web** : gestionnaires Media Session, volume via l'élément `<audio>`, boutons de la page, et l'accès aux playlists (voir plus bas).
Aucun JAR n'est fourni : il faut le compiler (étape 1).

## Installation

### 1. Compiler le mod
Prérequis : **JDK 25 pour lancer Gradle** (le plugin Loom actuel de Fabric pour 1.21.11 l'exige ; le mod reste compilé pour **Java 21**, `options.release = 21`, et tourne sur le Java 21 de Minecraft). Installe par exemple Temurin 25, puis pointe `JAVA_HOME` dessus pour cette commande :
```
# PowerShell (Windows)
$env:JAVA_HOME="C:\Program Files\Eclipse Adoptium\jdk-25..."   # adapte le chemin
cd mod
.\gradlew.bat build
```
Sous Linux/macOS : `JAVA_HOME=/chemin/jdk-25 ./gradlew build`.
Erreur « requires at least JVM runtime version 25 » = Gradle tourne encore sous Java 21 (`java -version` pour vérifier).
Ancienne syntaxe (JDK déjà en 25) :
```
cd mod
./gradlew build          (Windows : gradlew.bat build)
```
Le JAR est dans `mod/build/libs/music-overlay-1.0.0+mc1.21.11.jar` (pas le `-sources`). Copie-le dans `.minecraft/mods/` avec **Fabric API 0.141.6+1.21.11**. Test rapide en dev : `./gradlew runClient`.

### 2. Lancer le bridge
Prérequis : Node.js ≥ 18.
```
cd bridge
npm install
node server.js --show-token      (ou start-bridge.bat / start-bridge.sh)
```
Au premier lancement il crée `~/.music-overlay/bridge.json` (port 47653 + jeton secret). **Le mod lit ce fichier tout seul.** Laisse le bridge ouvert (ou mets-le au démarrage de ta session).

### 3. Installer l'extension dans Brave
1. `brave://extensions` → activer le **Mode développeur**.
2. **Charger l'extension non empaquetée** → dossier `extension/`.
3. Clique sur l'icône de l'extension → colle le **jeton** (affiché par `--show-token`, ou dans `bridge.json`) → Enregistrer.
4. Ouvre **deezer.com** dans Brave et connecte-toi normalement. Le popup doit indiquer : Bridge « connecté », Onglet Deezer « détecté ».

### 4. Jouer
Lance Minecraft, lance une musique dans Deezer : l'overlay apparaît (en haut à droite par défaut).

## Utilisation

| Touche (défaut) | Action |
|---|---|
| O | Ouvrir / fermer le menu |
| K | Lecture / Pause |
| J | Précédent |
| L | Suivant |
| I / U | Volume + / − (5 %) |
| P | Afficher / masquer l'overlay |

Les touches se changent dans **Options > Commandes > Music Overlay**. **Conflits :** Minecraft utilise déjà **L** (progrès) et **P** (interactions sociales) ; ils s'afficheront en rouge dans Commandes — rebinde-les si besoin (par exemple `]` / `[`). Les raccourcis ne s'exécutent que lorsqu'aucun écran n'est ouvert : taper dans le chat ne les déclenche jamais.

**Overlay cliquable :** en jeu la souris est capturée par Minecraft, donc les boutons de l'overlay se cliquent dès qu'un écran est ouvert (chat `T`, inventaire, menu pause). Le bouton ☰ ouvre le menu ; la barre fait un « seek » ; le haut-parleur ouvre un curseur de volume.

**Menu (O)** : pochette, titre, artiste, album, progression (glisser), précédent / lecture / suivant, volume, **Playlists**, **Paramètres**.
**Playlists :** liste à gauche (+ « Titres favoris »), titres à droite ; clic sur un titre = lecture dans Deezer.
**Paramètres :** général, overlay (position, taille, opacité), affichage (pochette, titre, artiste, album, progression, boutons, badge), Deezer (état, reconnexion), raccourcis. Enregistrés dans `config/musicoverlay.json`.

## Ce qui est (et n'est pas) contrôlable

Chaque donnée a plusieurs sources ; celle utilisée s'affiche dans Minecraft : **Paramètres > Deezer > « Sources »**.

- **Position / durée :** élément média capturé (`new Audio()` compris) → `setPositionState` de Media Session → barre de progression de la page (`role=slider`) → textes « 1:23 » du lecteur. Entre deux synchronisations (1 s) la barre est interpolée localement ; en pause elle ne bouge pas.
- **Lecture / pause :** l'état vient du **bouton du lecteur** (« Pause » affiché = ça joue), sinon du temps qui avance. Le clic est envoyé via Media Session ou le bouton de la page, puis le résultat n'est confirmé **que si l'état réel a changé** ; sinon l'erreur `Deezer n'a pas changé d'état` s'affiche.
- **Volume :** curseur de volume du lecteur Deezer (ou élément audio à défaut) = volume du lecteur Deezer, pas celui de Minecraft, de Brave ni du système. Confirmé seulement si la valeur relue correspond.
- **Lancer un titre :** navigation **interne** de la page (routeur du site, sans rechargement ni fermeture d'onglet, le lecteur n'est pas interrompu), clic sur la ligne du titre, vérification que le lecteur affiche bien ce titre, puis retour à la page précédente. Si Deezer refuse, l'erreur est explicite (`Le titre ne s'est pas lancé`).
- **Playlists :** voir ci-dessous. **Plusieurs onglets Deezer :** celui qui joue est utilisé.

### Diagnostic si une fonction ne marche pas
1. Minecraft : Menu (O) > ⚙ > onglet **Deezer** : statut, raison d'affichage de l'overlay, âge du dernier état, temps, volume, sources.
2. Brave : sur deezer.com, F12 > Console, tape `__MO_DIAG__()` : il affiche ce que le script voit (curseurs, boutons de la barre du bas, gestionnaires, type de routeur). **Colle-moi ce résultat** si besoin, il me permet d'ajuster les sélecteurs au vrai Deezer.

### Playlists : méthode et limites
L'API officielle Deezer demande un jeton OAuth lié à une application développeur ; je ne l'ai pas utilisée. À ta demande, le mod lit les playlists **avec la session déjà ouverte dans ton onglet Deezer** (`extension/page/gw.js`, passerelle interne `gw-light.php`). Aucun mot de passe n'est demandé ni lu. Non documentée : Deezer peut la changer sans préavis et son usage peut sortir des conditions d'utilisation.

## Sécurité
- Le bridge n'écoute que sur `127.0.0.1`, exige le jeton, refuse toute connexion venant d'un site web (en-tête Origin) et n'accepte qu'une liste fermée de commandes avec paramètres validés.
- Le jeton n'est jamais journalisé. Les pochettes ne sont téléchargées que depuis `*.dzcdn.net` / `*.deezer.com` en https.
- Le fichier `config.json` de ton ancien projet contenait un token en clair : régénère-le si ce dossier a circulé.

## Dépannage
| Symptôme (menu/paramètres) | Cause / solution |
|---|---|
| « Bridge non lancé » | Lance `node server.js`. Port différent ? `bridgePort` dans `config/musicoverlay.json`, même port dans le popup, puis Reconnecter. |
| « Jeton du bridge introuvable » | Lance le bridge une fois (crée `~/.music-overlay/bridge.json`). |
| « Le bridge a refusé le jeton » | Jeton du popup ≠ jeton du bridge, ou `bridgeToken` erroné dans la config du mod. |
| « Extension Brave non connectée » | Colle le jeton dans le popup, ouvre deezer.com, recharge l'onglet. |
| « Ouvre Deezer dans Brave » | Aucun onglet Deezer détecté : ouvre/recharge deezer.com. |
| Rien ne s'affiche | Touche P (overlay masqué ?), option « seulement en lecture », Paramètres > Général. |
| Commande sans effet | Message d'erreur rouge dans le menu ; console F12 de l'onglet Deezer pour le détail. |

Minecraft continue de fonctionner normalement si Brave ou le bridge est fermé ; le mod se reconnecte seul (délai croissant jusqu'à 10 s) sans spam dans les logs.

## Ancien projet Discord : ce qui a été repris
- Lecture Media Session + élément `<audio>` (`deezer_bridge.js`, `deezer.js`) → `extension/page/hook.js`, avec détection « position qui avance », pochette agrandie en 500×500 et repli sur le titre de l'onglet.
- Aucune dépendance à Discord RPC ni au serveur d'origine. Nouveautés : commandes, playlists, bridge sécurisé.

## Architecture
```
mod/src/main/java/com/musicoverlay/
  MusicOverlayClient   point d'entrée
  core/        MusicProvider, MusicManager, MusicState, ConnectionStatus
  providers/   DeezerProvider  (SpotifyProvider : à venir)
  bridge/      BridgeClient (WebSocket Java, reconnexion), BridgeProtocol
  hud/         Overlay (rendu + clics)
  screens/     MusicScreen, PlaylistScreen, SettingsScreen
  ui/ cover/   widgets, icônes, cache de pochettes
  input/       ModKeyBindings      config/  ModConfig, ConfigManager
bridge/        server.js (+ test.js)        extension/  MV3 Brave (+ tests/)
```

## Autres versions
- **26.2** : non fourni. Minecraft ≥ 26.1 n'est plus obfusqué : il faut le plugin Loom sans remapping (`net.fabricmc.fabric-loom`), `implementation` au lieu de `modImplementation`, Java 25, et adapter les API d'écran/rendu qui ont changé. Le bridge et l'extension restent inchangés ; seul `mod/` serait à porter.


## Personnalisation (mod 1.2.0)

Menu (touche O) > ⚙ Paramètres :
- **Overlay** : style (Compact, Minimaliste, Classique, Étendu, Moderne), position (6 presets ou « Libre »), taille, opacité, bouton « Déplacer à la souris ».
- **Couleurs** : 10 presets + teinte personnalisée, appliqués partout.
- **Affichage** : éléments visibles (certains ne s'appliquent pas à tous les styles, p. ex. Minimaliste).

Déplacer l'overlay : « Déplacer à la souris », glisser l'overlay, clic droit ou Échap pour terminer. Il s'aimante doucement aux marges et au centre. L'overlay ne peut pas être déplacé en dehors de cet écran.
Les réglages sont enregistrés automatiquement dans `config/musicoverlay.json` (conservés après fermeture du jeu et changement de monde/serveur).
