package com.musicoverlay.cover;

import com.mojang.blaze3d.platform.NativeImage;
import com.musicoverlay.MusicOverlayClient;
import com.musicoverlay.ui.Icon;
import com.musicoverlay.ui.Ui;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.client.renderer.texture.DynamicTexture;
import net.minecraft.resources.Identifier;

import javax.imageio.ImageIO;
import java.awt.RenderingHints;
import java.awt.image.BufferedImage;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Cache de pochettes : téléchargement et décodage hors du thread de rendu, une seule texture par URL,
 * éviction LRU (les textures évincées sont libérées). Seuls les hôtes Deezer (https) sont acceptés.
 * Toutes les méthodes publiques s'utilisent depuis le thread de rendu.
 */
public final class CoverCache {
    private static final CoverCache INSTANCE = new CoverCache();
    public static CoverCache get() { return INSTANCE; }

    /** Côté (px) de la texture stockée : assez net pour l'overlay comme pour le menu. */
    public static final int TEX = 128;
    private static final int MAX_ENTRIES = 48;
    private static final int MAX_BYTES = 2_000_000;
    private static final long RETRY_MS = 30_000;

    private enum St { LOADING, READY, FAILED }

    private static final class Entry {
        St st = St.LOADING;
        Identifier id;
        long ts = System.currentTimeMillis();
    }

    private final Map<String, Entry> map = new LinkedHashMap<>(64, 0.75f, true);
    private final HttpClient http = HttpClient.newBuilder().connectTimeout(Duration.ofSeconds(5)).followRedirects(HttpClient.Redirect.NEVER).build();
    private final ExecutorService pool = Executors.newFixedThreadPool(2, r -> {
        Thread t = new Thread(r, "MusicOverlay-cover");
        t.setDaemon(true);
        return t;
    });
    private int counter;

    private CoverCache() {
        System.setProperty("java.awt.headless", "true"); // ImageIO seul, sans toolkit AWT (évite les conflits GLFW sur macOS)
    }

    /** Identifiant de texture prêt à dessiner, ou null (en chargement, échec, URL absente). */
    public Identifier get(String url) {
        if (url == null || url.isBlank()) return null;
        Entry e = map.get(url);
        if (e == null || (e.st == St.FAILED && System.currentTimeMillis() - e.ts > RETRY_MS)) {
            e = new Entry();
            map.put(url, e);
            load(url, e);
            evict();
        }
        return e.st == St.READY ? e.id : null;
    }

    public boolean isLoading(String url) {
        Entry e = url == null ? null : map.get(url);
        return e != null && e.st == St.LOADING;
    }

    private void evict() {
        Minecraft mc = Minecraft.getInstance();
        Iterator<Map.Entry<String, Entry>> it = map.entrySet().iterator();
        while (map.size() > MAX_ENTRIES && it.hasNext()) {
            Entry old = it.next().getValue();
            it.remove();
            if (old.id != null) mc.getTextureManager().release(old.id);
        }
    }

    private void load(String url, Entry entry) {
        pool.execute(() -> {
            byte[] png = null;
            try {
                png = download(url);
            } catch (Exception ex) {
                MusicOverlayClient.LOGGER.debug("Pochette indisponible ({}) : {}", url, ex.toString());
            }
            final byte[] data = png;
            Minecraft.getInstance().execute(() -> {
                if (map.get(url) != entry) return; // évincée entre-temps
                if (data == null) { entry.st = St.FAILED; entry.ts = System.currentTimeMillis(); return; }
                try {
                    NativeImage img = NativeImage.read(new ByteArrayInputStream(data));
                    DynamicTexture tex = new DynamicTexture(() -> "musicoverlay_cover", img);
                    Identifier id = Identifier.fromNamespaceAndPath("musicoverlay", "cover/" + (counter++));
                    Minecraft.getInstance().getTextureManager().register(id, tex);
                    entry.id = id;
                    entry.st = St.READY;
                } catch (Exception ex) {
                    MusicOverlayClient.LOGGER.debug("Pochette illisible ({}) : {}", url, ex.toString());
                    entry.st = St.FAILED;
                    entry.ts = System.currentTimeMillis();
                }
            });
        });
    }

    private byte[] download(String url) throws Exception {
        URI uri = URI.create(url);
        String host = uri.getHost();
        boolean allowed = "https".equalsIgnoreCase(uri.getScheme()) && host != null
                && (host.equals("dzcdn.net") || host.endsWith(".dzcdn.net") || host.equals("deezer.com") || host.endsWith(".deezer.com")
                    || host.equals("scdn.co") || host.endsWith(".scdn.co") || host.equals("spotifycdn.com") || host.endsWith(".spotifycdn.com")
                    || host.equals("ytimg.com") || host.endsWith(".ytimg.com") || host.equals("ggpht.com") || host.endsWith(".ggpht.com")
                    || host.equals("googleusercontent.com") || host.endsWith(".googleusercontent.com") || host.equals("jtvnw.net") || host.endsWith(".jtvnw.net"));
        if (!allowed) throw new IllegalArgumentException("hôte non autorisé : " + host);

        HttpRequest req = HttpRequest.newBuilder(uri).timeout(Duration.ofSeconds(8)).GET().build();
        HttpResponse<InputStream> res = http.send(req, HttpResponse.BodyHandlers.ofInputStream());
        if (res.statusCode() != 200) throw new IllegalStateException("HTTP " + res.statusCode());
        byte[] raw;
        try (InputStream in = res.body()) {
            raw = in.readNBytes(MAX_BYTES + 1);
        }
        if (raw.length > MAX_BYTES) throw new IllegalStateException("image trop grande");

        // Décodage (JPEG ou PNG) puis recadrage carré et réduction → PNG, que NativeImage sait lire.
        BufferedImage src = ImageIO.read(new ByteArrayInputStream(raw));
        if (src == null) throw new IllegalStateException("format d'image non pris en charge");
        int side = Math.min(src.getWidth(), src.getHeight());
        BufferedImage crop = src.getSubimage((src.getWidth() - side) / 2, (src.getHeight() - side) / 2, side, side);
        BufferedImage out = new BufferedImage(TEX, TEX, BufferedImage.TYPE_INT_ARGB);
        var g = out.createGraphics();
        g.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BICUBIC);
        g.setRenderingHint(RenderingHints.KEY_RENDERING, RenderingHints.VALUE_RENDER_QUALITY);
        g.drawImage(crop, 0, 0, TEX, TEX, null); // synchrone (BufferedImage), contrairement à getScaledInstance
        g.dispose();
        ByteArrayOutputStream bos = new ByteArrayOutputStream();
        ImageIO.write(out, "png", bos);
        return bos.toByteArray();
    }

    // ── Dessin ──────────────────────────────────────────────────────────────

    /** Dessine la pochette (ou un visuel de remplacement) dans un carré de côté {@code size}. */
    public void draw(GuiGraphics g, String url, int x, int y, int size, float alpha) {
        Identifier id = get(url);
        if (id == null) {
            Ui.rrect(g, x, y, size, size, Math.max(2, size / 12), Ui.a(Ui.PANEL_HI, alpha));
            if (isLoading(url)) Ui.spinner(g, x + size / 2, y + size / 2, Ui.a(Ui.MUTED, alpha));
            else Icon.NOTE.draw(g, x + size / 2, y + size / 2, Math.max(8, size / 3), Ui.a(Ui.MUTED, alpha));
            return;
        }
        g.pose().pushMatrix();
        g.pose().translate(x, y);
        g.pose().scale(size / (float) TEX, size / (float) TEX);
        g.blit(RenderPipelines.GUI_TEXTURED, id, 0, 0, 0, 0, TEX, TEX, TEX, TEX);
        g.pose().popMatrix();
        if (alpha < 0.99f) g.fill(x, y, x + size, y + size, Ui.a(Ui.BG, 1f - alpha)); // fondu : voile sombre
    }
}
