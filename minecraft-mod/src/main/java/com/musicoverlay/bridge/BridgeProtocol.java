package com.musicoverlay.bridge;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;

/** Constantes et petits utilitaires du protocole JSON échangé avec le bridge (voir bridge/server.js). */
public final class BridgeProtocol {
    public static final String HELLO = "hello";
    public static final String CMD = "cmd";
    public static final String STATUS = "status";
    public static final String STATE = "state";
    public static final String PLAYLISTS = "playlists";
    public static final String TRACKS = "tracks";
    public static final String RESULT = "result";
    /** Paroles synchronisées du morceau en cours : {"type":"lyrics","key":"…","lines":[[secondes,"texte"],…]} ; lines null = aucune. */
    public static final String LYRICS = "lyrics";

    private BridgeProtocol() {}

    public static String str(JsonObject o, String key) {
        JsonElement e = o.get(key);
        return e == null || e.isJsonNull() ? null : e.getAsString();
    }

    public static double num(JsonObject o, String key, double def) {
        JsonElement e = o.get(key);
        try {
            return e == null || e.isJsonNull() ? def : e.getAsDouble();
        } catch (RuntimeException ex) {
            return def;
        }
    }

    public static boolean bool(JsonObject o, String key) {
        JsonElement e = o.get(key);
        try {
            return e != null && !e.isJsonNull() && e.getAsBoolean();
        } catch (RuntimeException ex) {
            return false;
        }
    }

    public static JsonObject hello(String token) {
        JsonObject o = new JsonObject();
        o.addProperty("type", HELLO);
        o.addProperty("role", "mod");
        o.addProperty("token", token);
        return o;
    }

    public static JsonObject command(int id, String action) {
        JsonObject o = new JsonObject();
        o.addProperty("type", CMD);
        o.addProperty("id", id);
        o.addProperty("action", action);
        return o;
    }
}
