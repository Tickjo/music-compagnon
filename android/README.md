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

Deux applications Discord (une par lecteur, pour que le profil affiche « Écoute Deezer » / « Écoute Spotify »), dont les identifiants sont intégrés à l'APK :

1. https://discord.com/developers/applications → crée l'application **Deezer** et l'application **Spotify** ; dans chacune, onglet Social SDK, remplis le formulaire (champs à étoile) ; note les deux **Application ID**.
2. GitHub → Settings → Secrets and variables → Actions → onglet **Variables** : `DISCORD_DEEZER_ID` et `DISCORD_SPOTIFY_ID` (numéros publics, pas secrets).
3. Onglet **Downloads** : télécharge `DiscordSocialSdk-<version>.zip` (SDK C++) ; le SDK Android est `discord_social_sdk/lib/release/discord_partner_sdk.aar`. Pour ne pas redistribuer le SDK dans un dépôt public, il est commité **chiffré** (`android/app/libs/discord_partner_sdk.aar.gpg`, AES-256) et le secret GitHub `DISCORD_SDK_PASS` (mot de passe) le déchiffre pendant la compilation. Chiffrer : `gpg --symmetric --cipher-algo AES256 -o discord_partner_sdk.aar.gpg discord_partner_sdk.aar`.
4. Lance le workflow `android`. L'APK obtenu contient tout.

Le SDK Android exige une Activity : ouvrir l'appli une fois après chaque redémarrage du téléphone suffit pour que le statut Discord fonctionne.

Côté ami : installer l'APK, autoriser l'accès aux notifications, avoir **Discord installé et connecté**. Le statut Discord est actif d'office.

Architecture native : arm64-v8a uniquement (les téléphones récents).

## Installer

Android/Play Protect peut bloquer l'APK (permission d'accès aux notifications). Solutions : `adb install music-compagnon-android.apk`, ou désactiver temporairement l'analyse Play Protect le temps de l'installation.
