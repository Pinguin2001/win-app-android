package dev.burrow.desktop

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import dev.burrow.jni.BurrowDisplay
import dev.burrow.runtime.BurrowRuntime
import dev.burrow.runtime.LogSource
import kotlin.math.roundToInt

/**
 * M2 display: a full-screen `SurfaceView` presented by the host compositor (SPEC §6.6), with
 * one Wayland client from the installed image running against it. The compositor follows the
 * surface: created → attach, changed → resize (rotation, freeform, DeX), destroyed → detach
 * (no frames while hidden). Back finishes the activity, which stops the client and the
 * compositor.
 */
class DisplayActivity : ComponentActivity(), SurfaceHolder.Callback {
    private lateinit var runtime: BurrowRuntime
    private var handle = 0L
    private var attached = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        runtime = BurrowRuntime.get(this)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        WindowCompat.getInsetsController(window, window.decorView).apply {
            hide(WindowInsetsCompat.Type.systemBars())
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        }
        setContentView(SurfaceView(this).also { it.holder.addCallback(this) })
    }

    /** `densityDpi / 160`, rounded to the 1/120 steps of `wp_fractional_scale_v1` (§6.6 Scale). */
    private fun scale(): Float = (resources.displayMetrics.densityDpi / 160f * 120f).roundToInt() / 120f

    override fun surfaceCreated(holder: SurfaceHolder) {}

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        val scale = scale()
        if (handle == 0L) {
            val refresh = display?.refreshRate ?: 60f
            handle = runCatching { BurrowDisplay.start(runtime.waylandSocket.path, width, height, scale, refresh) }
                .onFailure { runtime.logs.append(LogSource.HOST, "compositor failed to start: $it") }
                .getOrElse { finish(); return }
            runtime.logs.append(LogSource.HOST, "compositor: ${width}x$height at scale $scale, ${refresh.roundToInt()} Hz")
            val command = intent.getStringArrayExtra(EXTRA_COMMAND)?.toList() ?: listOf("weston-simple-shm")
            if (!runtime.runWaylandClient(command)) {
                runtime.logs.append(LogSource.HOST, "another job is running; start ${command.first()} after it")
            }
        } else {
            BurrowDisplay.resize(handle, width, height, scale)
        }
        if (!attached) {
            attached = BurrowDisplay.attach(handle, holder.surface)
            if (!attached) runtime.logs.append(LogSource.HOST, "compositor could not attach to the surface")
        }
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        if (handle != 0L && attached) BurrowDisplay.detach(handle)
        attached = false
    }

    override fun onDestroy() {
        if (isFinishing && handle != 0L) {
            runtime.stop()
            BurrowDisplay.stop(handle)
            handle = 0L
        }
        super.onDestroy()
    }

    companion object {
        private const val EXTRA_COMMAND = "command"

        fun start(context: Context, vararg command: String) {
            context.startActivity(Intent(context, DisplayActivity::class.java).putExtra(EXTRA_COMMAND, arrayOf(*command)))
        }
    }
}
