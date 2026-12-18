package dev.burrow.runtime

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import androidx.lifecycle.LifecycleService
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/**
 * Foreground service of type `specialUse` (SPEC §6.1). It owns nothing itself: it keeps the
 * process in the foreground while [BurrowRuntime] runs a job, and offers *Open* and *Stop*.
 * In M3 it also owns the long-running Plasma session, which outlives the desktop activity.
 */
class SessionService : LifecycleService() {

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        super.onStartCommand(intent, flags, startId)
        val runtime = BurrowRuntime.get(this)
        if (intent?.action == ACTION_STOP) {
            runtime.stop()
            stopSelf()
            return START_NOT_STICKY
        }
        startForeground(NOTIFICATION_ID, notification(intent?.action ?: ""), ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
        val started = when (intent?.action) {
            ACTION_HELLO -> runtime.runHello()
            ACTION_PROBES -> runtime.runProbes()
            ACTION_PLACEMENT_BENCH -> runtime.runPlacementBench()
            ACTION_AHB_BENCH -> runtime.runAhbBench()
            ACTION_GPU_SHARE -> runtime.runGpuShare()
            ACTION_INSTALL_TEST_IMAGE -> runtime.installBundledTestImage()
            ACTION_INSTALL_IMAGE_FILE -> intent.data?.let { runtime.installImageFile(it) } ?: false
            ACTION_DESKTOP -> runtime.runDesktop(
                intent.getStringExtra(EXTRA_SHELL)?.let { k -> Shell.entries.firstOrNull { it.key == k } } ?: Shell.DESKTOP,
                diagnose = intent.getBooleanExtra(EXTRA_DIAGNOSE, false),
                keyboard = intent.getStringExtra(EXTRA_XKB_LAYOUT)?.let { XkbKeyboard(it, intent.getStringExtra(EXTRA_XKB_VARIANT).orEmpty()) },
            )
            else -> false
        }
        if (!started && !runtime.busy) {
            stopSelf()
            return START_NOT_STICKY
        }
        lifecycleScope.launch {
            runtime.job.first { it !is JobState.Running }
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
        }
        return START_NOT_STICKY
    }

    private fun notification(action: String): Notification {
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL, getString(R.string.session_channel), NotificationManager.IMPORTANCE_LOW),
        )
        // The desktop's Open reattaches the running session (SPEC §6.13); the others open Home.
        val target = if (action == ACTION_DESKTOP) {
            Intent(ACTION_OPEN_DESKTOP).setClassName(packageName, DISPLAY_ACTIVITY)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        } else {
            packageManager.getLaunchIntentForPackage(packageName)
        }
        val open = target?.let { PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT) }
        val stop = PendingIntent.getService(
            this, 1, Intent(this, SessionService::class.java).setAction(ACTION_STOP), PendingIntent.FLAG_IMMUTABLE,
        )
        val text = when (action) {
            ACTION_HELLO -> getString(R.string.session_running_hello)
            ACTION_PROBES -> getString(R.string.session_running_probes)
            ACTION_PLACEMENT_BENCH -> getString(R.string.session_running_placement)
            ACTION_AHB_BENCH -> getString(R.string.session_running_ahb)
            ACTION_GPU_SHARE -> getString(R.string.session_running_gpu_share)
            ACTION_INSTALL_TEST_IMAGE, ACTION_INSTALL_IMAGE_FILE -> getString(R.string.session_installing)
            ACTION_DESKTOP -> getString(R.string.session_running_desktop)
            else -> getString(R.string.session_running)
        }
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_burrow_session)
            .setContentTitle(getString(R.string.session_title))
            .setContentText(text)
            .setOngoing(true)
            .setContentIntent(open)
            .addAction(Notification.Action.Builder(null, getString(R.string.session_open), open).build())
            .addAction(Notification.Action.Builder(null, getString(R.string.session_stop), stop).build())
            .build()
    }

    companion object {
        const val ACTION_HELLO = "dev.burrow.action.HELLO"
        const val ACTION_PROBES = "dev.burrow.action.PROBES"
        const val ACTION_PLACEMENT_BENCH = "dev.burrow.action.PLACEMENT_BENCH"
        const val ACTION_AHB_BENCH = "dev.burrow.action.AHB_BENCH"
        const val ACTION_GPU_SHARE = "dev.burrow.action.GPU_SHARE"
        const val ACTION_INSTALL_TEST_IMAGE = "dev.burrow.action.INSTALL_TEST_IMAGE"
        /** Debug builds only: the intent's data is the picked image (zip artifact or .tar.zst). */
        const val ACTION_INSTALL_IMAGE_FILE = "dev.burrow.action.INSTALL_IMAGE_FILE"
        /** The Plasma session; extra [EXTRA_SHELL] = [Shell.key]. The compositor must already listen. */
        const val ACTION_DESKTOP = "dev.burrow.action.DESKTOP"
        /** DisplayActivity's action that reattaches the running desktop (the app module's). */
        const val ACTION_OPEN_DESKTOP = "dev.burrow.action.OPEN_DESKTOP"
        private const val DISPLAY_ACTIVITY = "dev.burrow.desktop.DisplayActivity"
        const val EXTRA_SHELL = "shell"
        /** The XKB layout and variant of the attached keyboard, for Plasma (optional). */
        const val EXTRA_XKB_LAYOUT = "xkbLayout"
        const val EXTRA_XKB_VARIANT = "xkbVariant"
        /** Debug: run the KWin diagnosis instead of the session. */
        const val EXTRA_DIAGNOSE = "diagnose"
        const val ACTION_STOP = "dev.burrow.action.STOP"
        private const val CHANNEL = "session"
        private const val NOTIFICATION_ID = 1

        fun start(
            context: Context, action: String, data: android.net.Uri? = null, shell: Shell? = null, diagnose: Boolean = false,
            xkbLayout: String? = null, xkbVariant: String? = null,
        ) {
            val intent = Intent(context, SessionService::class.java).setAction(action)
            if (xkbLayout != null) intent.putExtra(EXTRA_XKB_LAYOUT, xkbLayout).putExtra(EXTRA_XKB_VARIANT, xkbVariant.orEmpty())
            if (diagnose) intent.putExtra(EXTRA_DIAGNOSE, true)
            if (shell != null) intent.putExtra(EXTRA_SHELL, shell.key)
            if (data != null) intent.setData(data).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            context.startForegroundService(intent)
        }
    }
}
