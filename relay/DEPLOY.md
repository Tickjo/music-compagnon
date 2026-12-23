# Héberger le relais « Écouter avec des amis »

Le relais est un petit programme (`mc-relay`) qui met en relation les amis : il garde en mémoire les sessions, leurs codes
d'invitation et la liste des participants, et transmet ce que chacun écoute. **Il n'a besoin d'aucune base de données** et ne
conserve rien : si on le redémarre, les sessions en cours se terminent (les amis recréent une session).

Un seul relais suffit pour tous tes amis : chacun colle **la même adresse** (`wss://…`) dans l'appli, page « Écouter avec des amis »
→ « Serveur relais ». Une machine minuscule (256 Mo) tient des centaines de sessions.

> **Une seule instance.** L'état est en mémoire : ne lance jamais deux copies derrière le même nom (les amis pourraient
> tomber sur des copies différentes et ne plus se voir).

## Option 1 — Render (gratuit, sans carte bancaire, recommandé)

C'est la seule offre gratuite vérifiée (décembre 2026) qui n'exige ni carte bancaire ni installation, accepte Docker et les WebSockets
et ne demande rien à tes amis.

1. Mets le dépôt sur ton compte GitHub (un *fork* suffit), puis crée un compte sur <https://render.com> (connexion avec GitHub).
2. **New → Blueprint**, choisis ce dépôt : Render lit `render.yaml` (Docker, offre *Free*, région Francfort, `/health`) et déploie.
3. Ton adresse est `https://music-compagnon-relais.onrender.com` (ou le nom proposé si celui-ci est pris). Vérifie que
   `…/health` affiche `ok`, puis colle **`wss://music-compagnon-relais.onrender.com`** dans l'appli → « Écouter avec des amis » →
   « Serveur relais » → « Enregistrer ». Tes amis collent la même adresse.

L'appli est préréglée sur `wss://music-compagnon-relais.onrender.com` (constante `DEFAULT_RELAY` dans `src/party.rs`) : si tu
héberges ton propre relais sous un autre nom, change-la ou saisis ton adresse dans l'appli.

À savoir sur l'offre gratuite :
- **Mise en veille :** sans aucune connexion pendant 15 min, le serveur s'endort et met environ 1 min à se réveiller. L'appli
  l'attend (le statut reste sur « Connexion… » jusqu'à 2 min). Tant qu'une session est ouverte, l'activité le garde éveillé.
- **Heures :** 750 h/mois, soit un mois entier pour un seul service. **Trafic :** 5 Go/mois ; une session à 4 amis consomme de
  l'ordre de 15 Mo par heure (estimation), soit plusieurs centaines d'heures d'écoute par mois.
- Les sessions sont en mémoire : si le serveur redémarre (mise à jour, veille avec session vide), elles se terminent, comme prévu.
- **IP des joueurs :** Render ajoute deux entrées à `X-Forwarded-For` (d'après ce que j'ai pu lire, sans pouvoir le vérifier moi-même),
  d'où `RELAY_PROXY_HOPS=2` dans `render.yaml`. Si des amis reçoivent « trop de tentatives » alors qu'ils n'ont rien fait de mal, essaie
  `1` ou `3` dans les variables d'environnement du service.

## Option 2 — Ne jamais dormir : Oracle Cloud « Always Free »

Une petite machine virtuelle gratuite à vie (carte bancaire demandée pour vérifier l'identité, aucun prélèvement), sans mise en veille.
Inconvénient : l'inscription est plus longue et la région choisie peut manquer de capacité (« Out of host capacity »). Suis l'option 3
(VPS) sur cette machine, avec Caddy pour le HTTPS. Oracle peut récupérer une machine presque inactive (moins de 20 % d'utilisation
pendant 7 jours) : le relais en fait partie, garde un œil sur la console.

## Option 2 bis — Fly.io, Railway, Koyeb

Ces offres ne sont plus gratuites sans carte bancaire (Fly.io : 5 $ de crédit par mois avec carte ; Koyeb demande une carte ; Railway
s'arrête après le crédit d'essai). Si tu en as déjà un, déploie `relay/Dockerfile` (contexte = racine du dépôt) avec `RELAY_TRUST_PROXY=1` ;
pour Fly.io, `relay/fly.toml` est prêt : `fly launch --no-deploy --copy-config --config relay/fly.toml --dockerfile relay/Dockerfile`
puis `fly deploy --config relay/fly.toml`. Désactive toute mise en veille automatique.

## Option 3 — Ton propre serveur (VPS ou machine Oracle)

```bash
docker build -f relay/Dockerfile -t mc-relay .
docker run -d --restart unless-stopped --name mc-relay -p 127.0.0.1:8787:8787 mc-relay
```
Puis un reverse proxy qui fournit le TLS, par exemple Caddy (`Caddyfile`) :
```
relais.exemple.fr {
    reverse_proxy 127.0.0.1:8787
}
```
(Caddy transmet les WebSocket tout seul et obtient le certificat Let's Encrypt.) Adresse : `wss://relais.exemple.fr`.
Sans Docker : `cargo build --release -p mc-relay` puis `PORT=8787 RELAY_TRUST_PROXY=1 ./target/release/mc-relay`.

## Réglages (variables d'environnement)

| Variable | Défaut | Rôle |
|---|---|---|
| `PORT` | `8787` | port d'écoute |
| `RELAY_TRUST_PROXY` | `0` | `1` derrière un proxy de confiance : l'IP réelle vient de `X-Forwarded-For` (ou de `Fly-Client-IP`, uniquement sur Fly.io) (sinon toutes les limites par IP s'appliqueraient au proxy). **Ne l'active que si le relais n'est joignable que par le proxy.** |
| `RELAY_PROXY_HOPS` | `1` | avec `RELAY_TRUST_PROXY=1` : nombre de proxys de confiance devant le relais ; l'IP du joueur est l'entrée `X-Forwarded-For` située à cette place en partant de la fin (Render : `2`) |
| `RELAY_MAX_SESSIONS` | `5000` | sessions simultanées maximum |

Limites intégrées : 8 participants par session ; session expirée après 2 h sans activité ou 12 h au total ; place gardée 45 s
après une coupure ; 8 codes erronés par minute et par IP avant blocage de 5 min ; 6 créations de session par minute et par IP ;
20 connexions simultanées par IP ; 5 messages par seconde par connexion ; messages de 4 Ko maximum.

## Vérifier et surveiller

- Sonde de santé : `GET /health` → `200 ok` (utilisée par Fly.io et le `HEALTHCHECK` du Dockerfile).
- Journaux : `fly logs` (ou `docker logs mc-relay`) — le relais n'écrit que son démarrage ; il ne journalise ni pseudonymes ni titres.
- Essai local sans Internet : `PORT=8787 cargo run -p mc-relay` puis, dans l'appli, `ws://127.0.0.1:8787` (le `ws://` non chiffré n'est accepté que vers cette machine ou un réseau local).

## Ce que le relais voit et ne voit pas

Il reçoit le pseudonyme, la plateforme choisie et le titre / l'artiste / la position de ce que chacun écoute, pendant la session
seulement, et l'adresse IP de connexion (utilisée pour les limites, jamais transmise aux autres participants). Le jeton secret de
chaque appli n'est conservé que sous forme d'empreinte (SHA-256) et n'est jamais renvoyé aux autres.
