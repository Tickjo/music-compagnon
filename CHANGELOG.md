# Journal des versions (la plus récente en premier). Une ligne « ## » par version, une puce « - » par changement.

## 1.19.2
- **PhoneBox** : la page du téléphone n'utilise plus de raccourcis. Un seul reste, qui ouvre l'application. Clique sur « Mettre à jour le téléphone » ; le téléphone doit être sur le même Wi-Fi que le PC.
- **Fenêtre réduite** : le panneau de la barre des tâches et l'overlay ne disparaissent plus.
- **Overlay en jeu** : quand un jeu est au premier plan (Fortnite par exemple), la souris passe à travers l'overlay.
- **Application Android 0.7.0** : même apparence que sur PC. Corrections : statut resté au changement de lecteur, nouvel essai après une erreur Discord, lecteur vide quand le statut est désactivé.

## 1.19.1
- **PhoneBox** : ajout du support. Une page « Music Compagnon » sur le téléphone commande la lecture, les services, l'overlay et les playlists (à activer dans Fonctionnalités → Téléphone).
- **Liste de lecture Deezer** : cliquer un titre y va sans remplacer la liste. L'extension passe en 1.14.4 : recharge l'onglet Deezer après la mise à jour.
- **Lecture aléatoire Deezer** : le bouton « Aléatoire » active le mode aléatoire de Deezer et la liste de lecture est actualisée.
- **Bouton aléatoire** : à côté des playlists, dans l'application et sur PhoneBox, il active ou coupe le mode aléatoire de la plateforme (fichiers locaux, Deezer, Spotify).
- **PhoneBox** : pochettes dans « À suivre », dans les playlists et sur leurs cartes.

## 1.19.0
- **Nouvelle apparence** : accueil avec pochette et paroles côte à côte, barre d'icônes à gauche, moins de texte.
- **Menu** : « Fonctionnalités » passe en deuxième, le bot porte le logo Discord. « Paroles en grand » s'ouvre par le bouton à côté du calage.
- **Menu** : le bouton d'arrêt des services est retiré.
- **Couleur** : le violet d'origine devient bleu (une couleur choisie par toi est conservée).

## 1.18.9
- **Bot Discord** : « Actualiser les serveurs » prend en compte un serveur rejoint après la connexion.
- **Bot Discord** : le volume réglé auparavant s'applique dès le premier morceau.
- **Interface** : textes d'explication superflus retirés.
- **Paramètres** : la carte « Diagnostic » est retirée.

## 1.18.8
- **Playlists** : les pochettes s'affichent dans la file d'attente (lecteur local et bot Discord).
- **Bot Discord** : un ami autorisé voit les pochettes dans le menu des playlists (l'hôte doit aussi être à jour).
- **Bot Discord** : on peut passer l'hôte à une autre personne du salon (bouton « Passer l'hôte » ou `/transferer`).
- **Installation** : l'extension est installée aussi quand seul « Spotify appli » est coché.
- **Mises à jour** : une fenêtre prévient au démarrage quand l'application a plus de 10 versions de retard.

## 1.18.7
- **Bot Discord** : un ami autorisé a le bouton « Playlists » et peut lancer les playlists de l'hôte.
- **Bot Discord** : la file d'attente du salon est affichée dans le menu des playlists ; un clic sur un titre y saute.
- **Installation** : le premier écran demande les plateformes et le navigateur ; seule l'adresse des extensions du navigateur choisi est affichée.
- **Spotify** : « Spotify web » et « Spotify appli » (Premium) sont deux choix distincts, dans le tableau de bord, les raccourcis, le Stream Deck et les écoutes à plusieurs.
- **Spotify appli** : la connexion du compte se fait dans « Tuto d'installation » et n'est plus dans les Paramètres.

## 1.18.6
- **Bot Discord** : `/jouer` propose les titres de la playlist en cours et `/playlist` la liste des playlists, pendant que tu écris.
- **Bot Discord** : nouvelle commande `/playlist-voir`, avec des pages pour les grandes playlists.
- **Bot Discord** : le statut du salon affiche au choix les paroles, le titre et l'artiste, ou rien (dans l'application ou avec `/statut`, qui remplace `/paroles`).
- **Bot Discord** : le titre et l'artiste sont lus dans les informations du fichier.
- **Musique locale** : les pochettes sont chargées dès l'ajout d'un dossier et gardées sur le PC ; l'avancement est affiché.

## 1.18.5
- **Bot Discord** : une chanson démarre dès que ses premières secondes sont envoyées, sans attendre le fichier entier ; une icône de chargement s'affiche pendant la préparation.
- **Bot Discord** : les paroles dans le statut du salon sont moins en retard.
- **Bot Discord** : commandes dans Discord (`/aide`) : rejoindre, quitter, jouer un titre ou une playlist, pause, reprendre, arrêter, suivant, précédent, recommencer, aller à un titre, file, en cours, volume, aléatoire, répétition, paroles, autoriser ou retirer quelqu'un.

## 1.18.4
- **Bot Discord** : le lecteur est de nouveau affiché dans la page « Bot Discord » et sur le tableau de bord, même avant de lancer le bot.
- **Bot Discord** : le bouton « Arrêter et quitter le salon » du lecteur fait bien quitter le salon au bot.
- **Tuto d'installation** : les étapes « Discord » et « Bot Discord » sont retirées.

## 1.18.3
- **Paroles sur YouTube** : elles sont de nouveau trouvées quand la chaîne s'appelle « … - Topic » ou « …VEVO », ou quand le titre de la vidéo contient « (Official Video) » ou « Artiste - Titre ».
- **Bot Discord** : il n'y a plus qu'un seul bot, sans rien à créer. Le bot personnel (avec ton propre jeton) est retiré et son jeton est effacé de l'ordinateur ; tes dossiers de musique sont gardés.
- **Bot Discord** : la liste des serveurs se met à jour toute seule quand tu entres dans un salon vocal.

## 1.18.2
- **Vitesse de lecture** : à une vitesse différente de ×1, les paroles en grand, la barre de lecture de la fenêtre et « Écouter avec des amis » ne prennent plus de décalage.
- **Sauvegarde** : les réglages des paroles et l'historique ne risquent plus d'être abîmés si le PC s'arrête pendant l'enregistrement.

## 1.18.1
- **Bot Discord** : la ligne de paroles en cours s'affiche dans le statut du salon vocal (les deux bots, case « Paroles dans le statut du salon vocal »). Le bot a besoin de la permission « Définir le statut du salon vocal » : invite-le de nouveau. Les lignes très rapprochées peuvent être sautées.
- **Paroles en grand** : les lignes ne se recoupent plus pendant l'animation de taille.
- **Overlay et tableau de bord** : la note de musique s'affiche aussi pendant l'introduction et les passages sans paroles.
- **Menu Playlists** : la barre de défilement à droite fonctionne (clic et glissement).
- **Menu Playlists** : il s'ouvre sur la liste et le titre en cours de lecture.

## 1.18.0
- **Paroles en grand** : défilement fluide d'une ligne à l'autre (taille, opacité et couleur changent en continu).
- **Paroles en grand** : une note de musique s'affiche pendant l'introduction quand les paroles ne commencent pas tout de suite, et pendant les passages sans paroles.
- **Fichiers locaux** : régulateur de volume (« Volume égalisé », activé par défaut, à côté du curseur de volume) : chaque morceau est mesuré (norme EBU R128) puis ramené au même niveau, sans saturation. La mesure est faite une seule fois par fichier.
- **File d'attente** dans le menu Playlists : pour les fichiers locaux (un clic sur un titre à venir y saute) et pour Spotify (affichage seul, Spotify ne permet pas d'y sauter).
- **Playlists locales** : « Aléatoire » est aussi disponible pour « Fichiers isolés » ; les messages d'erreur ne chevauchent plus les onglets.
- **Bot global** : quand le bot est retiré du salon pendant l'envoi d'un titre, le message qui l'explique n'est plus remplacé par une erreur.

## 1.17.1
- **Spotify** : nouvel onglet « Spotify » dans le menu Playlists quand un compte est relié par l'API officielle et n'est pas connu comme gratuit. Il liste tes playlists et leurs titres ; un clic sur un titre lance la playlist à partir de lui sur ton appareil Spotify actif, et « Aléatoire » la lance en ordre mélangé.
- **Spotify** : l'abonnement Premium n'est plus renseigné par Spotify de façon fiable : tant qu'il est inconnu, l'onglet reste proposé, et il disparaît si Spotify refuse une commande pour cause d'abonnement gratuit.
- **Spotify** : la connexion demande maintenant les autorisations de lecture des playlists. **Si tu étais déjà connecté, déconnecte puis reconnecte ton compte Spotify** (Paramètres) pour les accorder ; sinon l'onglet l'indique.
- **Bot vocal Discord** : l'étape « Tes fichiers audio » est retirée (les dossiers s'ajoutent depuis le menu Playlists, onglet « Fichier local »). Le choix du serveur et du salon est regroupé avec le lecteur dans une seule carte.

## 1.17.0
- **Bot Discord global** : nouvelle option « Bot global » sur la page « Bot vocal Discord » (à côté de « Mon propre bot »). Un seul bot hébergé pour tout le monde : plus de bot ni de jeton à créer, tu te connectes avec ton compte Discord, tu te places dans un salon vocal et tu cliques sur « Lancer le bot ici ».
- **Bot global** : ta musique reste sur ton ordinateur. Chaque titre est converti en Opus puis envoyé au bot (le suivant est préparé à l'avance). Seuls tes propres fichiers audio sont diffusés, jamais Deezer, Spotify ni YouTube.
- **Bot global** : tu autorises les personnes de ton salon vocal (8 au plus) à commander la lecture : pause, reprise, suivant, précédent, aléatoire, répétition, volume. Elles voient ce qui joue et ont une télécommande sur leur tableau de bord. Le serveur vérifie à chaque ordre qu'elles sont autorisées et présentes dans le salon, et limite leur rythme.
- **Bot global** : le lecteur (ou la télécommande) est sur le tableau de bord, et le bouton « Playlists » ouvre le menu habituel. Le bot n'entre que dans le salon où tu te trouves, quitte tout seul après un temps sans lecture ou sans personne, et la session s'arrête si tu pars ou si le bot est retiré du salon.
- **Bot global** : le serveur (`bot/`, hébergé sur Render, voir `bot/DEPLOY.md`) garde le jeton du bot en secret. L'application n'envoie que ton jeton de connexion Discord (permissions « identify » et « guilds »), vérifié une seule fois, jamais conservé.

## 1.16.0
- **Icônes de lecture** : les boutons « Précédent », « Lecture / Pause », « Suivant », « Arrêter », « Aléatoire » et « Répétition » (carte « En cours de lecture », page du bot vocal, menu Playlists) sont maintenant des icônes Lucide (licence ISC). Le texte reste en infobulle au survol.
- **Bot vocal Discord** : à son arrivée dans un salon vocal, le bot écrit dans le chat du salon « Music Compagnon a rejoint le vocal **salon** et a été invité par **pseudo** ». Le pseudo est celui du compte Discord connecté dans l'appli, qui lance la musique (Discord n'indique pas qui a ajouté le bot au serveur sans une permission de plus). Un seul message par arrivée, pas à chaque titre ; aucune mention n'est interprétée.
- **Bot vocal Discord** : le bot demande maintenant aussi le droit d'écrire un message. Pour un bot déjà invité, clique de nouveau sur « Inviter le bot » ; sans ce droit, la musique joue normalement et l'appli affiche une remarque.

## 1.15.2
- **Fichier local** : la pochette ne disparaît plus au bout de quelques secondes. Le lecteur republiait son état sans la pochette trouvée en ligne, qui n'apparaissait donc que le temps du premier battement ; elle est maintenant gardée pour tout le morceau.
- **Fichier local** : la recherche de pochette en ligne est toujours active (l'option est retirée), tout comme celle des paroles (l'interrupteur « Paroles » de Fonctionnalités, de la barre Stream Deck et des raccourcis clavier est retiré).
- **Fichier local** : les dossiers se choisissent dans le menu Playlists (onglet « Fichier local ») : bouton « + Dossier » (sélecteur Windows), glisser-déposer, « Actualiser » et ✕ pour retirer un dossier. La carte « Fichier local : mes dossiers de musique » du tableau de bord disparaît ; sans dossier, une carte renvoie vers ce menu.
- **Fichier local** : « Aléatoire » et « Répétition » sont dans la carte « En cours de lecture », à côté des boutons du lecteur.
- **Statut Discord** : un fichier local s'affiche « Écoute une musique locale » au lieu du nom de l'application Discord (Deezer). Le nom est envoyé à Discord dans le champ prévu pour cela ; je n'ai pas pu vérifier chez Discord qu'il l'affiche, les autres plateformes ne changent pas.

## 1.15.1
- **Fichier local** : la page dédiée disparaît. Le lecteur reste la carte « En cours de lecture » du tableau de bord, et l'ajout des dossiers, l'aléatoire, la répétition et les options se font dans une carte du tableau de bord (visible quand la plateforme est activée).
- **Fichier local** : le bouton « Aléatoire » du menu Playlists fonctionnait mal (il démarrait toujours sur le premier titre). Il mélange maintenant la playlist et démarre sur un titre pris au hasard ; un clic simple sur un titre garde le réglage d'aléatoire.
- **Bot vocal Discord** : le bouton « Playlists » ouvre le menu Playlists standard, réservé aux fichiers locaux ; un clic lance la musique dans le salon vocal (le bouton « Aléatoire » aussi).
- **Pochettes et paroles des fichiers** : sans balises, un nom de fichier « Artiste - Titre » donne l'artiste et le titre (un numéro de piste devant est retiré), ce qui améliore la recherche des paroles (lrclib). Si le fichier n'a pas de pochette, elle est cherchée en ligne (iTunes puis Deezer) et affichée dans l'application et dans le statut Discord ; option désactivable.

## 1.15.0
- **Nouvelle plateforme « Fichier local »** : l'appli lit tes propres fichiers audio (mp3, flac, ogg, wav, m4a, aac) avec un lecteur intégré. Le statut Discord, l'overlay, les paroles, les raccourcis et le Stream Deck suivent comme pour les autres plateformes. Lecture réelle sous Windows uniquement.
- Tu choisis un ou plusieurs dossiers (sélecteur Windows, glisser-déposer ou chemin) ; ils sont mémorisés. Chaque dossier devient une playlist, sous-dossiers inclus. Nouvelle page « Fichier local » (lecteur, volume, aléatoire, répétition) et carte de choix des dossiers sur le tableau de bord tant qu'il n'y en a pas.
- Pochette, artiste, album et paroles sont lus dans le fichier (paroles intégrées ou fichier `.lrc` du même nom, sinon cherchées en ligne). Pour le statut Discord, qui n'accepte pas les images de l'ordinateur, la pochette peut être cherchée sur iTunes (artiste et titre envoyés à Apple) : option désactivable.
- Menu Playlists : deux onglets séparés, « Deezer » et « Fichier local ».
- Bibliothèque audio partagée entre le bot vocal et « Fichier local » : tes dossiers ne sont ajoutés qu'une fois (reprise automatique de ceux du bot).
- **Bot vocal Discord** : l'installation (bot et compte) passe dans le tuto d'installation ; « Actualiser les serveurs » est dans l'étape serveur/salon ; bouton « Playlists » ; le lecteur du bot s'affiche aussi sur le tableau de bord.
- **Bot vocal Discord** : volume bien plus doux (courbe quadratique et gain réduit : environ 10 dB de moins à 100 %, 22 dB à 50 %).

## 1.14.1
- Bot vocal Discord : le bouton « Se connecter avec Discord » ouvrait l'Explorateur de fichiers au lieu du navigateur (l'adresse d'autorisation est longue). Les adresses s'ouvrent maintenant par la méthode de Windows prévue pour les liens, aussi pour la connexion Spotify.

## 1.14.0
- **Bot vocal Discord** (nouvel onglet) : le bot rejoint un salon vocal de ton serveur et y joue **tes propres fichiers audio** (mp3, flac, ogg, wav, m4a, aac), avec lecture, pause, reprise, titre précédent / suivant, arrêt, volume, aléatoire et répétition. Il ne diffuse jamais Deezer, Spotify ni YouTube (leurs conditions d'utilisation l'interdisent).
- Le bot tourne dans l'application, sans serveur à héberger : tu crées ta propre application Discord, tu colles le jeton du bot (chiffré sur l'ordinateur avec Windows, jamais écrit dans les réglages ni le journal) et le « Client ID ». Un guide pas à pas est dans la page.
- Connexion du compte Discord par OAuth2 (PKCE, sans secret, autorisations « identify » et « guilds » seulement) : l'application propose uniquement les serveurs où tu es membre **et** où le bot est présent, puis les salons vocaux où le bot a bien les droits (voir, se connecter, parler), avec la raison quand ce n'est pas le cas.
- Playlists : dossiers (sous-dossiers inclus) et fichiers isolés, ajoutés par chemin ou par glisser-déposer. Les fichiers supprimés ou illisibles sont sautés, et la lecture s'arrête avec un message si toute la file échoue.
- Cas limites gérés : retrait du bot du salon, salon supprimé, perte de connexion vocale (reconnexion automatique puis abandon propre), bot arrêté, jeton refusé, quitter le salon après un temps sans lecture (réglable).

## 1.13.0
- « Écouter avec des amis » : ta propre ligne dans la liste des participants affichait l'ancien titre (le relais ne te renvoie pas tes propres mises à jour). Elle se met maintenant à jour tout de suite.
- Mode « Tout le monde » : quand le titre change, le lecteur d'un ami met un moment à charger le nouveau. Pendant ce temps, l'ancien titre qui joue encore n'est plus pris pour une action de sa part, donc il n'est plus republié (l'ancien titre ne revient plus en boucle). Non essayé avec de vrais lecteurs : à confirmer chez toi.
- **Tuto d'installation** : après le premier setup, l'onglet affiche un menu où tu choisis l'étape à revoir (extension, connexion, Discord, mod Minecraft, Stream Deck, dépannage) au lieu de refaire l'assistant. Chaque carte indique si l'étape est faite. L'assistant de première installation reste disponible en bas du menu.
- Les emojis et symboles de l'interface (✔, ⚠, ▶, ⏸, ★, 🌐, ♪, flèches des boutons) sont remplacés par de vraies icônes du jeu open source **Papicons** (Association Papillon, licence MIT).

## 1.12.3
- Anglais : la page des **raccourcis clavier** (groupes, actions, messages d'erreur) et la section **Aide et retours** (textes d'aide des champs « Ce que tu penses de Music Compagnon… », etc.) sont maintenant traduites.
- **Journal** en anglais : les lignes du journal (onglet Journal, copie, console) suivent la langue de l'application et changent automatiquement, y compris pour les lignes déjà écrites. Les rapports envoyés au développeur restent en français.
- Android 0.6.2 : activer le statut depuis la **tuile** relit maintenant les sessions de lecture à plusieurs reprises (1 à 20 s) et réactive le service d'accès aux notifications s'il n'est pas relié, pour voir tout de suite la musique déjà en cours au lieu d'attendre que tu ouvres l'appli. Non essayé sur un téléphone : à confirmer chez toi (sinon, envoie-moi la ligne « Diagnostic » affichée dans l'appli).

## 1.12.2
- Discord, YouTube à vitesse ×2 (ou autre) : la barre de progression affiche maintenant la **vraie** position et la vraie durée (elle n'est plus comprimée), et la position est renvoyée à Discord toutes les 4,1 s (la limite de Discord) pour rester assez précise ; des sauts de quelques secondes entre deux envois sont normaux.
- Discord, avance / recul rapides (flèches ← → de YouTube, clic sur la barre) : les sauts de 2 s et plus sont maintenant détectés (avant : plus de 5 s, donc les flèches de 5 s passaient inaperçues) et envoyés sans attendre l'espacement habituel de 3,5 s, dans la limite de 5 mises à jour par 20 s de Discord.
- Android 0.6.1 : activer le statut depuis la **tuile** le fait démarrer tout de suite (une activité invisible donne au SDK Discord l'Activity qu'il exige, au lieu d'attendre que tu ouvres l'appli) ; le désactiver depuis la tuile **retire** maintenant bien le statut de Discord (la demande de retrait n'était pas envoyée avant l'arrêt du SDK). Non essayé sur un téléphone : à confirmer chez toi.

## 1.12.1
- Deezer, MP3 personnels (ajoutés à la main dans une playlist, par exemple téléchargés depuis YouTube) : Deezer ne met pas à jour sa Media Session pour eux, donc l'appli affichait le titre, l'artiste et la pochette du titre **précédent**. Le titre, l'artiste et l'album sont maintenant lus dans le lecteur de Deezer (balises du fichier), sans pochette périmée. Aucun lien Deezer ni recherche n'est plus généré pour ces fichiers (ils mèneraient à un autre titre) ; ils ne sont pas partagés dans « Écouter avec des amis », puisque les amis ne peuvent pas les ouvrir.
- L'extension passe en 1.14.1 : recharge-la après la mise à jour.

## 1.12.0
- « Écouter avec des amis » : l'hôte peut **passer le rôle d'hôte** à un participant présent (bouton « Passer l'hôte » à côté de chaque personne). Le relais vérifie que c'est bien l'hôte qui le demande et que la personne est en ligne ; il doit être redéployé pour en tenir compte.
- YouTube, synchro : pendant une **publicité**, l'appli ne publie plus « position 0 » (ce qui ramenait tous les amis au début de la vidéo) et ne rouvre plus la vidéo chez l'ami qui voit une pub. Elle ne fait rien jusqu'à la fin de la pub.
- YouTube, affichage : le titre et la chaîne viennent maintenant du lecteur de la page, toujours à jour, et non de la Media Session, qui garde un instant le titre de la vidéo précédente avec la miniature de la nouvelle (YouTube Music inchangé).
- Deezer, fichiers MP3 : quand Deezer ne renseigne pas le titre dans la page, il est lu dans son lecteur (titre, artiste, album des balises du fichier).
- Relancer Music Compagnon alors qu'elle est ouverte la remet de nouveau au premier plan, même réduite ou cachée dans la zone de notification (la demande n'attendait que l'interface, qui ne tourne pas quand la fenêtre est réduite).
- Menu de l'extension : version, état de l'application et dernière commande reçue ; pour chaque plateforme, titre, artiste, position, volume, nombre d'onglets et version du script. Cliquable : une plateforme pour aller à son onglet (ou ouvrir son site), « Actualiser l'onglet », la ligne « Application » pour reconnecter, le code de la session pour le copier. L'extension passe en 1.14.0 : recharge-la après la mise à jour. Le message « script ancien » s'affichait à tort depuis la 1.9 : corrigé.

## 1.11.1
- « Écouter avec des amis » : tu peux changer de plateforme (Deezer, Spotify, YouTube, Twitch) pendant une session, sans la quitter ni recréer de salon. Les autres participants voient le changement tout de suite. Le relais doit être à jour pour le relayer.

## 1.11.0
- « Écouter avec des amis » : nouveau choix **Qui contrôle la lecture** — « L'hôte seul » (comme avant) ou « Tout le monde » : chaque participant peut alors mettre en pause, reprendre, avancer ou changer de titre pour tout le monde. Le mode se choisit à la création de la session et l'hôte peut le changer à tout moment ; il est affiché sur le tableau de bord et dans la page. Un geste de l'un n'est jamais renvoyé en écho à celui qui l'a fait.
- YouTube : une vidéo que tu regardes déjà n'est plus remplacée par celle de la session (le titre à ouvrir s'affiche à la place) ; la vidéo de la session ne remplace qu'un onglet YouTube resté sur l'**accueil**.
- Correction : la vidéo de la session ne s'ouvre plus en **double** quand aucun onglet YouTube n'est ouvert.
- Extension : le menu de l'extension affiche maintenant un suivi de l'écoute en groupe (état, code, mode, participants et ce qu'ils écoutent). L'extension passe en 1.13.0 : recharge-la après la mise à jour.

## 1.10.0
- « Écouter avec des amis » : le titre de l'hôte est maintenant lancé automatiquement aussi sur **YouTube** (la vidéo s'ouvre à la bonne seconde, dans l'onglet YouTube déjà ouvert ou dans un nouvel onglet) et sur **Spotify** (par ton compte Spotify relié, Premium requis : réglage « Spotify officiel »). Sans compte Spotify relié, ou si tu n'es pas sur la même plateforme que l'hôte, un bouton « Ouvrir sur ma plateforme » ouvre la page du titre ou une recherche ; dès que tu lances le titre, la pause / lecture et la position se calent.
- Les identifiants de titres reçus des autres sont vérifiés plateforme par plateforme (11 signes pour YouTube, 22 pour Spotify, des chiffres pour Deezer) avant d'être utilisés ; le navigateur n'ouvre que des adresses https de Deezer, Spotify et YouTube.
- Overlay OBS : tous les réglages (pochette, paroles, barre, couleur de la pochette ou couleur fixe, taille, opacité du fond, position, toujours visible) se font dans l'appli, page « Fonctionnalités », et s'appliquent tout de suite dans OBS, sans toucher à l'adresse ni recharger la source. Les anciennes options dans l'adresse fonctionnent encore et restent prioritaires.
- Extension : nouvelle commande « ouvrir un titre » (YouTube). L'extension passe en 1.12.0 : recharge-la après la mise à jour.

## 1.9.0
- Nouveau : « Écouter avec des amis ». Un bouton sous « En cours de lecture » du tableau de bord (et une entrée dans le menu) ouvre une page pour créer une session et obtenir un code d'invitation à 8 signes, ou rejoindre celle d'un ami en saisissant son code.
- Premier usage : choix d'un pseudonyme (2 à 24 caractères), conservé pour les sessions suivantes ; choix de ta plateforme musicale (Deezer, Spotify, YouTube, Twitch).
- L'hôte lance, les autres suivent : le titre est lancé automatiquement si toi et l'hôte êtes sur Deezer ; la pause / lecture et la position se calent sur n'importe quelle plateforme quand le titre est le même ; sinon l'appli t'indique le titre à lancer toi-même. L'option « Suivre l'hôte automatiquement » se décoche à tout moment.
- Tableau de bord, en direct : état de la connexion (connecté, reconnexion…, déconnecté), pseudonymes des présents (hôte, hors ligne), nombre de participants, ce que chacun écoute, durée et expiration de la session, arrivées et départs.
- Fiabilité : reconnexion automatique après une coupure (la place est gardée 45 s), un seul appareil par participant, hôte remplacé automatiquement s'il part, l'hôte peut exclure quelqu'un, session expirée après 2 h sans activité.
- Sécurité : codes tirés au hasard par le système, tentatives erronées limitées par adresse IP, toutes les données reçues sont revérifiées (pseudonymes, titres, tailles), connexion chiffrée (wss://) obligatoire hors réseau local, jeton secret jamais partagé.
- Il faut héberger le serveur relais fourni (dossier `relay`, image Docker et guide `relay/DEPLOY.md`, gratuit et sans carte bancaire sur Render grâce au fichier `render.yaml`) et coller son adresse dans l'appli.
- Si le relais est hébergé gratuitement et endormi, l'appli patiente jusqu'à 2 minutes pendant son réveil au lieu d'afficher une erreur ; nouveau réglage `RELAY_PROXY_HOPS` pour lire la bonne adresse IP derrière un proxy.
- Le relais public du projet est préréglé : il n'y a rien à saisir pour jouer avec des amis (adresse modifiable dans « Serveur relais »).

## 1.8.2
- Commandes Deezer (volume surtout) : les ordres de volume ont leur propre file et seul le dernier compte, au lieu d'attendre chacun la fin du précédent derrière lecture / suivant ; la vérification est plus rapide.
- Raccourcis de volume : des appuis rapprochés s'additionnent, au lieu de repartir tous du volume affiché (rafraîchi environ une fois par seconde).
- Extension : si le navigateur vient de réveiller l'extension, la commande réessaie un court instant au lieu d'échouer tout de suite (« aucun onglet Deezer »). L'extension passe en 1.11.1 : recharge-la après la mise à jour.
- Visualiseur : le style « points » est retiré (les réglages qui l'utilisaient passent en « barres »).
- Overlay : nouvelle case « Sur les paroles » pour dessiner le visualiseur derrière la ligne de paroles au lieu de au-dessus.
- Historique d'écoute : « Effacer l'historique » demande d'abord une confirmation, en rouge.
- Calage des paroles : pas de 0,10 s au lieu de 0,25 s.

## 1.8.1
- Visualiseur audio : cinq styles au choix (barres, miroir, courbe, points, segments), identiques dans l'overlay et la barre des tâches. Il s'active dans les réglages et dans le menu de l'icône de notification ; aucun son n'est enregistré ni envoyé.
- Barre des tâches : le visualiseur occupe une bande à droite des boutons de lecture (le panneau s'élargit) au lieu de passer derrière le texte.
- Overlay : le visualiseur s'arrête au-dessus de la bande de paroles et ne la recouvre plus.
- Overlay : une ligne de paroles trop longue défile doucement vers la gauche puis vers la droite, avec une courte pause aux extrémités ; une ligne courte reste centrée.
- Paroles : quand plusieurs versions existent (originale, romaji, traduite…), « Autre version » ouvre un menu qui liste toutes les versions trouvées avec leur aperçu, au lieu de les faire défiler une à une. Le choix est mémorisé par morceau.
- Paroles : calage manuel par morceau (boutons − et +, par pas de 0,25 s, clic sur la valeur pour remettre à zéro), enregistré pour la prochaine écoute.
- Paroles, synchronisation : prise en charge de la balise [offset:] des fichiers LRC, des horodatages mm:ss:cc et des balises mot à mot <mm:ss.xx> ; les résultats de recherche sont classés par durée la plus proche du morceau.
- Discord : le bouton « Écouter sur… » est supprimé, ainsi que son réglage.
- Discord, paroles dans le statut : les mises à jour sont espacées de façon régulière (4,1 s) pour rester sous la limite de Discord au lieu d'enchaîner une rafale puis de se bloquer. Nouvelle option « Afficher aussi la ligne suivante des paroles » (ligne ⏵ suivante) qui montre plus de texte avec le même nombre d'envois.
- Historique d'écoute : la liste se met à jour dès qu'on ouvre le menu, sans redémarrer l'application.
- Historique d'écoute : nouveau filtre par plateforme (Toutes, Deezer, Spotify, YouTube…) avec le nombre de morceaux ; les statistiques suivent le filtre, chaque morceau récent indique sa plateforme, et l'export CSV a une colonne « plateforme ».
- « Notes de la version » ouvre maintenant une page qui liste en détail les changements de chaque version, à partir de celle-ci, au lieu de réafficher le bandeau.

## 1.8.0
- Paroles : fenêtre « Paroles en grand » et fond flou d'après la pochette.
- Application et installateur en anglais : choix de la langue sur le premier écran de l'assistant, dans Paramètres → Langue et dans l'installateur.
- Rapport de plantage, carte Diagnostic, bandeau « Quoi de neuf » et logo dans le README.
- Apparence de l'application : couleur unie, dégradé ou couleur de la pochette.
- Romaji prioritaire pour les paroles japonaises ; les traductions dans une autre écriture sont ignorées.
- Installateur : réparation, mise à jour et désinstallation, raccourci Bureau et démarrage Windows cochés par défaut ; vérifié à chaque build sur un vrai Windows. SignPath est retiré.
- Android 0.6.0 : mise à jour automatique (détection sur GitHub, téléchargement vérifié par empreinte, installation en un geste), économie de batterie (notification et service seulement quand Deezer ou Spotify joue) et interface en anglais si le téléphone est en anglais.
