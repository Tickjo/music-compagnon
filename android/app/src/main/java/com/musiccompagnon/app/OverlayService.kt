package com.musiccompagnon.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.provider.Settings
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import com.musiccompagnon.core.Lrc

/** Petite fenêtre flottante par-dessus les autres applications : pochette, titre, parole en cours, contrôles. Déplaçable au doigt. */
class OverlayService : Service() {
    private val main = Handler(Looper.getMainLooper())
    private var wm: WindowManager? = null
    private var root: View? = null
    private var lp: WindowManager.LayoutParams? = null
    private lateinit var cover: ImageView
    private lateinit var title: TextView
    private lateinit var artist: TextView
    private lateinit var lyric: TextView
    private lateinit var playBtn: TextView
    private var shownTitle: String? = null

    private val refresh = object : Runnable {
        override fun run() { render(); main.postDelayed(this, 400) }
    }

    override fun onBind(i: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        startForegroundCompat()
        if (!canDraw(this)) { stopSelf(); return START_NOT_STICKY }
        if (root == null) build()
        return START_STICKY
    }

    override fun onDestroy() {
        main.removeCallbacks(refresh)
        root?.let { runCatching { wm?.removeView(it) } }
        root = null
        super.onDestroy()
    }

    private fun startForegroundCompat() {
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel("overlay", "Overlay flottant", NotificationManager.IMPORTANCE_MIN))
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val n: Notification = NotificationCompat.Builder(this, "overlay")
            .setSmallIcon(android.R.drawable.ic_media_play)
            .setContentTitle("Music Compagnon")
            .setContentText("L'overlay flottant est actif")
            .setContentIntent(open)
            .setOngoing(true)
            .build()
        if (Build.VERSION.SDK_INT >= 34) startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        else startForeground(1, n)
    }

    private fun dp(v: Int) = (v * resources.displayMetrics.density).toInt()

    private fun build() {
        val prefs = Prefs(this)
        wm = getSystemService(WindowManager::class.java)
        val bg = GradientDrawable().apply { setColor(Color.argb(230, 20, 14, 36)); cornerRadius = dp(16).toFloat() }

        cover = ImageView(this).apply { scaleType = ImageView.ScaleType.CENTER_CROP; layoutParams = LinearLayout.LayoutParams(dp(56), dp(56)) }
        title = TextView(this).apply { setTextColor(Color.WHITE); textSize = 14f; maxLines = 1; ellipsize = android.text.TextUtils.TruncateAt.END }
        artist = TextView(this).apply { setTextColor(Color.argb(200, 255, 255, 255)); textSize = 12f; maxLines = 1; ellipsize = android.text.TextUtils.TruncateAt.END }
        val texts = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(10), 0, 0, 0)
            addView(title); addView(artist)
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
        val header = LinearLayout(this).apply { gravity = Gravity.CENTER_VERTICAL; addView(cover); addView(texts) }

        lyric = TextView(this).apply {
            setTextColor(Color.rgb(200, 140, 255)); textSize = 15f; maxLines = 2
            setPadding(0, dp(8), 0, dp(4))
        }
        fun btn(label: String, action: () -> Unit) = TextView(this).apply {
            text = label; textSize = 22f; setTextColor(Color.WHITE); gravity = Gravity.CENTER
            layoutParams = LinearLayout.LayoutParams(0, dp(40), 1f)
            setOnClickListener { action() }
        }
        playBtn = btn("▶") { NowPlaying.playPause() }
        val controls = LinearLayout(this).apply {
            addView(btn("⏮") { NowPlaying.previous() }); addView(playBtn); addView(btn("⏭") { NowPlaying.next() })
        }
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = bg
            setPadding(dp(12), dp(12), dp(12), dp(6))
            addView(header); addView(lyric); addView(controls)
        }

        val params = WindowManager.LayoutParams(
            dp(280), WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
            PixelFormat.TRANSLUCENT,
        ).apply { gravity = Gravity.TOP or Gravity.START; x = prefs.overlayX; y = prefs.overlayY }

        // Glisser la fenêtre depuis son en-tête ou la parole ; les boutons gardent leur clic.
        val drag = object : View.OnTouchListener {
            var sx = 0f; var sy = 0f; var ox = 0; var oy = 0
            override fun onTouch(v: View, e: MotionEvent): Boolean {
                when (e.action) {
                    MotionEvent.ACTION_DOWN -> { sx = e.rawX; sy = e.rawY; ox = params.x; oy = params.y }
                    MotionEvent.ACTION_MOVE -> {
                        params.x = ox + (e.rawX - sx).toInt(); params.y = oy + (e.rawY - sy).toInt()
                        runCatching { wm?.updateViewLayout(box, params) }
                    }
                    MotionEvent.ACTION_UP -> { prefs.overlayX = params.x; prefs.overlayY = params.y }
                }
                return true
            }
        }
        header.setOnTouchListener(drag)
        lyric.setOnTouchListener(drag)

        lp = params
        root = box
        wm?.addView(box, params)
        main.post(refresh)
    }

    private fun render() {
        val t = NowPlaying.track
        val box = root ?: return
        box.visibility = if (t == null) View.GONE else View.VISIBLE
        if (t == null) return
        if (shownTitle != t.title + t.artist) {
            shownTitle = t.title + t.artist
            title.text = t.title
            artist.text = t.artist ?: com.musiccompagnon.core.Providers.label(t.provider)
        }
        cover.setImageBitmap(NowPlaying.cover)
        playBtn.text = if (t.playing) "⏸" else "▶"
        val lines = NowPlaying.lyrics
        val i = Lrc.indexAt(lines, NowPlaying.positionMs())
        val line = if (lines.isEmpty()) NowPlaying.lyricsStatus else if (i >= 0) lines[i].text.ifBlank { "♪" } else "♪"
        if (lyric.text.toString() != line) {
            // changement de ligne : petit fondu
            lyric.alpha = 0f
            lyric.text = line
            lyric.animate().alpha(1f).setDuration(250).start()
        }
        lyric.visibility = if (lyric.text.isNullOrBlank()) View.GONE else View.VISIBLE
    }

    companion object {
        fun canDraw(c: Context) = Settings.canDrawOverlays(c)
        fun start(c: Context) { if (canDraw(c)) ContextCompat.startForegroundService(c, Intent(c, OverlayService::class.java)) }
        fun stop(c: Context) { c.stopService(Intent(c, OverlayService::class.java)) }
    }
}
