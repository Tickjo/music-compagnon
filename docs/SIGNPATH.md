# Signer music-compagnon.exe avec SignPath (gratuit, projets open source)

Une signature Authenticode supprime l'alerte rouge « Windows a protégé votre PC » (SmartScreen) une fois la réputation acquise,
et prouve que l'exécutable vient bien de ce dépôt. Le workflow `release.yml` est déjà prêt : **il signe dès que le secret
`SIGNPATH_API_TOKEN` existe**, et continue comme avant tant qu'il n'existe pas.

## Ce que SignPath exige (SignPath Foundation)
- Dépôt public avec une **licence open source reconnue par l'OSI** (MIT, Apache-2.0, GPL…). **Le dépôt n'en a pas encore : à choisir par toi.**
- Projet maintenu, déjà publié sous la forme à signer (c'est le cas : releases GitHub).
- Une section « Code signing policy » sur la page d'accueil du dépôt et sur les pages de release (voir README), avec la mention
  de SignPath.io / SignPath Foundation, les rôles de l'équipe et la politique de confidentialité.
- Authentification à deux facteurs pour les membres de l'équipe (active-la sur ton compte GitHub).
- Nom de produit et version dans les métadonnées de l'exe (c'est déjà fait par `build.rs`).
- Builds faits sur des machines GitHub (c'est le cas : `windows-latest`).

## Étapes (à faire par toi : ce sont des comptes et des validations)
1. Choisis et ajoute une licence au dépôt (fichier `LICENSE`).
2. Demande l'inscription sur <https://signpath.org/apply> (projet : Tickjo/music-compagnon). L'acceptation est discrétionnaire, compte quelques jours.
3. Une fois accepté, dans SignPath :
   - note l'**Organization ID** (Organization → détails) ;
   - crée le projet `music-compagnon` ;
   - colle le contenu de `.signpath/artifact-configuration.xml` dans une configuration d'artefact nommée `default`, et celui de `.signpath/artifact-configuration-installer.xml` dans une seconde nommée `installer` (signature de l'installateur `Music-Compagnon-Setup.exe`) ;
   - ajoute le *trusted build system* **GitHub.com** et relie-le au projet ;
   - crée la *signing policy* `release-signing` (certificat fourni par la Foundation, approbation manuelle recommandée) ;
   - crée un utilisateur « submitter » (ou utilise le tien) et génère son **API token**.
4. Dans GitHub → Settings → Secrets and variables → Actions :
   - **Secret** `SIGNPATH_API_TOKEN` = le token ;
   - **Variable** `SIGNPATH_ORGANIZATION_ID` = l'identifiant d'organisation ;
   - (facultatif) variables `SIGNPATH_PROJECT_SLUG` (défaut `music-compagnon`) et `SIGNPATH_POLICY_SLUG` (défaut `release-signing`).
5. Crée une release `vX.Y.Z` : le workflow compile, envoie l'exe à SignPath, attend la signature (approuve la demande dans SignPath
   si la policy l'exige), remplace l'exe par la version signée, **vérifie la signature**, puis applique la signature des mises à jour
   automatiques (`mc-release`) sur le fichier final. L'ordre compte : Authenticode d'abord, signature maison ensuite.

## Alternatives si la candidature est refusée
Certificat payant (Azure Trusted Signing / Artifact Signing, environ 10 $/mois, vérification d'identité) ; le workflow s'adapte en
remplaçant l'étape SignPath. Sans signature, tout fonctionne : seul SmartScreen affiche son avertissement au premier lancement.
