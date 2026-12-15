package dev.burrow.spikes

import android.content.ContentValues
import android.content.Intent
import android.os.Bundle
import android.provider.MediaStore
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/** M0 spike harness: runs the on-device probes and exports one JSON file (docs/spikes/DEVICE-RUN.md). */
class MainActivity : ComponentActivity() {
    private val lines = mutableStateListOf<String>()
    private val busy = mutableStateOf(false)
    private lateinit var probes: Probes

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        probes = Probes(applicationContext) { msg -> runOnUiThread { lines.add(msg) } }
        setContent {
            MaterialTheme(colorScheme = darkColorScheme()) {
                Surface(Modifier.fillMaxSize()) {
                    val scope = rememberCoroutineScope()
                    val listState = rememberLazyListState()
                    LaunchedEffect(lines.size) { if (lines.isNotEmpty()) listState.animateScrollToItem(lines.size - 1) }
                    fun go(name: String, block: Probes.() -> Unit) {
                        if (busy.value) return
                        busy.value = true
                        lines.add("▶ $name")
                        scope.launch {
                            withContext(Dispatchers.IO) { runCatching { probes.block() }.onFailure { lines.add("ERROR: $it") } }
                            busy.value = false
                        }
                    }
                    Column(Modifier.padding(16.dp)) {
                        Text("Burrow M0 spike probes", style = MaterialTheme.typography.headlineSmall)
                        Text(if (busy.value) "running…" else "idle", style = MaterialTheme.typography.labelMedium)
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(onClick = { go("all probes") { runAll() } }) { Text("Run all") }
                            Button(onClick = { go("device") { deviceInfo() } }) { Text("Device") }
                            Button(onClick = { go("rootfs") { extractRootfs() } }) { Text("Rootfs") }
                            Button(onClick = { go("exec (SPIKE-1)") { execProbe() } }) { Text("Exec") }
                            Button(onClick = { go("sigsys (SPIKE-2)") { sigsysProbe() } }) { Text("SIGSYS") }
                            Button(onClick = { go("T1 bench (SPIKE-10)") { t1Bench() } }) { Text("T1 bench") }
                            Button(onClick = { go("AVF (SPIKE-3/4)") { avf() } }) { Text("AVF") }
                            Button(onClick = { startActivity(Intent(this@MainActivity, InputLabActivity::class.java)) }) { Text("Input & DeX lab") }
                            Button(onClick = { save() }) { Text("Save JSON") }
                            Button(onClick = { share() }) { Text("Share JSON") }
                        }
                        LazyColumn(state = listState, modifier = Modifier.padding(top = 12.dp)) {
                            items(lines) { Text(it, fontFamily = FontFamily.Monospace, fontSize = 12.sp) }
                        }
                    }
                }
            }
        }
    }

    private fun resultJson(): String {
        probes.results.put("inputLab", InputLabActivity.exportLog())
        return probes.results.toString(1)
    }

    /** Writes Download/burrow-spikes-<model>-<time>.json (MediaStore, no permission needed). */
    private fun save() {
        val name = "burrow-spikes-${android.os.Build.MODEL.replace(' ', '_')}-${System.currentTimeMillis() / 1000}.json"
        val values = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, name)
            put(MediaStore.Downloads.MIME_TYPE, "application/json")
        }
        val uri = contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
        if (uri == null) {
            lines.add("save failed")
            return
        }
        contentResolver.openOutputStream(uri)?.use { it.write(resultJson().toByteArray()) }
        File(filesDir, "spike-results.json").writeText(resultJson())
        lines.add("saved to Download/$name")
    }

    private fun share() {
        startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_SUBJECT, "Burrow M0 spike results")
            putExtra(Intent.EXTRA_TEXT, resultJson())
        }, "Share results"))
    }
}
