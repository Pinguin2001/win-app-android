package dev.burrow.runtime

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** Plain Kotlin values (maps, lists, strings, numbers, booleans, null) to [JsonElement]. */
internal object JsonValues {
    fun toElement(v: Any?): JsonElement = when (v) {
        null -> JsonNull
        is JsonElement -> v
        is String -> JsonPrimitive(v)
        is Number -> JsonPrimitive(v)
        is Boolean -> JsonPrimitive(v)
        is Map<*, *> -> JsonObject(v.entries.associate { (k, value) -> k.toString() to toElement(value) })
        is Iterable<*> -> JsonArray(v.map { toElement(it) })
        else -> JsonPrimitive(v.toString())
    }
}
