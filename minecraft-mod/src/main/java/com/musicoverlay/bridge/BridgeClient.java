package com.musicoverlay.bridge;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.musicoverlay.MusicOverlayClient;
import com.musicoverlay.config.ConfigManager;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.WebSocket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.time.Duration;
import java.util.concurrent.CompletionStage;
import java.util.concurrent.Executors;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.ScheduledFuture;
import java.util.concurrent.TimeUnit;

/**
 * Client WebSocket vers le bridge local (127.0.0.1). Aucune opération bloquante sur le thread principal :
 * connexion, lecture et envoi se font sur des threads daemon. Reconnexion automatique avec délai croissant.
 * Les rappels du {@link Listener} sont appelés depuis ces threads (pas depuis le thread de rendu).
 */
public final class BridgeClient {

    public interface Listener {
        void onConnection();

        void onState(JsonObject stateOrNull);

        void onPlaylists(JsonArray items);

        void onTracks(String playlistId, JsonArray items);

        void onResult(int id, boolean ok, String error);

        /** Paroles du morceau en cours ({@code lines} = tableau de [secondes, texte]) ou null quand il n'y en a pas. */
        default void onLyrics(String key, JsonArray linesOrNull) {}

        /** Plateforme choisie dans l'application : "deezer", "spotify", "youtube" ou "twitch". */
        default void onPlatform(String platform) {}

        /** Les playlists (Deezer) sont-elles utilisables ? Vrai aussi quand Deezer est actif sans être la source affichée. */
        default void onPlaylistsAvailable(boolean available) {}
    }

    private static final int MAX_BACKOFF_MS = 10_000;

    private final Listener listener;
    private final HttpClient http = HttpClient.newBuilder().connectTimeout(Duration.ofSeconds(3)).build();
    private final ScheduledExecutorService scheduler = Executors.newSingleThreadScheduledExecutor(r -> daemon(r, "MusicOverlay-bridge"));
    private final ExecutorService sender = Executors.newSingleThreadExecutor(r -> daemon(r, "MusicOverlay-send"));

    private volatile Conn current;
    private volatile boolean running;
    private volatile boolean connecting;
    private volatile boolean open;
    private volatile boolean extensionConnected;
    private volatile boolean badToken;
    private volatile boolean noToken;
    private volatile boolean everLoggedOffline;
    private int backoffMs = 2000;
    private ScheduledFuture<?> reconnectTask;

    public BridgeClient(Listener listener) {
        this.listener = listener;
    }

    private static Thread daemon(Runnable r, String name) {
        Thread t = new Thread(r, name);
        t.setDaemon(true);
        return t;
    }

    public boolean isOpen() { return open; }

    public boolean isExtensionConnected() { return open && extensionConnected; }

    public boolean isBadToken() { return badToken; }

    public boolean isNoToken() { return noToken; }

    public boolean isRunning() { return running; }

    public boolean isConnecting() { return connecting; }

    public synchronized void start() {
        if (running) return;
        running = true;
        backoffMs = 2000;
        connect();
    }

    public synchronized void stop() {
        running = false;
        cancelReconnect();
        Conn c = current;
        current = null;
        if (c != null && c.sock != null) {
            try { c.sock.sendClose(WebSocket.NORMAL_CLOSURE, "bye"); } catch (Exception ignored) { /* ignore */ }
            try { c.sock.abort(); } catch (Exception ignored) { /* ignore */ }
        }
        open = false;
        extensionConnected = false;
        connecting = false;
        listener.onConnection();
    }

    /** Nouvelle tentative immédiate (réinitialise le refus de jeton et le délai). */
    public synchronized void reconnect() {
        badToken = false;
        backoffMs = 2000;
        cancelReconnect();
        Conn c = current;
        current = null;
        if (c != null && c.sock != null) {
            try { c.sock.abort(); } catch (Exception ignored) { /* ignore */ }
        }
        open = false;
        extensionConnected = false;
        connecting = false;
        running = true;
        connect();
    }

    public void send(JsonObject message) {
        String json = message.toString();
        sender.execute(() -> {
            Conn c = current;
            if (c == null || c.sock == null || !open) return;
            try {
                c.sock.sendText(json, true).get(5, TimeUnit.SECONDS);
            } catch (Exception e) {
                MusicOverlayClient.LOGGER.debug("Envoi au bridge impossible : {}", e.toString());
            }
        });
    }

    // ── Connexion ────────────────────────────────────────────────────────────

    private synchronized void connect() {
        if (!running || connecting || open) return;
        String token = resolveToken();
        if (token.isEmpty()) {
            if (!noToken) {
                noToken = true;
                MusicOverlayClient.LOGGER.info("Music Overlay : jeton du bridge introuvable (lance le bridge une fois, voir README).");
            }
            listener.onConnection();
            scheduleReconnect();
            return;
        }
        noToken = false;
        connecting = true;
        listener.onConnection();
        Conn conn = new Conn(token);
        current = conn;
        URI uri = URI.create("ws://127.0.0.1:" + ConfigManager.get().bridgePort);
        http.newWebSocketBuilder().connectTimeout(Duration.ofSeconds(3)).buildAsync(uri, conn).whenComplete((w, err) -> {
            if (err != null) conn.closed(false);
        });
    }

    private synchronized void scheduleReconnect() {
        if (!running || badToken) return;
        cancelReconnect();
        reconnectTask = scheduler.schedule(this::connect, backoffMs, TimeUnit.MILLISECONDS);
        backoffMs = Math.min(backoffMs * 2, MAX_BACKOFF_MS);
    }

    private synchronized void cancelReconnect() {
        if (reconnectTask != null) reconnectTask.cancel(false);
        reconnectTask = null;
    }

    /** Jeton saisi dans la config, sinon celui écrit par le bridge dans ~/.music-overlay/bridge.json. */
    private static String resolveToken() {
        String cfg = ConfigManager.get().bridgeToken;
        if (cfg != null && !cfg.isBlank()) return cfg.trim();
        try {
            String home = System.getenv("MUSIC_OVERLAY_HOME");
            Path dir = home != null && !home.isBlank() ? Paths.get(home) : Paths.get(System.getProperty("user.home"), ".music-overlay");
            Path file = dir.resolve("bridge.json");
            if (Files.isRegularFile(file)) {
                JsonObject o = JsonParser.parseString(Files.readString(file, StandardCharsets.UTF_8)).getAsJsonObject();
                JsonElement t = o.get("token");
                if (t != null && !t.isJsonNull()) return t.getAsString().trim();
            }
        } catch (Exception e) {
            MusicOverlayClient.LOGGER.debug("Lecture du jeton impossible : {}", e.toString());
        }
        return "";
    }

    private final class Conn implements WebSocket.Listener {
        private final String token;
        private final StringBuilder buffer = new StringBuilder();
        private volatile WebSocket sock;
        private boolean done;

        Conn(String token) { this.token = token; }

        @Override
        public void onOpen(WebSocket ws) {
            if (current != this) { ws.abort(); return; }
            sock = ws;
            ws.sendText(BridgeProtocol.hello(token).toString(), true);
            synchronized (BridgeClient.this) {
                connecting = false;
                open = true;
                backoffMs = 2000;
                everLoggedOffline = false;
            }
            MusicOverlayClient.LOGGER.info("Music Overlay : connecté au bridge.");
            listener.onConnection();
            ws.request(1);
        }

        @Override
        public CompletionStage<?> onText(WebSocket ws, CharSequence data, boolean last) {
            buffer.append(data);
            if (last) {
                String text = buffer.toString();
                buffer.setLength(0);
                if (current == this) handle(text);
            }
            ws.request(1);
            return null;
        }

        @Override
        public CompletionStage<?> onClose(WebSocket ws, int statusCode, String reason) {
            if (statusCode == 4403) {
                badToken = true;
                MusicOverlayClient.LOGGER.warn("Music Overlay : le bridge a refusé le jeton.");
            }
            closed(true);
            return null;
        }

        @Override
        public void onError(WebSocket ws, Throwable error) {
            closed(true);
        }

        void closed(boolean wasOpen) {
            synchronized (BridgeClient.this) {
                if (done) return;
                done = true;
                if (current != this) return; // remplacée par une connexion plus récente
                connecting = false;
                open = false;
                extensionConnected = false;
                current = null;
            }
            if (wasOpen) MusicOverlayClient.LOGGER.info("Music Overlay : connexion au bridge perdue.");
            else if (!everLoggedOffline) {
                everLoggedOffline = true;
                MusicOverlayClient.LOGGER.info("Music Overlay : bridge injoignable, nouvelle tentative automatique.");
            }
            listener.onState(null);
            listener.onConnection();
            scheduleReconnect();
        }

        private void handle(String text) {
            try {
                JsonObject o = JsonParser.parseString(text).getAsJsonObject();
                String type = BridgeProtocol.str(o, "type");
                if (type == null) return;
                switch (type) {
                    case BridgeProtocol.STATUS -> {
                        extensionConnected = BridgeProtocol.bool(o, "extension");
                        listener.onConnection();
                    }
                    case BridgeProtocol.STATE -> {
                        JsonElement s = o.get("state");
                        listener.onState(s != null && s.isJsonObject() ? s.getAsJsonObject() : null);
                    }
                    case BridgeProtocol.PLAYLISTS -> {
                        JsonElement items = o.get("items");
                        listener.onPlaylists(items != null && items.isJsonArray() ? items.getAsJsonArray() : new JsonArray());
                    }
                    case BridgeProtocol.TRACKS -> {
                        JsonElement items = o.get("items");
                        listener.onTracks(BridgeProtocol.str(o, "playlistId"),
                                items != null && items.isJsonArray() ? items.getAsJsonArray() : new JsonArray());
                    }
                    case BridgeProtocol.RESULT -> listener.onResult(
                            (int) BridgeProtocol.num(o, "id", -1), BridgeProtocol.bool(o, "ok"), BridgeProtocol.str(o, "error"));
                    case BridgeProtocol.LYRICS -> {
                        JsonElement lines = o.get("lines");
                        listener.onLyrics(BridgeProtocol.str(o, "key"), lines != null && lines.isJsonArray() ? lines.getAsJsonArray() : null);
                    }
                    case "platform" -> {
                        String pf = BridgeProtocol.str(o, "platform");
                        listener.onPlatform(pf);
                        // plusieurs plateformes actives : « playlists » dit si Deezer l'est ; absent = seulement si Deezer est la source
                        JsonElement pl = o.get("playlists");
                        listener.onPlaylistsAvailable(pl != null && pl.isJsonPrimitive() ? pl.getAsBoolean() : "deezer".equals(pf));
                    }
                    case "platforms" -> { /* liste des plateformes actives : informative, le mod n'en a pas besoin */ }
                    default -> { /* ignoré */ }
                }
            } catch (Exception e) {
                MusicOverlayClient.LOGGER.debug("Message du bridge ignoré : {}", e.toString());
            }
        }
    }
}
