# Music Compagnon — application Android (autonome)

Tout se passe **sur le téléphone**, sans Music Compagnon PC :

- lit ce qui joue dans **Deezer** et **Spotify** (sessions média, via l'accès aux notifications ; aucune notification n'est lue) ;
- **statut Discord** publié depuis le téléphone avec le **SDK officiel Discord Social SDK** ;
- **contrôles** (précédent / pause / suivant) et **pochette** dans l'appli (pochette trouvée via Deezer si le lecteur n'en donne pas) ;
- **paroles synchronisées** (LRCLIB, sans compte) ;
- **overlay flottant** par-dessus les autres applis (pochette, parole en cours, contrôles, déplaçable).

## État réel (honnête)

- Testé ici : la logique pure (paroles LRC, choix de la ligne, contenu du statut Discord, quand renvoyer) — 8 tests.
- **Non testé sur un vrai téléphone** : écrans, overlay, lecture des sessions, contrôles.
- **Discord : écrit d'après la documentation, jamais compilé ni lancé avec le vrai SDK.** Si la compilation échoue sur `discord_jni.cpp`, c'est là qu'il faut regarder (noms d'API, dossier du SDK).

## Activer Discord (une seule fois, par le développeur — les amis n'ont rien à faire)

1. https://discord.com/developers/applications → crée une application (son nom s'affiche : « Écoute Deezer »…), active **Social SDK**, note l'**Application ID**.
2. Dans le dépôt GitHub : Settings → Secrets and variables → Actions → onglet **Variables** → `DISCORD_APP_ID` = l'Application ID (public, pas secret). Il est intégré à l'APK.
3. Onglet **Downloads** du Social SDK : télécharge le SDK **Android**, dézippe-le dans `android/app/src/main/cpp/discord_social_sdk/` (vérifie la licence avant de le publier dans un dépôt public ; sinon secret `DISCORD_SDK_URL` = lien direct privé vers le zip, utilisé par le workflow).
4. Relance le workflow `android`. L'APK obtenu contient tout.

Côté ami : installer l'APK, autoriser l'accès aux notifications, avoir **Discord installé et connecté**. Le statut Discord est actif d'office.

Architecture native : arm64-v8a uniquement (les téléphones récents).

## Installer

Android/Play Protect peut bloquer l'APK (permission d'accès aux notifications). Solutions : `adb install music-compagnon-android.apk`, ou désactiver temporairement l'analyse Play Protect le temps de l'installation.
