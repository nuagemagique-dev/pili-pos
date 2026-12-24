package dev.nuagemagique.pilipos.waiter.payment

import android.os.Bundle
import dev.nuagemagique.pilipos.waiter.core.AppLaunch
import dev.nuagemagique.pilipos.waiter.di.ApplicationScope
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import javax.inject.Inject
import javax.inject.Singleton

/** The activity in front, the only one that can open another app and get its answer. */
fun interface PaymentHost {
    /** Opens the payment app; false when it did not open, for whatever reason. */
    fun open(launch: AppLaunch): Boolean
}

/** Android delivers an answer before it resumes the activity: after this time in front, none will come. */
private const val NO_ANSWER_MS = 1500L

/**
 * Between the payment and the activity. It opens an intent once, when an activity is in front, and knows which
 * payment waits for an answer; the activity keeps that reference in its saved state, because Android delivers the
 * answer to a new activity, or a new process, when the first one is gone.
 */
@Singleton
class PaymentLauncher
    @Inject
    constructor(
        @param:ApplicationScope private val scope: CoroutineScope,
    ) {
        private val host = MutableStateFlow<PaymentHost?>(null)
        private var awaiting: String? = null
        private var visits = 0

        /** Gets every answer, once: the reference and the extras, null when nothing came back. */
        var onAnswer: (String, Map<String, String>?) -> Unit = { _, _ -> }

        /** Gets the reference of a payment whose app did not open. */
        var onNotOpened: (String) -> Unit = {}

        fun isAwaiting(reference: String): Boolean = awaiting == reference

        /** Returns when an activity is in front. */
        suspend fun awaitHost() {
            host.filterNotNull().first()
        }

        /** Opens the payment app for the payment [reference]. */
        suspend fun open(
            reference: String,
            launch: AppLaunch,
        ) {
            val front = host.filterNotNull().first()
            awaiting = reference
            if (!front.open(launch)) {
                awaiting = null
                onNotOpened(reference)
            }
        }

        /** The payment app returned [extras]. Nothing when no payment waits: an answer counts once. */
        fun answer(extras: Map<String, String>?) {
            val reference = awaiting ?: return
            awaiting = null
            onAnswer(reference, extras)
        }

        /** [activity] is in front. A payment still waiting a moment later gets the answer "nothing". */
        fun resumed(activity: PaymentHost) {
            host.value = activity
            val visit = ++visits
            val reference = awaiting ?: return
            scope.launch {
                delay(NO_ANSWER_MS)
                if (visits == visit && host.value != null && awaiting == reference) answer(null)
            }
        }

        /** [activity] is no longer in front. */
        fun paused(activity: PaymentHost) {
            host.compareAndSet(activity, null)
            visits++
        }

        fun save(out: Bundle) = out.putString(KEY, awaiting)

        /** A new activity in a new process: the answer may still come. */
        fun restore(saved: Bundle?) {
            if (awaiting == null) awaiting = saved?.getString(KEY)
        }

        private companion object {
            const val KEY = "waiter.awaited_payment"
        }
    }
