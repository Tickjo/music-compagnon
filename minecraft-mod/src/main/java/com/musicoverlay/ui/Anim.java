package com.musicoverlay.ui;

/** Valeur animée (0..1 par défaut) qui se rapproche de sa cible de façon exponentielle, indépendante du FPS. */
public final class Anim {
    public float v;
    private long last = System.nanoTime();

    public Anim() {}

    public Anim(float initial) { this.v = initial; }

    /** @param speed vitesse (≈ 8 = ~0,15 s pour atteindre la cible) ; instant=true saute directement à la cible */
    public float update(float target, float speed, boolean instant) {
        long now = System.nanoTime();
        float dt = Math.min(0.1f, (now - last) / 1_000_000_000f);
        last = now;
        if (instant) v = target;
        else v += (target - v) * Math.min(1f, dt * speed);
        if (Math.abs(target - v) < 0.002f) v = target;
        return v;
    }
}
