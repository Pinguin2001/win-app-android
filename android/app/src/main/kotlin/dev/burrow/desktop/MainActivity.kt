package dev.burrow.desktop

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PrimaryTabRow
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import dev.burrow.runtime.BurrowRuntime

/** SPEC §6.1 MainActivity: onboarding wizard on first run, then Home / Report / Logs. */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val runtime = BurrowRuntime.get(this)
        val prefs = getSharedPreferences("burrow", MODE_PRIVATE)
        setContent {
            BurrowTheme {
                var onboarded by rememberSaveable { mutableStateOf(prefs.getBoolean(KEY_ONBOARDED, false)) }
                if (!onboarded) {
                    Onboarding(runtime, onDone = {
                        prefs.edit().putBoolean(KEY_ONBOARDED, true).apply()
                        onboarded = true
                    })
                } else {
                    MainScreen(runtime)
                }
            }
        }
    }

    companion object {
        private const val KEY_ONBOARDED = "onboarded"
    }
}

@Composable
private fun MainScreen(runtime: BurrowRuntime) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    val tabs = listOf("Home", "Report", "Logs")
    Scaffold { padding ->
        Column(Modifier.fillMaxSize().padding(padding)) {
            PrimaryTabRow(selectedTabIndex = tab) {
                tabs.forEachIndexed { i, title -> Tab(selected = tab == i, onClick = { tab = i }, text = { Text(title) }) }
            }
            when (tab) {
                0 -> HomeScreen(runtime)
                1 -> ReportScreen(runtime)
                else -> LogsScreen(runtime)
            }
        }
    }
}

@Composable
fun BurrowTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = if (isSystemInDarkTheme()) darkColorScheme() else lightColorScheme(), content = content)
}

fun Context.copyToClipboard(label: String, text: String) {
    getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(label, text))
}

fun Context.shareText(subject: String, text: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain")
        .putExtra(Intent.EXTRA_SUBJECT, subject)
        .putExtra(Intent.EXTRA_TEXT, text)
    startActivity(Intent.createChooser(send, subject))
}
