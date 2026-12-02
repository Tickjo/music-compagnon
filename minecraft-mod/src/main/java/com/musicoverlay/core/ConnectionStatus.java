package com.musicoverlay.core;

/** État de la chaîne Deezer / Spotify Web (Brave) ⇄ bridge ⇄ mod, du point de vue du mod. */
public enum ConnectionStatus {
    DISABLED, NO_TOKEN, BAD_TOKEN, BRIDGE_OFFLINE, CONNECTING, NO_EXTENSION, NO_DEEZER, NO_SPOTIFY, NO_YOUTUBE, NO_TWITCH, CONNECTED;

    public String translationKey() {
        return "musicoverlay.status." + switch (this) {
            case CONNECTED -> "connected";
            case DISABLED -> "disabled";
            case NO_TOKEN -> "no_token";
            case BAD_TOKEN -> "bad_token";
            case BRIDGE_OFFLINE -> "bridge_offline";
            case CONNECTING -> "connecting";
            case NO_EXTENSION -> "no_extension";
            case NO_DEEZER -> "no_deezer";
            case NO_SPOTIFY -> "no_spotify";
            case NO_YOUTUBE -> "no_youtube";
            case NO_TWITCH -> "no_twitch";
        };
    }

    public boolean isOk() {
        return this == CONNECTED;
    }
}
