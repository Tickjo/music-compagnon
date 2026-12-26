# Héberger le bot Discord global

Le bot global est un petit serveur (`mc-bot`) qui garde **le jeton du bot en secret** et rejoint les salons vocaux à la demande des
utilisateurs de l'application. Chaque utilisateur envoie ses propres fichiers audio (convertis en Opus sur son ordinateur) ; le serveur
les diffuse dans le salon et relaie les ordres des personnes autorisées par l'hôte. **Il ne stocke rien sur disque** : les pistes restent
en mémoire le temps de la lecture et l'état est perdu au redémarrage (les sessions se terminent).

> Seuls des fichiers audio appartenant à l'utilisateur sont diffusés. Deezer, Spotify et YouTube interdisent de relayer leur contenu
> par un bot : l'application ne le fait pas.

## 1. Créer l'application Discord (portail développeur)

1. <https://discord.com/developers/applications> → **New Application** (nom : « Music Compagnon »).
2. **General Information** : note l'**Application ID**. C'est le « Client ID » de l'appli (préréglé sur `1583210249689501901` dans
   `src/globalbot/mod.rs`, constante `DEFAULT_CLIENT_ID` : change-la si tu utilises ta propre application).
3. **Bot** : *Reset Token* puis copie le jeton (il ne s'affiche qu'une fois). Garde les trois « Privileged Gateway Intents »
   **désactivés**. Active **Public Bot** pour que d'autres serveurs puissent l'inviter.
4. **OAuth2** : ajoute la redirection `http://127.0.0.1:47655/callback` et active **Public Client** (connexion sans secret).
   Le « Client Secret » n'est jamais utilisé.
5. **Installation** : garde « Guild Install » coché.
6. **Si un jeton a déjà été collé quelque part (chat, ticket, capture)**, fais de nouveau *Reset Token* : l'ancien est compromis.

Invitation du bot (bouton « Inviter le bot » de l'appli) : permissions « Voir le salon, Envoyer des messages, Se connecter, Parler, Définir le statut du salon vocal »
(valeur `281474979859456`), aucune autre.

Les commandes « / » (`/aide`, `/jouer`, `/pause`…, liste dans `bot/src/proto.rs`) sont enregistrées par le serveur à son démarrage.
Si elles n'apparaissent pas sur un serveur invité il y a longtemps, réinvite le bot avec « Inviter le bot ».

## 2. Déployer sur Render (gratuit)

Le fichier `render.yaml` déclare déjà le service **`music-compagnon-bot`** (Docker, offre *Free*, région Francfort) à côté du relais.

1. Render → **New → Blueprint** → ton dépôt (ou **Manual Sync** si le Blueprint existe déjà).
2. Dans le service `music-compagnon-bot` → **Environment** : ajoute le secret **`DISCORD_BOT_TOKEN`** (jamais dans le dépôt).
3. Attends le statut **Live**. `https://music-compagnon-bot.onrender.com/health` doit afficher `ok`.
4. Dans l'appli : « Bot vocal Discord » → « Bot global » → « Se connecter avec Discord ».

Si le service porte un autre nom, mets l'adresse `wss://<ton-service>.onrender.com` dans l'appli (« Réglages avancés » du bot global)
ou change `DEFAULT_URL` dans `src/globalbot/mod.rs`.

### Réglages (variables d'environnement)

| Variable | Défaut | Rôle |
|---|---|---|
| `DISCORD_BOT_TOKEN` | — (obligatoire) | Jeton du bot, **secret** |
| `PORT` | `8788` | Port d'écoute (Render le fournit) |
| `BOT_TRUST_PROXY` | `0` (`1` sur Render) | Lire l'adresse du client dans `X-Forwarded-For` |
| `BOT_PROXY_HOPS` | `1` (`2` sur Render) | Nombre de proxys de confiance devant le serveur |
| `BOT_MAX_MEMORY_MB` | `96` | Plafond de mémoire pour les pistes en attente |

### Limites à connaître

- **Veille :** l'offre gratuite endort le service après environ 15 minutes sans connexion ; le réveil prend environ une minute (l'appli
  affiche « le serveur gratuit se réveille »). Une session en cours le garde éveillé.
- **Mémoire (512 Mo) :** les pistes sont gardées en RAM (plafond ci-dessus, 3 pistes par session, 24 Mo par piste). Je n'ai pas pu mesurer
  la consommation réelle de serenity + songbird sur Render : surveille l'onglet *Metrics* au premier usage.
- **Trafic :** une piste Opus à 128 kbit/s pèse environ 60 Mo par heure d'écoute et par salon, à ajouter au trafic sortant vers Discord.
  Vérifie les quotas de l'offre gratuite.
- **Une seule instance :** l'état est en mémoire ; ne lance pas deux copies du service.

## 3. Sécurité

- Le jeton du bot n'existe que dans la variable `DISCORD_BOT_TOKEN` de Render ; il n'est ni journalisé, ni envoyé aux clients.
- L'application envoie son jeton d'accès Discord (permissions `identify` et `guilds`) en `wss://` ; le serveur le vérifie **une fois**
  auprès de Discord (`/oauth2/@me`) puis l'oublie.
- Le bot ne rejoint que le salon vocal où l'hôte se trouve **à cet instant**, et seulement sur un serveur dont l'hôte est membre.
- Les ordres des amis ne sont acceptés que s'ils sont autorisés par l'hôte, présents dans le salon, et limités à 4 par seconde ; ils
  sont exécutés par l'application de l'hôte, pas par le serveur.
- Limites contre les abus : connexions par adresse, sessions, mémoire, taille des messages, délai de poignée de main, blocage
  temporaire après des connexions invalides.
