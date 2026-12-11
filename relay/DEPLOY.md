# Héberger le relais « Écouter avec des amis »

Le relais est un petit programme (`mc-relay`) qui met en relation les amis : il garde en mémoire les sessions, leurs codes
d'invitation et la liste des participants, et transmet ce que chacun écoute. **Il n'a besoin d'aucune base de données** et ne
conserve rien : si on le redémarre, les sessions en cours se terminent (les amis recréent une session).

Un seul relais suffit pour tous tes amis : chacun colle **la même adresse** (`wss://…`) dans l'appli, page « Écouter avec des amis »
→ « Serveur relais ». Une machine minuscule (256 Mo) tient des centaines de sessions.

> **Une seule instance.** L'état est en mémoire : ne lance jamais deux copies derrière le même nom (les amis pourraient
> tomber sur des copies différentes et ne plus se voir).

## Option 1 — Fly.io (gratuit ou quelques centimes par mois, recommandé)

1. Crée un compte sur <https://fly.io> et installe `flyctl` (<https://fly.io/docs/flyctl/install/>), puis `fly auth login`.
2. Depuis la **racine du dépôt** :
   ```bash
   fly launch --no-deploy --copy-config --config relay/fly.toml --dockerfile relay/Dockerfile
   ```
   Choisis un nom d'application unique (il devient l'adresse) et refuse la base de données / Redis.
3. `fly deploy --config relay/fly.toml`
4. Ton adresse est `wss://<nom-de-ton-app>.fly.dev`. Vérifie : `https://<nom>.fly.dev/health` doit afficher `ok`.
5. Colle `wss://<nom>.fly.dev` dans l'appli → « Écouter avec des amis » → « Serveur relais » → « Enregistrer ».

Fly.io fournit le chiffrement (TLS) : l'appli exige `wss://` pour tout serveur public.

## Option 2 — Railway / Render / tout hébergeur de conteneurs

Déploie le dépôt avec le `relay/Dockerfile` (contexte = racine du dépôt). Variables : `PORT` (souvent fournie), `RELAY_TRUST_PROXY=1`.
L'adresse publique `https://…` devient `wss://…`. Désactive la mise en veille automatique (les sessions sont en mémoire).

## Option 3 — Ton propre serveur (VPS)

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
| `RELAY_TRUST_PROXY` | `0` | `1` derrière un proxy de confiance : l'IP réelle vient de `Fly-Client-IP` / `X-Forwarded-For` (sinon toutes les limites par IP s'appliqueraient au proxy). **Ne l'active que si le relais n'est joignable que par le proxy.** |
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
