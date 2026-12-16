package dev.burrow.desktop.input

import dev.burrow.jni.InputSink

/** Records seat events as short strings, e.g. `motion 10,20`, `button 272 down`. */
class RecordingSink : InputSink {
    val events = mutableListOf<String>()
    private fun f(v: Float) = if (v == v.toInt().toFloat()) v.toInt().toString() else v.toString()
    override fun key(evdev: Int, pressed: Boolean, time: Int) { events += "key $evdev ${if (pressed) "down" else "up"}" }
    override fun motion(x: Float, y: Float, softwareCursor: Boolean, time: Int) {
        events += "motion ${f(x)},${f(y)}${if (softwareCursor) " sw" else ""}"
    }
    override fun button(button: Int, pressed: Boolean, time: Int) { events += "button $button ${if (pressed) "down" else "up"}" }
    override fun axis(dx: Float, dy: Float, v120x: Int, v120y: Int, source: Int, time: Int) {
        events += "axis ${f(dx)},${f(dy)} v120 $v120x,$v120y src $source"
    }
    override fun touchDown(id: Int, x: Float, y: Float, time: Int) { events += "down $id ${f(x)},${f(y)}" }
    override fun touchMotion(id: Int, x: Float, y: Float, time: Int) { events += "move $id ${f(x)},${f(y)}" }
    override fun touchUp(id: Int, time: Int) { events += "up $id" }
    override fun touchFrame() { events += "frame" }
    override fun touchCancel() { events += "cancel" }
    fun take(): List<String> = events.toList().also { events.clear() }
}
