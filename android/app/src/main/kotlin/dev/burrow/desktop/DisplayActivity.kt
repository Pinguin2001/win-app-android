package dev.burrow.desktop

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.hardware.input.InputManager
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.MessageQueue
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.system.Os
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.PointerIcon
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.ViewConfiguration
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.core.graphics.createBitmap
import androidx.core.graphics.scale
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import dev.burrow.desktop.input.CursorIcons
import dev.burrow.desktop.input.DirectTouch
import dev.burrow.desktop.input.Finger
import dev.burrow.desktop.input.KeyFilter
import dev.burrow.desktop.input.KeyRoute
import dev.burrow.desktop.input.KeyboardLayouts
import dev.burrow.desktop.input.MouseInput
import dev.burrow.desktop.input.MouseSample
import dev.burrow.desktop.input.TabletTouch
import dev.burrow.desktop.input.TouchMode
import dev.burrow.desktop.input.TouchProcessor
import dev.burrow.desktop.input.TouchSample
import dev.burrow.desktop.input.TouchpadTouch
import dev.burrow.desktop.input.XkbData
import dev.burrow.desktop.input.XkbLayout
import dev.burrow.jni.BurrowDisplay
import dev.burrow.jni.CursorFrame
import dev.burrow.jni.CursorWire
import dev.burrow.jni.InputRing
import dev.burrow.runtime.BurrowRuntime
import dev.burrow.runtime.SessionService
import dev.burrow.runtime.Shell
import dev.burrow.runtime.LogSource
import dev.burrow.runtime.PhantomLimit
import java.io.File
import kotlin.math.roundToInt

/**
 * The display: a full-screen `SurfaceView` presented by the host compositor (SPEC §6.6). The
 * compositor follows the surface: created → attach, changed → resize (rotation, freeform,
 * DeX), destroyed → detach (no frames while hidden).
 *
 * For the Plasma session (M3) the compositor belongs to [DesktopHost] and outlives this
 * activity (SPEC §6.13): Back or Home leave the session running, hidden; after a while it is
 * frozen; opening the desktop again reattaches and thaws it. Stop (Home or the notification)
 * logs out, and the activity closes when the session ends. For a single test client (M2)
 * Back stops the client and the compositor.
 *
 * Input (SPEC §6.8): hardware keys by scan code with the keyboard's layout detected from its
 * character map; mouse and physical touchpad with the system pointer showing the client's
 * cursor (`PointerIcon`); the touchscreen in the chosen [TouchMode]. Everything goes into the
 * shared [InputRing]; the compositor thread is woken once per Android input batch.
 */
class DisplayActivity : ComponentActivity(), SurfaceHolder.Callback {
    private lateinit var runtime: BurrowRuntime
    private lateinit var view: SurfaceView
    private var handle = 0L
    private var attached = false

    private lateinit var ring: InputRing
    private val handler = Handler(Looper.getMainLooper())
    private val deadline = Runnable { onTouchDeadline() }
    private lateinit var touchMode: TouchMode
    /** Set for the Plasma session (M3); null runs a single test client (M2). */
    private var shell: Shell? = null
    private var touch: TouchProcessor? = null
    private val mouse = MouseInput(1f)

    private var keyboardLayout: XkbLayout? = null
    private val layouts = HashMap<Int, XkbLayout>()
    private val inputManager by lazy { getSystemService(InputManager::class.java) }
    private val devices = object : InputManager.InputDeviceListener {
        override fun onInputDeviceAdded(deviceId: Int) {}
        override fun onInputDeviceRemoved(deviceId: Int) { layouts.remove(deviceId) }
        // A layout change in Settings changes the device: detect again at its next key.
        override fun onInputDeviceChanged(deviceId: Int) { layouts.remove(deviceId) }
    }

    private val cursorBuffer by lazy { CursorWire.allocate() }
    private var cursorFd: ParcelFileDescriptor? = null
    private val icons = object : LinkedHashMap<Int, PointerIcon>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<Int, PointerIcon>) = size > 32
    }

    // Touches go raw to the Linux desktop (no Android click to perform), hence no performClick.
    @SuppressLint("ClickableViewAccessibility")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        runtime = BurrowRuntime.get(this)
        touchMode = intent.getStringExtra(EXTRA_TOUCH_MODE)?.let { runCatching { TouchMode.valueOf(it) }.getOrNull() }
            ?: defaultTouchMode(this)
        shell = intent.getStringExtra(EXTRA_SHELL)?.let { k -> Shell.entries.firstOrNull { it.key == k } }
        // A running desktop is reattached, whatever was asked for (the notification's Open).
        if (DesktopHost.handle != 0L && (shell != null || intent.action == ACTION_OPEN_DESKTOP)) shell = DesktopHost.shell
        if (shell == null && intent.action == ACTION_OPEN_DESKTOP) {
            finish()   // the session ended meanwhile
            return
        }
        if (shell != null && DesktopHost.handle == 0L) {
            runtime.refreshPhantomLimit()
            if (runtime.phantomLimit.value == PhantomLimit.ON) {
                // ADR-0013: Home shows the fix-it card; nothing starts.
                runtime.logs.append(LogSource.RUNTIME, "desktop: not started: Android's phantom-process limit is on (${PhantomLimit.ADB_COMMAND})")
                finish()
                return
            }
        }
        ring = if (shell != null) DesktopHost.ring else InputRing()
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        WindowCompat.setDecorFitsSystemWindows(window, false)
        WindowCompat.getInsetsController(window, window.decorView).apply {
            hide(WindowInsetsCompat.Type.systemBars())
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        }
        view = SurfaceView(this).also {
            it.holder.addCallback(this)
            it.setOnTouchListener { _, e -> onTouch(e) }
            it.setOnGenericMotionListener { _, e -> onGenericMotion(e) }
            it.setOnHoverListener { _, e -> onGenericMotion(e) }
        }
        setContentView(view)
        inputManager.registerInputDeviceListener(devices, handler)
    }

    /** `densityDpi / 160`, rounded to the 1/120 steps of `wp_fractional_scale_v1` (§6.6 Scale). */
    private fun scale(): Float = (resources.displayMetrics.densityDpi / 160f * 120f).roundToInt() / 120f

    override fun surfaceCreated(holder: SurfaceHolder) {}

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        val scale = scale()
        mouse.scale = scale
        if (handle == 0L) {
            if (shell != null && DesktopHost.handle != 0L) {
                handle = DesktopHost.handle
                BurrowDisplay.resize(handle, width, height, scale)
                runtime.logs.append(LogSource.HOST, "desktop: reattached at ${width}x$height, scale $scale")
                setUpInput(width, height)
                closeWhenTheSessionEnds()
            } else if (!start(width, height, scale)) {
                finish()
                return
            }
        } else {
            BurrowDisplay.resize(handle, width, height, scale)
            (touch as? TouchpadTouch)?.let { it.width = width.toFloat(); it.height = height.toFloat() }
        }
        if (!attached) {
            attached = BurrowDisplay.attach(handle, holder.surface)
            if (!attached) runtime.logs.append(LogSource.HOST, "compositor could not attach to the surface")
        }
    }

    private fun start(width: Int, height: Int, scale: Float): Boolean {
        // XKB data for the compositor's keyboard (read when the keymap is compiled).
        runCatching {
            val dir = XkbData({ assets.list(it) }, { assets.open(it) }).install(File(filesDir, "xkb"))
            Os.setenv("XKB_CONFIG_ROOT", dir.path, true)
        }.onFailure { runtime.logs.append(LogSource.HOST, "XKB data not installed, no keyboard: $it") }

        val refresh = display?.refreshRate ?: 60f
        val repeatDelay = ViewConfiguration.getKeyRepeatTimeout()
        val repeatRate = 1000 / ViewConfiguration.getKeyRepeatDelay().coerceAtLeast(1)
        handle = runCatching {
            val socket = if (shell != null) runtime.paths.desktopSocket.also { it.parentFile?.mkdirs() } else runtime.waylandSocket
            BurrowDisplay.start(socket.path, width, height, scale, refresh, repeatDelay, repeatRate, ring.buffer)
        }.onFailure { runtime.logs.append(LogSource.HOST, "compositor failed to start: $it") }.getOrElse { return false }
        runtime.logs.append(LogSource.HOST, "compositor: ${width}x$height at scale $scale, ${refresh.roundToInt()} Hz; touch: ${touchMode.label}")
        shell?.let {
            DesktopHost.adopt(runtime, handle, it)
            closeWhenTheSessionEnds()
        }
        setUpInput(width, height)

        shell?.let {
            // The session runs in the foreground service so it outlives this window.
            // Plasma's KWin applies its own keymap to the keys: it gets the layout of the
            // attached keyboard (none attached: Plasma keeps its own setting).
            SessionService.start(
                this, SessionService.ACTION_DESKTOP, shell = it, diagnose = intent.getBooleanExtra(EXTRA_DIAGNOSE, false),
                xkbLayout = keyboardLayout?.layout, xkbVariant = keyboardLayout?.variant,
            )
            return true
        }
        val command = intent.getStringArrayExtra(EXTRA_COMMAND)?.toList() ?: listOf("weston-simple-shm")
        if (!runtime.runWaylandClient(command)) {
            runtime.logs.append(LogSource.HOST, "another job is running; start ${command.first()} after it")
        }
        return true
    }

    /** The desktop's compositor stops when its session ends: then this window closes. */
    private fun closeWhenTheSessionEnds() {
        lifecycleScope.launch {
            DesktopHost.running.first { !it }
            handle = 0L
            attached = false
            finish()
        }
    }

    /** Touch processing, the cursor and the keyboard layout for compositor [handle]. */
    private fun setUpInput(width: Int, height: Int) {
        val slop = ViewConfiguration.get(this).scaledTouchSlop.toFloat()
        touch = when (touchMode) {
            TouchMode.DIRECT -> DirectTouch()
            TouchMode.TABLET -> TabletTouch(slop, ViewConfiguration.getLongPressTimeout().toLong())
            TouchMode.TOUCHPAD -> TouchpadTouch(slop, width.toFloat(), height.toFloat()).also {
                it.show(ring, SystemClock.uptimeMillis())
                flushInput()
            }
        }
        watchCursor()
        // The keyboard already attached, if any; others are detected at their first key.
        InputDevice.getDeviceIds().map { InputDevice.getDevice(it) }
            .firstOrNull { it != null && !it.isVirtual && it.keyboardType == InputDevice.KEYBOARD_TYPE_ALPHABETIC }
            ?.let { useLayoutOf(it.id) }
    }

    // ---- input

    private fun flushInput() {
        if (ring.flush() && handle != 0L) BurrowDisplay.inputReady(handle)
    }

    private fun onTouch(e: MotionEvent): Boolean {
        if (e.isFromSource(InputDevice.SOURCE_MOUSE)) mouseEvent(e) else touchEvent(e)
        flushInput()
        return true
    }

    private fun onGenericMotion(e: MotionEvent): Boolean {
        if (!e.isFromSource(InputDevice.SOURCE_MOUSE)) return false
        mouseEvent(e)
        flushInput()
        return true
    }

    private fun mouseEvent(e: MotionEvent) {
        val action = e.actionMasked
        for (h in 0 until e.historySize) {
            mouse.onEvent(MouseSample(action, e.buttonState, e.getHistoricalX(h), e.getHistoricalY(h), e.getHistoricalEventTime(h),
                classification = e.classification), ring)
        }
        mouse.onEvent(MouseSample(action, e.buttonState, e.x, e.y, e.eventTime,
            e.getAxisValue(MotionEvent.AXIS_VSCROLL), e.getAxisValue(MotionEvent.AXIS_HSCROLL), e.classification), ring)
        if (e.classification == MotionEvent.CLASSIFICATION_NONE) (touch as? TouchpadTouch)?.warp(e.x, e.y)
    }

    private fun touchEvent(e: MotionEvent) {
        val p = touch ?: return
        if (e.actionMasked == MotionEvent.ACTION_MOVE) {
            for (h in 0 until e.historySize) {
                val fingers = List(e.pointerCount) { Finger(e.getPointerId(it), e.getHistoricalX(it, h), e.getHistoricalY(it, h)) }
                p.onTouch(TouchSample(MotionEvent.ACTION_MOVE, 0, fingers, e.getHistoricalEventTime(h)), ring)
            }
        }
        val fingers = List(e.pointerCount) { Finger(e.getPointerId(it), e.getX(it), e.getY(it)) }
        p.onTouch(TouchSample(e.actionMasked, e.actionIndex, fingers, e.eventTime), ring)
        handler.removeCallbacks(deadline)
        p.deadline?.let { handler.postAtTime(deadline, it) }
    }

    private fun onTouchDeadline() {
        val p = touch ?: return
        p.onDeadline(SystemClock.uptimeMillis(), ring)
        flushInput()
        p.deadline?.let { handler.postAtTime(deadline, it) }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent) = onKey(event) || super.onKeyDown(keyCode, event)
    override fun onKeyUp(keyCode: Int, event: KeyEvent) = onKey(event) || super.onKeyUp(keyCode, event)

    /** Hardware keys (the views do not take keys, so every key ends up here). False: Android's. */
    private fun onKey(event: KeyEvent): Boolean {
        val route = KeyFilter.route(event.scanCode, event.keyCode, event.action, event.repeatCount, event.device?.isVirtual ?: true)
        return when (route) {
            KeyRoute.System -> false
            KeyRoute.Swallow -> true
            is KeyRoute.Send -> {
                if (route.pressed) useLayoutOf(event.deviceId)
                ring.key(route.evdev, route.pressed, event.eventTime.toInt())
                flushInput()
                true
            }
        }
    }

    /** Switches the compositor to the layout of keyboard [deviceId] if it differs. */
    private fun useLayoutOf(deviceId: Int) {
        if (handle == 0L) return
        val layout = layouts.getOrPut(deviceId) {
            val kcm = InputDevice.getDevice(deviceId)?.keyCharacterMap
            if (kcm == null) XkbLayout("us") else KeyboardLayouts.detect { code, meta -> kcm.get(code, meta) }
        }
        if (layout == keyboardLayout) return
        // Keys already queued keep the old layout: hand them over first.
        flushInput()
        if (BurrowDisplay.setKeyboardLayout(handle, layout.layout, layout.variant)) {
            keyboardLayout = layout
            runtime.logs.append(LogSource.HOST, "keyboard layout: ${layout.layout}${if (layout.variant.isEmpty()) "" else "(${layout.variant})"}")
        } else {
            runtime.logs.append(LogSource.HOST, "keyboard layout ${layout.layout} could not be loaded")
        }
    }

    // ---- cursor (SPEC §6.8: the system pointer shows the client's cursor)

    private fun watchCursor() {
        val fd = BurrowDisplay.cursorEventFd(handle)
        if (fd < 0) return
        val pfd = ParcelFileDescriptor.adoptFd(fd)
        cursorFd = pfd
        Looper.getMainLooper().queue.addOnFileDescriptorEventListener(pfd.fileDescriptor, MessageQueue.OnFileDescriptorEventListener.EVENT_INPUT) { f, _ ->
            runCatching { Os.read(f, ByteArray(8), 0, 8) }
            updateCursor()
            MessageQueue.OnFileDescriptorEventListener.EVENT_INPUT
        }
    }

    private fun updateCursor() {
        if (handle == 0L) return
        val frame = CursorWire.decode(BurrowDisplay.takeCursor(handle, cursorBuffer), cursorBuffer) ?: return
        view.pointerIcon = when (frame) {
            CursorFrame.Hidden -> PointerIcon.getSystemIcon(this, PointerIcon.TYPE_NULL)
            is CursorFrame.Named -> PointerIcon.getSystemIcon(this, CursorIcons.typeFor(frame.name))
            is CursorFrame.Image -> {
                val key = 31 * (31 * frame.pixels.hashCode() + frame.sizeW) + frame.hotX * 7 + frame.hotY
                icons.getOrPut(key) {
                    val bitmap = createBitmap(frame.width, frame.height)
                    bitmap.copyPixelsFromBuffer(frame.pixels)
                    val shown = if (frame.sizeW == frame.width && frame.sizeH == frame.height) bitmap
                        else bitmap.scale(frame.sizeW, frame.sizeH)
                    PointerIcon.create(shown, frame.hotX.toFloat(), frame.hotY.toFloat())
                }
            }
        }
    }

    override fun onStart() {
        super.onStart()
        if (shell != null) runtime.desktopVisible(true)
    }

    override fun onStop() {
        if (shell != null) runtime.desktopVisible(false)
        super.onStop()
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        if (handle != 0L && attached) BurrowDisplay.detach(handle)
        attached = false
    }

    override fun onDestroy() {
        handler.removeCallbacks(deadline)
        inputManager.unregisterInputDeviceListener(devices)
        cursorFd?.let {
            Looper.getMainLooper().queue.removeOnFileDescriptorEventListener(it.fileDescriptor)
            it.close()
        }
        cursorFd = null
        // The desktop's compositor belongs to DesktopHost and keeps running (SPEC §6.13).
        if (isFinishing && handle != 0L && shell == null) {
            val h = handle
            handle = 0L
            runtime.stop()
            BurrowDisplay.stop(h)
        }
        super.onDestroy()
    }

    companion object {
        private const val EXTRA_COMMAND = "command"
        private const val EXTRA_TOUCH_MODE = "touchMode"
        private const val EXTRA_SHELL = "shell"
        private const val EXTRA_DIAGNOSE = "diagnose"
        /** Reattach to the running desktop (the session notification's Open). */
        const val ACTION_OPEN_DESKTOP = SessionService.ACTION_OPEN_DESKTOP

        /** Brings the running desktop back (Home's Open desktop). */
        fun openDesktop(context: Context) {
            context.startActivity(
                Intent(context, DisplayActivity::class.java).setAction(ACTION_OPEN_DESKTOP)
                    .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            )
        }

        /** SPEC §6.8 defaults for the Desktop shell: Tablet on tablets, Touchpad on phones. */
        fun defaultTouchMode(context: Context): TouchMode =
            if (context.resources.configuration.smallestScreenWidthDp >= 600) TouchMode.TABLET else TouchMode.TOUCHPAD

        /** The Plasma session (M3) in [shell]. */
        fun startDesktop(context: Context, touchMode: TouchMode, shell: Shell, diagnose: Boolean = false) {
            context.startActivity(
                Intent(context, DisplayActivity::class.java)
                    .putExtra(EXTRA_SHELL, shell.key)
                    .putExtra(EXTRA_DIAGNOSE, diagnose)
                    .putExtra(EXTRA_TOUCH_MODE, touchMode.name),
            )
        }

        fun start(context: Context, touchMode: TouchMode, vararg command: String) {
            context.startActivity(
                Intent(context, DisplayActivity::class.java)
                    .putExtra(EXTRA_COMMAND, arrayOf(*command))
                    .putExtra(EXTRA_TOUCH_MODE, touchMode.name),
            )
        }
    }
}
