package dev.nuagemagique.pilipos

import android.app.Application
import dagger.hilt.android.HiltAndroidApp
import dev.nuagemagique.pilipos.di.AppLifecycleHooks
import timber.log.Timber
import java.io.File
import javax.inject.Inject

/**
 * Application entry point: Hilt root component and logging setup.
 *
 * Application-wide initialisation beyond logging is added by the lanes as [dev.nuagemagique.pilipos.di.AppLifecycleHook]s,
 * which run at the end of [onCreate].
 */
@HiltAndroidApp
class PiliApplication : Application() {
    @Inject
    lateinit var hooks: AppLifecycleHooks

    override fun onCreate() {
        super.onCreate()
        installLogging(debug = BuildConfig.DEBUG) { File(filesDir, ReleaseLogTree.LOG_DIR) }
        hooks.applicationCreated(this)
    }

    /**
     * Debug builds log everything to logcat; release builds keep their warnings and errors in [ReleaseLogTree]'s file
     * under [logDir] (the engine log directory), so the reason of a fatal state survives.
     */
    internal fun installLogging(
        debug: Boolean,
        logDir: () -> File,
    ) {
        if (debug) {
            Timber.plant(Timber.DebugTree())
        } else {
            Timber.plant(ReleaseLogTree(logDir()))
        }
    }
}
