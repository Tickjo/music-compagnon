package com.musicoverlay.providers;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.musicoverlay.bridge.BridgeClient;
import com.musicoverlay.bridge.BridgeProtocol;
import com.musicoverlay.config.ConfigManager;
import com.musicoverlay.core.ConnectionStatus;
import com.musicoverlay.core.MusicProvider;
import com.musicoverlay.core.MusicState;
import com.musicoverlay.core.PlaylistInfo;
import com.musicoverlay.core.TrackInfo;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;

/**
 * Deezer Web (onglet Brave) via l'extension et le bridge local.
 * Seules les fonctions réellement exposées par la chaîne sont proposées ; une commande qui échoue
 * remonte un code d'erreur explicite ({@link #lastError()}) au lieu d'être ignorée silencieusement.
 */
public final class DeezerProvider implements MusicProvider, BridgeClient.Listener {
    private static final long ERROR_TTL_MS = 5000;
    private static final long REQUEST_TIMEOUT_S = 15;

    private final BridgeClient bridge = new BridgeClient(this);
    /** Plateforme choisie dans l'application (« deezer » par défaut, pour les anciennes versions qui ne l'annoncent pas). */
    private volatile String platform = "deezer";
    /** Playlists utilisables (Deezer actif, même s'il n'est pas la source affichée). */
    private volatile boolean playlistsAvailable = true;
    private final AtomicInteger ids = new AtomicInteger(1);
    private final Map<Integer, Consumer<String>> failHandlers = new ConcurrentHashMap<>();
    private final Map<String, CompletableFuture<List<TrackInfo>>> trackFutures = new ConcurrentHashMap<>();
    private volatile CompletableFuture<List<PlaylistInfo>> playlistFuture;
    private volatile MusicState state;
    private volatile String stateKey;      // clé du morceau en cours (même formule que l'application)
    private volatile Lyrics lyrics;

    /** Paroles horodatées reçues de l'application (triées par temps). */
    private record Lyrics(String key, double[] times, String[] texts) {}
    private volatile String error;
    private volatile long errorAt;

    @Override public String id() { return "deezer"; }

    @Override public void start() { bridge.start(); }

    @Override public void stop() { bridge.stop(); state = null; }

    @Override public void reconnect() { bridge.reconnect(); }

    public boolean isRunning() { return bridge.isRunning(); }

    // ── État ────────────────────────────────────────────────────────────────

    @Override
    public ConnectionStatus status() {
        if (!ConfigManager.get().enabled) return ConnectionStatus.DISABLED;
        if (bridge.isBadToken()) return ConnectionStatus.BAD_TOKEN;
        if (bridge.isNoToken()) return ConnectionStatus.NO_TOKEN;
        if (!bridge.isOpen()) return bridge.isConnecting() ? ConnectionStatus.CONNECTING : ConnectionStatus.BRIDGE_OFFLINE;
        if (!bridge.isExtensionConnected()) return ConnectionStatus.NO_EXTENSION;
        if (state == null) return switch (platform) {
            case "spotify" -> ConnectionStatus.NO_SPOTIFY;
            case "youtube" -> ConnectionStatus.NO_YOUTUBE;
            case "twitch" -> ConnectionStatus.NO_TWITCH;
            default -> ConnectionStatus.NO_DEEZER;
        };
        return ConnectionStatus.CONNECTED;
    }

    @Override public MusicState state() { return state; }

    @Override
    public String lastError() {
        String e = error;
        if (e != null && System.currentTimeMillis() - errorAt > ERROR_TTL_MS) { error = null; return null; }
        return e;
    }

    private void setError(String code) {
        error = code == null ? "unknown" : code;
        errorAt = System.currentTimeMillis();
    }

    // ── Listener du bridge (threads réseau) ──────────────────────────────────

    @Override public void onConnection() { /* le statut est calculé à la demande */ }

    @Override
    public void onState(JsonObject s) {
        if (s == null) { state = null; stateKey = null; return; }
        stateKey = trackKey(s);
        long now = System.currentTimeMillis();
        String title = BridgeProtocol.str(s, "title");
        JsonElement vol = s.get("volume");
        boolean playing = BridgeProtocol.bool(s, "playing");
        double position = Math.max(0, BridgeProtocol.num(s, "position", 0));
        double duration = Math.max(0, BridgeProtocol.num(s, "duration", 0));
        String artist = BridgeProtocol.str(s, "artist");

        // Entre deux synchronisations la position est interpolée (MusicState.positionAt). Pour éviter un
        // petit retour en arrière à chaque réception (le lecteur n'indique souvent que des secondes entières),
        // on lisse : la position affichée se rapproche de la valeur réelle (30 % de l'écart à chaque réception) tant que
        // l'écart reste sous 1,5 s, sur la même piste. Elle CONVERGE : avant, la position prédite était gardée telle quelle
        // et un retard de moins de 1,5 s (latence, mise en arrière-plan de l'onglet) ne se corrigeait jamais, d'où des
        // paroles en retard qui duraient jusqu'à la fin du morceau. Un saut plus grand (déplacement dans le morceau)
        // reprend tout de suite la valeur réelle.
        MusicState prev = state;
        if (prev != null && playing && prev.playing() && prev.hasTrack() && title != null && title.equals(prev.title())
                && java.util.Objects.equals(artist, prev.artist()) && Math.abs(prev.durationSec() - duration) < 2) {
            double predicted = prev.positionAt(now);
            if (Math.abs(predicted - position) < 1.5) position = predicted + (position - predicted) * 0.3;
        }

        // Source annoncée par l'application / l'extension : "spotify" ou (défaut, anciens scripts) "deezer".
        String service = knownPlatform(BridgeProtocol.str(s, "provider"));
        state = new MusicState(
                service, title, artist,
                BridgeProtocol.str(s, "album"),
                BridgeProtocol.str(s, "cover"),
                playing, position, duration,
                vol == null || vol.isJsonNull() ? 1.0 : Math.max(0, Math.min(1, vol.getAsDouble())),
                BridgeProtocol.bool(s, "canVolume"),
                BridgeProtocol.bool(s, "canSeek"),
                BridgeProtocol.str(s, "diag"),
                now);
    }

    /** Même clé que l'application : titre, artiste, album (sans espaces autour), séparés par U+0001. La durée n'en fait PAS partie :
     *  le lecteur la corrige en cours de morceau, ce qui faisait disparaître les paroles. */
    private static String trackKey(JsonObject s) {
        String title = trimmed(BridgeProtocol.str(s, "title")), artist = trimmed(BridgeProtocol.str(s, "artist")), album = trimmed(BridgeProtocol.str(s, "album"));
        return title + "\u0001" + artist + "\u0001" + album;
    }

    private static String trimmed(String v) { return v == null ? "" : v.trim(); }

    @Override
    public void onLyrics(String key, JsonArray lines) {
        if (key == null || lines == null) { lyrics = null; return; }
        List<double[]> t = new ArrayList<>();
        List<String> x = new ArrayList<>();
        for (JsonElement e : lines) {
            try {
                JsonArray a = e.getAsJsonArray();
                t.add(new double[]{a.get(0).getAsDouble()});
                x.add(a.get(1).isJsonNull() ? "" : a.get(1).getAsString());
            } catch (RuntimeException ignored) { /* ligne illisible : ignorée */ }
        }
        if (t.isEmpty()) { lyrics = null; return; }
        double[] times = new double[t.size()];
        for (int i = 0; i < times.length; i++) times[i] = t.get(i)[0];
        lyrics = new Lyrics(key, times, x.toArray(new String[0]));
    }

    @Override
    public String lyricAt(double pos) {
        Lyrics l = lyrics;
        String k = stateKey;
        if (l == null || k == null || !l.key().equals(k)) return null; // paroles d'un autre morceau : jamais affichées
        int lo = 0, hi = l.times().length; // premier indice dont le temps dépasse pos
        while (lo < hi) {
            int mid = (lo + hi) >>> 1;
            if (l.times()[mid] <= pos) lo = mid + 1; else hi = mid;
        }
        return lo == 0 ? "" : l.texts()[lo - 1];
    }

    @Override
    public void onPlaylists(JsonArray items) {
        CompletableFuture<List<PlaylistInfo>> f = playlistFuture;
        if (f == null) return;
        List<PlaylistInfo> out = new ArrayList<>();
        for (JsonElement e : items) {
            if (!e.isJsonObject()) continue;
            JsonObject o = e.getAsJsonObject();
            String id = BridgeProtocol.str(o, "id");
            if (id == null) continue;
            String title = BridgeProtocol.str(o, "title");
            out.add(new PlaylistInfo(id, title == null ? "Playlist" : title, BridgeProtocol.str(o, "cover"), (int) BridgeProtocol.num(o, "count", 0)));
        }
        f.complete(out);
    }

    @Override
    public void onTracks(String playlistId, JsonArray items) {
        CompletableFuture<List<TrackInfo>> f = playlistId == null ? null : trackFutures.remove(playlistId);
        if (f == null) return;
        List<TrackInfo> out = new ArrayList<>();
        for (JsonElement e : items) {
            if (!e.isJsonObject()) continue;
            JsonObject o = e.getAsJsonObject();
            String id = BridgeProtocol.str(o, "id");
            if (id == null) continue;
            out.add(new TrackInfo(id, nz(BridgeProtocol.str(o, "title")), nz(BridgeProtocol.str(o, "artist")),
                    nz(BridgeProtocol.str(o, "album")), BridgeProtocol.str(o, "cover"), (int) BridgeProtocol.num(o, "duration", 0)));
        }
        f.complete(out);
    }

    @Override
    public void onResult(int id, boolean ok, String err) {
        if (id == volCmdId) {
            volInFlight = false;
            Double p = volPending;
            volPending = null;
            if (p != null) sendVolume(p);
        }
        Consumer<String> h = failHandlers.remove(id);
        if (!ok && h != null) h.accept(err);
    }

    private static String nz(String s) { return s == null ? "" : s; }

    // ── Commandes ────────────────────────────────────────────────────────────

    private int send(String action, Consumer<JsonObject> params, Consumer<String> onFail) {
        int id = ids.getAndIncrement();
        if (!bridge.isOpen()) { if (onFail != null) onFail.accept("bridge_offline"); else setError("bridge_offline"); return id; }
        JsonObject cmd = BridgeProtocol.command(id, action);
        if (params != null) params.accept(cmd);
        if (failHandlers.size() > 64) failHandlers.clear(); // pas de fuite si des résultats ne reviennent jamais
        failHandlers.put(id, onFail != null ? onFail : this::setError);
        bridge.send(cmd);
        return id;
    }

    private void simple(String action) { send(action, null, null); }

    @Override public void play() { simple("play"); }

    @Override public void pause() { simple("pause"); }

    @Override public void toggle() { simple("toggle"); }

    @Override public void next() { simple("next"); }

    @Override public void previous() { simple("prev"); }

    @Override
    public void seek(double seconds) {
        MusicState s = state;
        if (s != null && !s.canSeek()) { setError("cannot_seek"); return; }
        // Aucune mise à jour « optimiste » : la position affichée vient toujours du lecteur Deezer.
        send("seek", c -> c.addProperty("seconds", Math.max(0, seconds)), null);
    }

    private volatile boolean volInFlight;
    private volatile long volSentAt;
    private volatile int volCmdId = -1;
    private volatile Double volPending;

    /**
     * Volume du lecteur Deezer (curseur de la page, sinon élément audio). Pendant un glissement, une seule
     * commande est en vol à la fois : la dernière valeur demandée est envoyée dès que la précédente est confirmée.
     */
    @Override
    public void setVolume(double volume) {
        MusicState s = state;
        if (s == null || !s.canVolume()) { setError("cannot_set_volume"); return; }
        double v = Math.max(0, Math.min(1, volume));
        if (volInFlight && System.currentTimeMillis() - volSentAt < 4000) { volPending = v; return; }
        sendVolume(v);
    }

    private void sendVolume(double v) {
        volInFlight = true;
        volSentAt = System.currentTimeMillis();
        volCmdId = send("volume", c -> c.addProperty("value", v), null);
    }

    @Override public void onPlatform(String p) { platform = knownPlatform(p); }
    @Override public void onPlaylistsAvailable(boolean available) { playlistsAvailable = available; }

    /** Plateformes connues de l'application ; toute autre valeur (ou ancien script sans champ) = Deezer. */
    private static String knownPlatform(String p) {
        return "spotify".equals(p) || "youtube".equals(p) || "twitch".equals(p) ? p : "deezer";
    }

    /** Les playlists ne sont disponibles qu'avec Deezer. */
    @Override public boolean supportsPlaylists() { return playlistsAvailable; }

    @Override
    public CompletableFuture<List<PlaylistInfo>> playlists() {
        CompletableFuture<List<PlaylistInfo>> f = new CompletableFuture<List<PlaylistInfo>>().orTimeout(REQUEST_TIMEOUT_S, TimeUnit.SECONDS);
        playlistFuture = f;
        send("getPlaylists", null, code -> f.completeExceptionally(new RuntimeException(code)));
        return f;
    }

    @Override
    public CompletableFuture<List<TrackInfo>> tracks(String playlistId) {
        CompletableFuture<List<TrackInfo>> f = new CompletableFuture<List<TrackInfo>>().orTimeout(REQUEST_TIMEOUT_S, TimeUnit.SECONDS);
        trackFutures.put(playlistId, f);
        f.whenComplete((r, t) -> trackFutures.remove(playlistId, f));
        send("getTracks", c -> c.addProperty("playlistId", playlistId), code -> f.completeExceptionally(new RuntimeException(code)));
        return f;
    }

    @Override
    public void playTrack(String trackId) {
        send("playTrack", c -> c.addProperty("trackId", trackId), null);
    }

    @Override
    public void playPlaylist(String playlistId, String trackId) {
        send("playPlaylist", c -> {
            c.addProperty("playlistId", playlistId);
            if (trackId != null) c.addProperty("trackId", trackId);
        }, null);
    }

    @Override
    public void shufflePlaylist(String playlistId) {
        send("playPlaylist", c -> {
            c.addProperty("playlistId", playlistId);
            c.addProperty("shuffle", true);
        }, null);
    }

    /** Traduit l'échec d'une requête (futur) en code d'erreur lisible. */
    public static String errorCode(Throwable t) {
        Throwable root = t;
        while (root.getCause() != null && !(root instanceof TimeoutException)) root = root.getCause();
        if (root instanceof TimeoutException) return "timeout";
        return root.getMessage() == null ? "unknown" : root.getMessage();
    }
}
