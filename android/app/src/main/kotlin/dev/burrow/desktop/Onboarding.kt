package dev.burrow.desktop

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.burrow.runtime.BurrowRuntime
import dev.burrow.runtime.JobState
import dev.burrow.runtime.PhantomLimit
import dev.burrow.runtime.SessionService
import dev.burrow.runtime.Shell

private enum class Step { Probe, Backend, Image, Permissions, PowerUser, Samsung }

/** SPEC §6.1 onboarding wizard. Every step can be skipped; Settings will reach them again later. */
@Composable
fun Onboarding(runtime: BurrowRuntime, onDone: () -> Unit) {
    val steps = buildList {
        add(Step.Probe); add(Step.Backend); add(Step.Image); add(Step.Permissions); add(Step.PowerUser)
        if (Build.MANUFACTURER.equals("samsung", ignoreCase = true)) add(Step.Samsung)
    }
    var index by rememberSaveable { mutableIntStateOf(0) }
    val step = steps[index]
    Scaffold { padding ->
        Column(Modifier.fillMaxSize().padding(padding).padding(16.dp)) {
            Text("Set up Burrow (${index + 1}/${steps.size})", style = MaterialTheme.typography.headlineSmall)
            Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp)) {
                when (step) {
                    Step.Probe -> ProbeStep(runtime)
                    Step.Backend -> BackendStep(runtime)
                    Step.Image -> ImageStep(runtime)
                    Step.Permissions -> PermissionsStep()
                    Step.PowerUser -> PowerUserStep(runtime)
                    Step.Samsung -> SamsungStep()
                }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(enabled = index > 0, onClick = { index-- }) { Text("Back") }
                Spacer(Modifier.weight(1f))
                if (index < steps.lastIndex) Button(onClick = { index++ }) { Text("Next") }
                else Button(onClick = onDone) { Text("Finish") }
            }
        }
    }
}

@Composable
private fun ProbeStep(runtime: BurrowRuntime) {
    val context = LocalContext.current
    val report by runtime.report.collectAsStateWithLifecycle()
    Text("Capability check", style = MaterialTheme.typography.titleMedium)
    val r = report ?: run { Text("Checking this device…"); return }
    Text("${r.device.manufacturer} ${r.device.model}, Android API ${r.device.sdkInt}, kernel ${r.device.kernel}")
    Text("${r.cpu.cores} cores (${r.cpu.big} big, ${r.cpu.mid} mid, ${r.cpu.little} little), ${r.memoryMb / 1024} GB RAM, ${r.freeStorageMb / 1024} GB free")
    Text("GPU: ${r.gpu.renderer} (Vulkan ${r.gpu.vulkanApi ?: "none"})")
    Text("Page size: ${r.device.pageSize} bytes")
    Text("AVF: ${if (r.avf.present) "present" else "not available"}${if (r.avf.present && !r.avf.permissionsGranted) ", permissions not granted" else ""}")
    OutlinedButton(onClick = { context.copyToClipboard("Burrow capability report", r.toJson()) }) { Text("Copy JSON") }
}

@Composable
private fun BackendStep(runtime: BurrowRuntime) {
    val context = LocalContext.current
    val prefs = context.getSharedPreferences("burrow", 0)
    val report by runtime.report.collectAsStateWithLifecycle()
    Text("Backend", style = MaterialTheme.typography.titleMedium)
    report?.let { Text("${it.selection.backend} — ${it.selection.backendReason}") }
    Text("Desktop shell", style = MaterialTheme.typography.titleMedium)
    Text("You can change this later on Home.", style = MaterialTheme.typography.bodySmall)
    var shell by rememberSaveable { mutableStateOf(prefs.getString(Shell.PREF_KEY, Shell.PREF_DEFAULT) ?: Shell.PREF_DEFAULT) }
    for ((key, label) in listOf("desktop" to "Plasma Desktop", "mobile" to "Plasma Mobile", "auto" to "Automatic (Mobile below 600 dp)")) {
        Row(Modifier.fillMaxWidth().selectable(selected = shell == key, onClick = {
            shell = key; prefs.edit().putString(Shell.PREF_KEY, key).apply()
        }), verticalAlignment = Alignment.CenterVertically) {
            RadioButton(selected = shell == key, onClick = null)
            Text(label, Modifier.padding(start = 8.dp))
        }
    }
}

@Composable
private fun ImageStep(runtime: BurrowRuntime) {
    val context = LocalContext.current
    val image by runtime.image.collectAsStateWithLifecycle()
    val job by runtime.job.collectAsStateWithLifecycle()
    Text("Linux image", style = MaterialTheme.typography.titleMedium)
    Text(image?.let { "Installed: $it" } ?: "Not installed yet.")
    ImageDownloadControls(runtime)
    if (runtime.images.hasBundledTestImage()) {
        Text("This debug build carries a small test image (Debian testing with the M1 probes).")
        Button(enabled = job !is JobState.Running, onClick = { SessionService.start(context, SessionService.ACTION_INSTALL_TEST_IMAGE) }) {
            Text(if (job is JobState.Running) "Installing…" else "Install test image")
        }
    }
}

@Composable
private fun PermissionsStep() {
    val context = LocalContext.current
    var granted by rememberSaveable {
        mutableStateOf(context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED)
    }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted = it }
    Text("Notifications", style = MaterialTheme.typography.titleMedium)
    Text("The running session shows a notification with Open and Stop.")
    Button(enabled = !granted, onClick = { launcher.launch(Manifest.permission.POST_NOTIFICATIONS) }) {
        Text(if (granted) "Allowed" else "Allow notifications")
    }
    Text("Microphone and all-files access are asked for when a feature needs them.", style = MaterialTheme.typography.bodySmall)
}

@Composable
private fun PowerUserStep(runtime: BurrowRuntime) {
    Text("Optional power-user steps", style = MaterialTheme.typography.titleMedium)
    val pkg = LocalContext.current.packageName
    AdbCard(
        "Enable the AVF backend. These permissions can only be granted over adb.",
        "adb devices\nadb shell pm grant $pkg android.permission.MANAGE_VIRTUAL_MACHINE\nadb shell pm grant $pkg android.permission.USE_CUSTOM_VIRTUAL_MACHINE",
    ) { OutlinedButton(onClick = { runtime.refreshReport() }) { Text("Re-check") } }
    PhantomLimitCard(runtime)
}

@Composable
internal fun AdbCard(text: String, command: String, extra: @Composable () -> Unit = {}) {
    val context = LocalContext.current
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(text)
            Text(command, fontFamily = FontFamily.Monospace)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = { context.copyToClipboard("adb", command) }) { Text("Copy") }
                extra()
            }
        }
    }
}

@Composable
private fun SamsungStep() {
    val context = LocalContext.current
    val appDetails = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}"))
    Text("Samsung settings", style = MaterialTheme.typography.titleMedium)
    Text("• Battery → set Burrow to Unrestricted.")
    Text("• Battery → Background usage limits: keep Burrow out of Sleeping apps and Deep sleeping apps.")
    Text("• Keep Auto Blocker off if you install Burrow updates outside an app store.")
    Text("• DeX: Burrow keeps running when you switch DeX on or off.")
    Button(onClick = { context.startActivity(appDetails) }) { Text("Open Burrow's app settings") }
}

/**
 * The fix-it card for Android's phantom-process limit (ADR-0013). The desktop does not start
 * while the limit is on; the card disappears by itself once it is off.
 */
@Composable
internal fun PhantomLimitCard(runtime: BurrowRuntime) {
    val limit by runtime.phantomLimit.collectAsStateWithLifecycle()
    if (limit == PhantomLimit.OFF) {
        Text("Android's phantom-process limit is off: the desktop can start.", style = MaterialTheme.typography.bodySmall)
        return
    }
    AdbCard(
        "Required for the desktop: turn off Android's phantom-process limit, or Android kills Linux processes " +
            "once there are more than 32. Developer options → Disable child process restrictions, or from a computer:",
        PhantomLimit.ADB_COMMAND,
    ) { OutlinedButton(onClick = { runtime.refreshPhantomLimit() }) { Text("Re-check") } }
}
