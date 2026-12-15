package dev.burrow.spikes

import android.annotation.SuppressLint
import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.res.Configuration
import android.graphics.Color
import android.os.Bundle
import android.view.Gravity
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject

/**
 * SPIKE-9 / SPIKE-11 input & DeX lab. Logs every key, mouse, touch, stylus and captured-pointer
 * event plus configuration changes, so we learn on the Tab S9 (tablet mode and DeX) and the
 * Pixel 9 (desktop windowing) what reaches an app: Meta, Alt+Tab, right-click (or a BACK key),
 * pointer capture, resize/DeX toggles, and whether the activity gets recreated.
 * A plain View is used on purpose: the lab needs raw View/Activity input hooks.
 */
class InputLabActivity : Activity() {
    private lateinit var logView: TextView
    private lateinit var surface: View

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        createCount++
        add("lifecycle", JSONObject().put("event", "onCreate").put("createCount", createCount)
            .put("recreated", savedInstanceState != null).put("config", describe(resources.configuration)))

        val root = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setBackgroundColor(Color.BLACK) }
        val buttons = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL }
        fun button(label: String, action: () -> Unit) = buttons.addView(Button(this).apply { text = label; setOnClickListener { action() } })
        surface = object : View(this) {
            override fun onCapturedPointerEvent(event: MotionEvent): Boolean { logMotion("captured", event); return true }
            override fun onPointerCaptureChange(hasCapture: Boolean) { super.onPointerCaptureChange(hasCapture); add("pointerCapture", JSONObject().put("hasCapture", hasCapture)) }
        }.apply {
            setBackgroundColor(Color.rgb(20, 30, 50))
            isFocusable = true
            isFocusableInTouchMode = true
            contentDescription = "Input surface: click, type, scroll here"
        }
        button("Capture pointer") { surface.requestFocus(); surface.requestPointerCapture() }
        button("Release") { surface.releasePointerCapture() }
        button("Clear") { events.clear(); render() }
        button("Copy log") {
            (getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager)
                .setPrimaryClip(ClipData.newPlainText("burrow input lab", exportLog().toString(1)))
        }
        logView = TextView(this).apply { setTextColor(Color.WHITE); textSize = 11f; typeface = android.graphics.Typeface.MONOSPACE }
        root.addView(buttons)
        root.addView(surface, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        root.addView(ScrollView(this).apply { addView(logView) }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        val hint = TextView(this).apply {
            text = "Try: Meta, Alt+Tab, Alt+F4, Ctrl+Alt+T, PrintScreen, F11, right/middle/back/forward mouse buttons, wheel, " +
                "touchpad swipes, S Pen, pointer capture, resize the window, toggle DeX."
            setTextColor(Color.LTGRAY); gravity = Gravity.CENTER
        }
        root.addView(hint)
        setContentView(root)
        surface.requestFocus()
        render()
    }

    // ---- keys: dispatchKeyEvent sees everything the window gets, including BACK and shortcuts.
    // The lab records how DeX delivers BACK (mouse right-click) on purpose; it is not app navigation.
    @SuppressLint("GestureBackNavigation")
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val src = event.source
        add("key", JSONObject()
            .put("action", if (event.action == KeyEvent.ACTION_DOWN) "down" else if (event.action == KeyEvent.ACTION_UP) "up" else event.action)
            .put("keyCode", KeyEvent.keyCodeToString(event.keyCode)).put("scanCode", event.scanCode)
            .put("meta", Integer.toHexString(event.metaState)).put("repeat", event.repeatCount)
            .put("source", sourceName(src)).put("device", event.device?.name ?: JSONObject.NULL)
            .put("flags", Integer.toHexString(event.flags)))
        // Consume BACK that comes from a mouse (DeX right-click-as-back) so we can see if it still navigates.
        if (event.keyCode == KeyEvent.KEYCODE_BACK && (src and InputDevice.SOURCE_MOUSE) == InputDevice.SOURCE_MOUSE) return true
        if (event.keyCode == KeyEvent.KEYCODE_BACK) return super.dispatchKeyEvent(event)
        return true // consume everything else so the system doesn't act on it
    }

    override fun dispatchKeyShortcutEvent(event: KeyEvent): Boolean {
        add("keyShortcut", JSONObject().put("keyCode", KeyEvent.keyCodeToString(event.keyCode)).put("meta", Integer.toHexString(event.metaState)))
        return true
    }

    // ---- pointer events
    override fun dispatchGenericMotionEvent(ev: MotionEvent): Boolean {
        if (ev.actionMasked != MotionEvent.ACTION_HOVER_MOVE || ev.eventTime - lastHover > 500) {
            if (ev.actionMasked == MotionEvent.ACTION_HOVER_MOVE) lastHover = ev.eventTime
            logMotion("generic", ev)
        }
        return true
    }

    override fun dispatchTouchEvent(ev: MotionEvent): Boolean {
        if (ev.actionMasked != MotionEvent.ACTION_MOVE || ev.eventTime - lastMove > 250) {
            if (ev.actionMasked == MotionEvent.ACTION_MOVE) lastMove = ev.eventTime
            logMotion("touch", ev)
        }
        return super.dispatchTouchEvent(ev) || true
    }

    private fun logMotion(kind: String, ev: MotionEvent) {
        add(kind, JSONObject()
            .put("action", MotionEvent.actionToString(ev.action)).put("source", sourceName(ev.source))
            .put("tool", toolName(ev.getToolType(0))).put("buttons", Integer.toHexString(ev.buttonState))
            .put("actionButton", ev.actionButton).put("pointers", ev.pointerCount)
            .put("x", ev.x.toInt()).put("y", ev.y.toInt())
            .put("relX", ev.getAxisValue(MotionEvent.AXIS_RELATIVE_X)).put("relY", ev.getAxisValue(MotionEvent.AXIS_RELATIVE_Y))
            .put("vscroll", ev.getAxisValue(MotionEvent.AXIS_VSCROLL)).put("hscroll", ev.getAxisValue(MotionEvent.AXIS_HSCROLL))
            .put("pressure", ev.pressure).put("classification", ev.classification))
    }

    // ---- window / DeX / config
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        add("config", describe(newConfig))
    }

    override fun onMultiWindowModeChanged(isInMultiWindowMode: Boolean, newConfig: Configuration) {
        super.onMultiWindowModeChanged(isInMultiWindowMode, newConfig)
        add("multiWindow", JSONObject().put("inMultiWindow", isInMultiWindowMode))
    }

    override fun onTopResumedActivityChanged(isTopResumedActivity: Boolean) {
        add("topResumed", JSONObject().put("value", isTopResumedActivity))
    }

    override fun onDestroy() {
        add("lifecycle", JSONObject().put("event", "onDestroy").put("changingConfigurations", isChangingConfigurations))
        super.onDestroy()
    }

    private fun describe(c: Configuration) = JSONObject()
        .put("screenDp", "${c.screenWidthDp}x${c.screenHeightDp}").put("smallestDp", c.smallestScreenWidthDp)
        .put("densityDpi", c.densityDpi).put("orientation", c.orientation).put("uiMode", Integer.toHexString(c.uiMode))
        .put("keyboard", c.keyboard).put("navigation", c.navigation)
        .put("windowBounds", runCatching { windowManager.currentWindowMetrics.bounds.toShortString() }.getOrDefault("?"))
        .put("display", runCatching { display?.displayId }.getOrNull() ?: JSONObject.NULL)
        .put("samsungDex", Probes.samsungDexState(this))

    private fun toolName(t: Int) = when (t) {
        MotionEvent.TOOL_TYPE_FINGER -> "finger"
        MotionEvent.TOOL_TYPE_MOUSE -> "mouse"
        MotionEvent.TOOL_TYPE_STYLUS -> "stylus"
        MotionEvent.TOOL_TYPE_ERASER -> "eraser"
        else -> "unknown($t)"
    }

    private fun sourceName(src: Int): String {
        val names = mutableListOf<String>()
        val known = listOf(InputDevice.SOURCE_KEYBOARD to "keyboard", InputDevice.SOURCE_MOUSE to "mouse",
            InputDevice.SOURCE_TOUCHSCREEN to "touchscreen", InputDevice.SOURCE_TOUCHPAD to "touchpad",
            InputDevice.SOURCE_STYLUS to "stylus", InputDevice.SOURCE_MOUSE_RELATIVE to "mouse_relative",
            InputDevice.SOURCE_ROTARY_ENCODER to "rotary", InputDevice.SOURCE_GAMEPAD to "gamepad")
        for ((bits, name) in known) if (src and bits == bits) names.add(name)
        return if (names.isEmpty()) Integer.toHexString(src) else names.joinToString("|")
    }

    private fun add(kind: String, data: JSONObject) {
        events.add(JSONObject().put("t", System.currentTimeMillis()).put("kind", kind).put("data", data))
        if (events.size > 4000) events.removeAt(0)
        if (::logView.isInitialized) render()
    }

    private fun render() {
        logView.text = events.takeLast(60).reversed().joinToString("\n") { "${it.getString("kind")}: ${it.get("data")}" }
    }

    companion object {
        private val events = mutableListOf<JSONObject>()
        private var createCount = 0
        private var lastHover = 0L
        private var lastMove = 0L
        fun exportLog(): JSONArray = JSONArray(events.toList())
    }
}
