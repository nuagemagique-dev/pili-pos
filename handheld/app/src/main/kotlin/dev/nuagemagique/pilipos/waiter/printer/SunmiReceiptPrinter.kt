package dev.nuagemagique.pilipos.waiter.printer

import android.content.Context
import android.os.RemoteException
import com.sunmi.peripheral.printer.InnerPrinterCallback
import com.sunmi.peripheral.printer.InnerPrinterException
import com.sunmi.peripheral.printer.InnerPrinterManager
import com.sunmi.peripheral.printer.InnerResultCallback
import com.sunmi.peripheral.printer.SunmiPrinterService
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.delay
import kotlinx.coroutines.withTimeoutOrNull
import timber.log.Timber

/** Codes of `updatePrinterState`: 1 ready, 2 preparing, 4 no paper, 5 too hot, 6 cover open, others out of order. */
private const val STATE_READY = 1
private const val STATE_PREPARING = 2
private const val STATE_NO_PAPER = 4
private const val STATE_OVERHEATED = 5
private const val STATE_COVER_OPEN = 6

private const val CONNECT_TIMEOUT_MS = 3000L
private const val PREPARING_TRIES = 10
private const val PREPARING_WAIT_MS = 300L
private const val PRINT_TIMEOUT_MS = 20_000L

/** `onPrintResult` of a transaction: 0 when the paper came out. */
private const val RESULT_PRINTED = 0

/**
 * The printer of the Sunmi V3H through the service of its system app. The bytes go as one transaction, whose callback
 * tells that the paper came out: without it a paper that ran out in the middle of a ticket would go unseen.
 */
class SunmiReceiptPrinter(
    private val context: Context,
    private val manager: InnerPrinterManager = InnerPrinterManager.getInstance(),
) : ReceiptPrinter {
    private var connection: CompletableDeferred<SunmiPrinterService>? = null

    private val callback =
        object : InnerPrinterCallback() {
            override fun onConnected(service: SunmiPrinterService) {
                connection?.complete(service)
            }

            override fun onDisconnected() {
                Timber.w("printer service gone")
                connection = null
            }
        }

    @Suppress("ReturnCount")
    override suspend fun state(): PrinterState {
        val service = service() ?: return PrinterState.UNAVAILABLE
        repeat(PREPARING_TRIES) {
            val code = remote { service.updatePrinterState() } ?: return PrinterState.UNAVAILABLE
            if (code != STATE_PREPARING) return stateOf(code)
            delay(PREPARING_WAIT_MS)
        }
        return PrinterState.UNAVAILABLE
    }

    @Suppress("ReturnCount")
    override suspend fun print(bytes: ByteArray): PrintOutcome {
        val service = service() ?: return PrintOutcome.NOTHING_SENT
        val ended = CompletableDeferred<Boolean>()
        // Anything left in the buffer of another print is dropped, never mixed with this one.
        remote { service.enterPrinterBuffer(true) } ?: return PrintOutcome.NOTHING_SENT
        val sent =
            remote {
                service.sendRAWData(bytes, null)
                service.exitPrinterBufferWithCallback(true, Transaction(ended))
            }
        val printed = if (sent == null) null else withTimeoutOrNull(PRINT_TIMEOUT_MS) { ended.await() }
        return if (printed == true) PrintOutcome.PRINTED else PrintOutcome.UNKNOWN
    }

    /** The service, connected at the first use and again after the system app was restarted. */
    private suspend fun service(): SunmiPrinterService? {
        val waiting = connection ?: CompletableDeferred<SunmiPrinterService>().also { connection = it }
        if (!waiting.isCompleted) {
            val bound =
                try {
                    manager.bindService(context, callback)
                } catch (e: InnerPrinterException) {
                    Timber.w(e, "printer service")
                    false
                }
            if (!bound) {
                connection = null
                return null
            }
        }
        val service = withTimeoutOrNull(CONNECT_TIMEOUT_MS) { waiting.await() }
        if (service == null) connection = null
        return service
    }

    /** The result of a call to the service, null when the service is gone. */
    private inline fun <T : Any> remote(call: () -> T): T? =
        try {
            call()
        } catch (e: RemoteException) {
            Timber.w(e, "printer call")
            null
        }

    private fun stateOf(code: Int): PrinterState =
        when (code) {
            STATE_READY -> PrinterState.READY
            STATE_NO_PAPER -> PrinterState.NO_PAPER
            STATE_OVERHEATED -> PrinterState.OVERHEATED
            STATE_COVER_OPEN -> PrinterState.COVER_OPEN
            else -> PrinterState.UNAVAILABLE.also { Timber.w("printer state %d", code) }
        }

    /** The end of the transaction, told once. */
    private class Transaction(
        private val ended: CompletableDeferred<Boolean>,
    ) : InnerResultCallback() {
        override fun onRunResult(isSuccess: Boolean) {
            // The commands were accepted: the paper may still run out. Only a refusal ends here.
            if (!isSuccess) ended.complete(false)
        }

        override fun onReturnString(result: String?) = Unit

        override fun onRaiseException(
            code: Int,
            msg: String?,
        ) {
            Timber.w("print failed: %d %s", code, msg)
            ended.complete(false)
        }

        override fun onPrintResult(
            code: Int,
            msg: String?,
        ) {
            if (code != RESULT_PRINTED) Timber.w("not printed: %d %s", code, msg)
            ended.complete(code == RESULT_PRINTED)
        }
    }
}
