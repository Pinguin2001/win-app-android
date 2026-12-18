package dev.burrow.desktop

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.compose.material3.LinearProgressIndicator
import dev.burrow.desktop.input.TouchMode
import dev.burrow.runtime.BurrowRuntime
import dev.burrow.runtime.DesktopSession
import dev.burrow.runtime.DownloadState
import dev.burrow.runtime.ImageDownloadWorker
import dev.burrow.runtime.JobState
import dev.burrow.runtime.GpuTier
import dev.burrow.runtime.LogSource
import dev.burrow.runtime.PhantomLimit
import dev.burrow.runtime.SessionService
import dev.burrow.runtime.Shell
import dev.burrow.runtime.label

@Composable
fun HomeScreen(runtime: BurrowRuntime) {
    val context = LocalContext.current
    val image by runtime.image.collectAsStateWithLifecycle()
    val job by runtime.job.collectAsStateWithLifecycle()
    val runs by runtime.probeRuns.collectAsStateWithLifecycle()
    val running = job is JobState.Running
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(16.dp)) {
                Text("Linux image", style = MaterialTheme.typography.titleMedium)
                Text(image ?: "not installed")
                ImageDownloadControls(runtime)
                if (runtime.sideloadAllowed) {
                    // Debug builds only: a dev image from GitHub Actions (the artifact zip, checked
                    // against its SHA256SUMS) or a bare rootfs-*.tar.zst.
                    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
                        if (uri != null) SessionService.start(context, SessionService.ACTION_INSTALL_IMAGE_FILE, uri)
                    }
                    Spacer(Modifier.height(8.dp))
                    OutlinedButton(enabled = !running, onClick = {
                        pick.launch(arrayOf("application/zip", "application/zstd", "application/octet-stream"))
                    }) { Text("Install image from file") }
                }
                if (runtime.images.hasBundledTestImage()) {
                    Spacer(Modifier.height(8.dp))
                    OutlinedButton(enabled = !running, onClick = { SessionService.start(context, SessionService.ACTION_INSTALL_TEST_IMAGE) }) {
                        Text(if (image == null) "Install test image" else "Reinstall test image")
                    }
                }
            }
        }
        Card(Modifier.fillMaxWidth()) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("Session", style = MaterialTheme.typography.titleMedium)
                Text(
                    when (val j = job) {
                        JobState.Idle -> "idle"
                        is JobState.Running -> "running: ${j.name}…"
                        is JobState.Finished -> "${j.name}: ${if (j.ok) "ok" else "failed"} (${j.summary})"
                    },
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(enabled = image != null && !running, onClick = { SessionService.start(context, SessionService.ACTION_HELLO) }) {
                        Text("Run hello")
                    }
                    Button(enabled = image != null && !running, onClick = { SessionService.start(context, SessionService.ACTION_PROBES) }) {
                        Text("Run probes")
                    }
                    OutlinedButton(enabled = running, onClick = { runtime.stop() }) { Text("Stop") }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(enabled = image != null && !running, onClick = { SessionService.start(context, SessionService.ACTION_PLACEMENT_BENCH) }) {
                        Text("CPU placement bench")
                    }
                    OutlinedButton(enabled = !running, onClick = { SessionService.start(context, SessionService.ACTION_AHB_BENCH) }) {
                        Text("Copy bench")
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(enabled = image != null && !running, onClick = { SessionService.start(context, SessionService.ACTION_GPU_SHARE) }) {
                        Text("GPU buffer test")
                    }
                }
                var touchMode by remember { mutableStateOf(DisplayActivity.defaultTouchMode(context)) }
                Text("Plasma (M3)", style = MaterialTheme.typography.titleSmall)
                val prefs = remember { context.getSharedPreferences("burrow", 0) }
                var shellPref by remember { mutableStateOf(prefs.getString(Shell.PREF_KEY, Shell.PREF_DEFAULT) ?: Shell.PREF_DEFAULT) }
                val smallestWidth = LocalConfiguration.current.smallestScreenWidthDp
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for ((key, label) in listOf("desktop" to "Desktop", "mobile" to "Mobile", "auto" to "Automatic")) {
                        FilterChip(selected = shellPref == key, onClick = {
                            shellPref = key; prefs.edit().putString(Shell.PREF_KEY, key).apply()
                        }, label = { Text(label) })
                    }
                }
                var tierPref by remember { mutableStateOf(prefs.getString(GpuTier.PREF_KEY, GpuTier.PREF_DEFAULT) ?: GpuTier.PREF_DEFAULT) }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Graphics", Modifier.align(Alignment.CenterVertically), style = MaterialTheme.typography.bodySmall)
                    for ((key, label) in GpuTier.PREF_CHOICES) {
                        FilterChip(selected = tierPref == key, onClick = {
                            tierPref = key; prefs.edit().putString(GpuTier.PREF_KEY, key).apply()
                        }, label = { Text(label) })
                    }
                }
                val desktopRunning by runtime.desktop.collectAsStateWithLifecycle()
                val phantomLimit by runtime.phantomLimit.collectAsStateWithLifecycle()
                LifecycleResumeEffect(Unit) {
                    runtime.refreshPhantomLimit()
                    onPauseOrDispose {}
                }
                val canStart = image != null && !running && phantomLimit == PhantomLimit.OFF
                if (!desktopRunning && phantomLimit == PhantomLimit.ON) PhantomLimitCard(runtime)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (desktopRunning) {
                        Button(onClick = { DisplayActivity.openDesktop(context) }) { Text("Open desktop") }
                    } else {
                        Button(enabled = canStart, onClick = {
                            DisplayActivity.startDesktop(context, touchMode, Shell.resolve(shellPref, smallestWidth))
                        }) { Text("Start desktop") }
                    }
                    if (runtime.sideloadAllowed) {
                        OutlinedButton(enabled = canStart, onClick = {
                            DisplayActivity.startDesktop(context, touchMode, Shell.DESKTOP, diagnose = true)
                        }) { Text("Diagnose KWin") }
                    }
                }
                Text("Needs the full image (Install image from file). Back or Home keep the desktop running " +
                    "(frozen after ${DesktopSession.FREEZE_AFTER_MS / 60_000} min hidden); Stop logs out.", style = MaterialTheme.typography.bodySmall)
                Text("Host compositor (M2)", style = MaterialTheme.typography.titleSmall)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (mode in TouchMode.entries) {
                        FilterChip(selected = touchMode == mode, onClick = { touchMode = mode }, label = { Text(mode.label) })
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(enabled = image != null && !running, onClick = { DisplayActivity.start(context, touchMode, "weston-simple-shm") }) {
                        Text("weston-simple-shm")
                    }
                    Button(enabled = image != null && !running, onClick = { DisplayActivity.start(context, touchMode, "foot") }) {
                        Text("foot")
                    }
                    Button(enabled = image != null && !running, onClick = { DisplayActivity.start(context, touchMode, "burrow-subsurfaces") }) {
                        Text("subsurfaces")
                    }
                }
                Text("Touch mode applies to the touchscreen; keyboard and mouse always work. Output appears in Logs.",
                    style = MaterialTheme.typography.bodySmall)
            }
        }
        if (runs.isNotEmpty()) {
            Card(Modifier.fillMaxWidth()) {
                Column(Modifier.padding(16.dp)) {
                    Text("Probe results", style = MaterialTheme.typography.titleMedium)
                    for (r in runs) {
                        Text("${if (r.diagnostic) "TRACE" else if (r.pass) "PASS" else "FAIL"}  ${r.name} [${r.strategy.label}, ${r.identity}]  exit ${r.exitCode}, ${r.millis} ms",
                            fontFamily = FontFamily.Monospace, fontSize = 13.sp)
                    }
                    Text("Saved to Android/data/${context.packageName}/files/m1-probes.json", style = MaterialTheme.typography.bodySmall)
                }
            }
        }
    }
}

@Composable
fun ReportScreen(runtime: BurrowRuntime) {
    val context = LocalContext.current
    val report by runtime.report.collectAsStateWithLifecycle()
    val json = report?.toJson()
    Column(Modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        report?.let {
            Text("Backend: ${it.selection.backend} (${it.selection.backendReason})")
            Text("Graphics tier: ${it.selection.graphicsTier} (${it.selection.tierReason})")
            Text("Exec strategy: ${it.proot.execStrategy}")
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(enabled = json != null, onClick = { context.copyToClipboard("Burrow capability report", json!!) }) { Text("Copy JSON") }
            OutlinedButton(onClick = { runtime.refreshReport() }) { Text("Re-check") }
        }
        SelectionContainer(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
            Text(json ?: "probing…", fontFamily = FontFamily.Monospace, fontSize = 12.sp)
        }
    }
}

@Composable
fun LogsScreen(runtime: BurrowRuntime) {
    val context = LocalContext.current
    val lines by runtime.logs.lines.collectAsStateWithLifecycle()
    var filter by remember { mutableStateOf(LogSource.entries.toSet()) }
    val shown = lines.filter { it.source in filter }
    val listState = rememberLazyListState()
    LaunchedEffect(shown.size) { if (shown.isNotEmpty()) listState.scrollToItem(shown.size - 1) }
    Column(Modifier.fillMaxSize().padding(horizontal = 8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (s in LogSource.entries) {
                FilterChip(selected = s in filter, onClick = { filter = if (s in filter) filter - s else filter + s },
                    label = { Text(s.name.lowercase()) })
            }
            Spacer(Modifier.weight(1f))
            OutlinedButton(onClick = { context.shareText("Burrow logs", runtime.logs.export(filter)) }) { Text("Share logs") }
        }
        SelectionContainer(Modifier.weight(1f)) {
            LazyColumn(state = listState) {
                items(shown, key = { it.seq }) { l ->
                    Text("${l.source.name.first()} ${l.text}", fontFamily = FontFamily.Monospace, fontSize = 12.sp,
                        color = if (l.source == LogSource.GUEST) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.primary)
                }
            }
        }
    }
}

/** Download / pause / resume of the latest signed image release (SPEC §6.1 onboarding step 3). */
@Composable
fun ImageDownloadControls(runtime: BurrowRuntime) {
    val context = LocalContext.current
    if (runtime.updater == null) {
        Text("Image downloads are off in this build (no release signing key yet).", style = MaterialTheme.typography.bodySmall)
        return
    }
    val state by runtime.download.collectAsStateWithLifecycle()
    when (val d = state) {
        is DownloadState.Running -> {
            val mb = { b: Long -> "%.1f".format(b / 1048576.0) }
            Text("${d.phase.name.lowercase()} ${d.version}: ${mb(d.done)} / ${mb(d.total)} MB")
            LinearProgressIndicator(progress = { if (d.total > 0) d.done.toFloat() / d.total else 0f }, modifier = Modifier.fillMaxWidth())
            OutlinedButton(onClick = { ImageDownloadWorker.pause(context) }) { Text("Pause") }
        }
        DownloadState.Paused -> Button(onClick = { ImageDownloadWorker.start(context) }) { Text("Resume download") }
        is DownloadState.Failed -> {
            Text("Download failed: ${d.message}", color = MaterialTheme.colorScheme.error)
            Button(onClick = { ImageDownloadWorker.start(context) }) { Text("Retry") }
        }
        is DownloadState.Done -> Text("Installed ${d.version}")
        DownloadState.Idle -> Button(onClick = { ImageDownloadWorker.start(context) }) { Text("Download image") }
    }
}
