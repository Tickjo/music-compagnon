# Music Compagnon pour Android

Envoie ce qui joue sur le téléphone (**Deezer**, **Spotify**) vers Music Compagnon sur le PC : statut Discord, overlay, barre des tâches, overlay de stream… comme une source de plus.

## État honnête de ce projet

- Le côté PC (réception, jeton, réseau local) est testé automatiquement.
- La logique Kotlin sans Android (formats, adresses, cadence d'envoi) est testée.
- **L'application elle-même (écran, lecture des sessions média) n'a jamais été construite ni lancée sur un téléphone** : elle a été écrite sans pouvoir compiler avec le SDK Android. Le workflow `android` de GitHub la construit ; la première exécution peut révéler des erreurs de compilation à corriger.
- Le statut Discord vient du **PC** (il faut que Music Compagnon tourne sur le PC). Afficher Discord directement depuis le téléphone n'est pas fait.
- Sens unique : le PC ne commande pas le téléphone (pas de pause/suivant à distance).
- La pochette n'est envoyée que si l'application de musique fournit une adresse https reconnue ; sinon le titre s'affiche sans pochette.

## Installer

1. Sur GitHub, onglet **Actions** → dernier passage vert de `android` → artefact `music-compagnon-android-debug` → `app-debug.apk`.
2. Sur le téléphone, autorise l'installation depuis cette source et installe l'APK.

### Si Android bloque l'installation (« Appli bloquée pour protéger votre appareil »)

Google Play Protect, dans certains pays, refuse d'installer depuis un navigateur ou un gestionnaire de fichiers une appli qui demande la lecture des notifications (c'est ce qui permet de lire Deezer et Spotify). Ce n'est pas un défaut de l'APK. Pistes, de la plus sûre à la moins sûre :

1. Installer par câble avec `adb install music-compagnon-android.apk` (débogage USB activé) : l'installation ne vient plus d'une source « téléchargée ».
2. Désactiver temporairement l'analyse Play Protect (Play Store → profil → Play Protect → réglages), installer, puis la réactiver. Je n'ai pas pu vérifier que cela suffit sur tous les téléphones.

## Utiliser

1. PC : *Fonctionnalités → Téléphone*, active l'interrupteur. Note l'adresse et le jeton.
2. Téléphone : saisis-les, appuie sur « Tester la connexion », autorise l'accès aux notifications (Android l'exige pour lire les lecteurs de musique ; aucune notification n'est lue), puis active « Envoyer ma musique au PC ».
3. Même Wi-Fi des deux côtés. Au premier lancement, Windows demande d'autoriser le pare-feu : choisis « Réseaux privés ».

## Sécurité

- Désactivé par défaut côté PC. Le PC n'accepte que les adresses de réseau local ET le jeton d'appairage.
- Les échanges sont en HTTP sur ton réseau local (non chiffrés) : à n'utiliser que chez toi. L'application refuse toute adresse qui n'est pas un réseau local.
- « Nouveau jeton » dans l'application PC invalide les téléphones déjà appairés.
