package dev.nuagemagique.pilipos.waiter.di

import android.content.Context
import android.os.SystemClock
import dagger.Binds
import dagger.Module
import dagger.Provides
import dagger.hilt.InstallIn
import dagger.hilt.android.qualifiers.ApplicationContext
import dagger.hilt.components.SingletonComponent
import dev.nuagemagique.pilipos.waiter.data.ClientOpener
import dev.nuagemagique.pilipos.waiter.data.RealClientOpener
import dev.nuagemagique.pilipos.waiter.payment.AndroidPaymentApps
import dev.nuagemagique.pilipos.waiter.payment.PaymentApps
import dev.nuagemagique.pilipos.waiter.printer.ReceiptPrinter
import dev.nuagemagique.pilipos.waiter.printer.SunmiReceiptPrinter
import dev.nuagemagique.pilipos.waiter.ui.feedback.AndroidFeedback
import dev.nuagemagique.pilipos.waiter.ui.feedback.Feedback
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import javax.inject.Qualifier
import javax.inject.Singleton

/** Lives as long as the process, on the main thread: a print or an answer to report never ends with a screen. */
@Qualifier
@Retention(AnnotationRetention.BINARY)
annotation class ApplicationScope

/** For the calls of the client core that write to the disk before they return. */
@Qualifier
@Retention(AnnotationRetention.BINARY)
annotation class IoDispatcher

/** Milliseconds that also run while the device sleeps. */
fun interface MonotonicClock {
    fun nowMs(): Long
}

@Module
@InstallIn(SingletonComponent::class)
object AppModule {
    @Provides
    @Singleton
    @ApplicationScope
    fun applicationScope(): CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    @Provides
    @IoDispatcher
    fun ioDispatcher(): CoroutineDispatcher = Dispatchers.IO

    @Provides
    fun clock(): MonotonicClock = MonotonicClock { SystemClock.elapsedRealtime() }

    @Provides
    @Singleton
    fun receiptPrinter(
        @ApplicationContext context: Context,
    ): ReceiptPrinter = SunmiReceiptPrinter(context)
}

@Module
@InstallIn(SingletonComponent::class)
interface AppBindings {
    @Binds
    fun clientOpener(real: RealClientOpener): ClientOpener

    @Binds
    fun paymentApps(real: AndroidPaymentApps): PaymentApps

    @Binds
    fun feedback(real: AndroidFeedback): Feedback
}
