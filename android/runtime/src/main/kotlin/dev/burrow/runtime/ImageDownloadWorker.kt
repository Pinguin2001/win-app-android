package dev.burrow.runtime

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.content.pm.ServiceInfo
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import kotlinx.coroutines.CancellationException

/**
 * Downloads, verifies and installs the latest image as a long-running foreground worker
 * (SPEC §6.5). Pausing cancels the work and keeps the partial file; enqueueing again resumes
 * it, also after the app was killed.
 */
class ImageDownloadWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {

    override suspend fun doWork(): Result {
        val runtime = BurrowRuntime.get(applicationContext)
        val updater = runtime.updater ?: run {
            runtime.setDownload(DownloadState.Failed("this build has no image signing key"))
            return Result.failure()
        }
        setForeground(foregroundInfo("Checking for the Linux image…"))
        return try {
            val m = updater.latest()
            updater.downloadAndInstall(m) { phase, done, total ->
                runtime.setDownload(DownloadState.Running(m.version, phase, done, total))
            }
            runtime.refreshImage()
            runtime.setDownload(DownloadState.Done(m.version))
            Result.success()
        } catch (e: CancellationException) {
            runtime.setDownload(DownloadState.Paused)
            throw e
        } catch (e: Throwable) {
            runtime.logs.append(LogSource.RUNTIME, "image download failed: $e")
            runtime.setDownload(DownloadState.Failed(e.message ?: e.toString()))
            Result.failure()
        }
    }

    override suspend fun getForegroundInfo() = foregroundInfo("Downloading the Linux image…")

    private fun foregroundInfo(text: String): ForegroundInfo {
        val nm = applicationContext.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL, "Image download", NotificationManager.IMPORTANCE_LOW))
        val n = Notification.Builder(applicationContext, CHANNEL)
            .setSmallIcon(R.drawable.ic_burrow_session)
            .setContentTitle("Burrow")
            .setContentText(text)
            .setOngoing(true)
            .build()
        return ForegroundInfo(NOTIFICATION_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
    }

    companion object {
        private const val CHANNEL = "image"
        private const val NOTIFICATION_ID = 2
        const val WORK = "image-download"

        fun start(context: Context) {
            val req = OneTimeWorkRequestBuilder<ImageDownloadWorker>()
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
                .build()
            WorkManager.getInstance(context).enqueueUniqueWork(WORK, ExistingWorkPolicy.KEEP, req)
        }

        fun pause(context: Context) {
            WorkManager.getInstance(context).cancelUniqueWork(WORK)
        }
    }
}

sealed interface DownloadState {
    data object Idle : DownloadState
    data class Running(val version: String, val phase: ImageUpdater.Phase, val done: Long, val total: Long) : DownloadState
    data object Paused : DownloadState
    data class Done(val version: String) : DownloadState
    data class Failed(val message: String) : DownloadState
}
