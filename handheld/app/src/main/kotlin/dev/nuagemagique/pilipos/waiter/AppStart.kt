package dev.nuagemagique.pilipos.waiter

import dev.nuagemagique.pilipos.waiter.data.AppStore
import dev.nuagemagique.pilipos.waiter.di.ApplicationScope
import dev.nuagemagique.pilipos.waiter.payment.PaymentController
import dev.nuagemagique.pilipos.waiter.printer.TicketDesk
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import javax.inject.Inject
import javax.inject.Singleton

/** What happens once per process, before anybody logs in: open the core, then the prints and payments left open. */
@Singleton
class AppStart
    @Inject
    constructor(
        private val store: AppStore,
        private val tickets: TicketDesk,
        private val payments: PaymentController,
        @param:ApplicationScope private val scope: CoroutineScope,
    ) {
        private var done = false

        /** After the activity restored what it knows about a payment that waits for its answer. */
        fun once() {
            if (done) return
            done = true
            store.start()
            scope.launch {
                tickets.begin()
                payments.begin()
            }
        }
    }
