package dev.nuagemagique.pilipos.waiter.robo

import dagger.Module
import dagger.Provides
import dagger.hilt.components.SingletonComponent
import dagger.hilt.testing.TestInstallIn
import dev.nuagemagique.pilipos.waiter.FakeClient
import dev.nuagemagique.pilipos.waiter.FakeOpener
import dev.nuagemagique.pilipos.waiter.FakePrinter
import dev.nuagemagique.pilipos.waiter.Samples
import dev.nuagemagique.pilipos.waiter.SilentFeedback
import dev.nuagemagique.pilipos.waiter.core.Provider
import dev.nuagemagique.pilipos.waiter.data.ClientOpener
import dev.nuagemagique.pilipos.waiter.di.AppBindings
import dev.nuagemagique.pilipos.waiter.di.AppModule
import dev.nuagemagique.pilipos.waiter.di.ApplicationScope
import dev.nuagemagique.pilipos.waiter.di.IoDispatcher
import dev.nuagemagique.pilipos.waiter.di.MonotonicClock
import dev.nuagemagique.pilipos.waiter.payment.AndroidPaymentApps
import dev.nuagemagique.pilipos.waiter.payment.PaymentApps
import dev.nuagemagique.pilipos.waiter.printer.ReceiptPrinter
import dev.nuagemagique.pilipos.waiter.ui.feedback.Feedback
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import org.junit.rules.ExternalResource
import javax.inject.Singleton

/** What the app of a test runs on: new for each test, by [FakesRule], before Hilt builds anything. */
object Fakes {
    var client = FakeClient()
    var printer = FakePrinter()
}

class FakesRule(
    private val prepare: (FakeClient) -> Unit = {},
) : ExternalResource() {
    override fun before() {
        // The payment app of these tests is the simulator of the debug build, which Android really finds.
        Fakes.client = FakeClient().apply { status = Samples.status(Provider.SIMULATOR) }.also(prepare)
        Fakes.printer = FakePrinter()
    }
}

@Module
@TestInstallIn(components = [SingletonComponent::class], replaces = [AppModule::class, AppBindings::class])
object FakesModule {
    @Provides
    @Singleton
    @ApplicationScope
    fun applicationScope(): CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    @Provides
    @IoDispatcher
    fun ioDispatcher(): CoroutineDispatcher = Dispatchers.Main.immediate

    /** Stands still: no test waits for the lock. */
    @Provides
    fun clock(): MonotonicClock = MonotonicClock { 0L }

    @Provides
    fun printer(): ReceiptPrinter = Fakes.printer

    @Provides
    fun opener(): ClientOpener = FakeOpener(Fakes.client)

    @Provides
    fun apps(real: AndroidPaymentApps): PaymentApps = real

    @Provides
    fun feedback(): Feedback = SilentFeedback
}
