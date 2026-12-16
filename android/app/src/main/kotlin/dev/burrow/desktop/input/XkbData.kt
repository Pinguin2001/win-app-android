package dev.burrow.desktop.input

import java.io.File
import java.io.InputStream

/**
 * Installs the XKB keyboard data the APK carries in `assets/xkb` (native/build-xkb-data.sh)
 * into [target], once per data version, and returns the directory for `XKB_CONFIG_ROOT`.
 * Copied into a sibling directory first and renamed, so a crash never leaves half a tree.
 * [list] and [open] are `AssetManager.list`/`open` (a fake in tests).
 */
class XkbData(
    private val list: (String) -> Array<String>?,
    private val open: (String) -> InputStream,
) {
    fun install(target: File): File {
        val version = open("xkb/VERSION").use { it.readBytes().decodeToString().trim() }
        val installed = File(target, "VERSION").takeIf { it.isFile }?.readText()?.trim()
        if (installed == version) return target
        val tmp = File(target.parentFile, "${target.name}.tmp")
        tmp.deleteRecursively()
        copy("xkb", tmp)
        target.deleteRecursively()
        check(tmp.renameTo(target)) { "cannot move $tmp to $target" }
        return target
    }

    private fun copy(asset: String, dir: File) {
        dir.mkdirs()
        for (name in list(asset).orEmpty()) {
            val path = "$asset/$name"
            val children = list(path)
            if (children != null && children.isNotEmpty()) {
                copy(path, File(dir, name))
            } else {
                open(path).use { input -> File(dir, name).outputStream().use { input.copyTo(it) } }
            }
        }
    }
}
