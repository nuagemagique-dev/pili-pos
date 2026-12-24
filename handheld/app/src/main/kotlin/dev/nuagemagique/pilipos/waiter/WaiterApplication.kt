package dev.nuagemagique.pilipos.waiter

import android.app.Application
import dagger.hilt.android.HiltAndroidApp
import timber.log.Timber

@HiltAndroidApp
class WaiterApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        // Release logs nothing from Kotlin: names and amounts stay off the log of the device.
        if (BuildConfig.DEBUG) Timber.plant(Timber.DebugTree())
    }
}
