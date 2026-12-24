package dev.nuagemagique.pilipos.waiter.printer

import android.content.Context
import android.os.RemoteException
import com.sunmi.peripheral.printer.InnerPrinterCallback
import com.sunmi.peripheral.printer.InnerPrinterException
import com.sunmi.peripheral.printer.InnerPrinterManager
import com.sunmi.peripheral.printer.InnerResultCallback
import com.sunmi.peripheral.printer.SunmiPrinterService
import io.mockk.every
import io.mockk.mockk
import io.mockk.verify
import io.mockk.verifyOrder
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

private val Bytes = byteArrayOf(0x1B, 0x40, 0x0A)

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
class SunmiReceiptPrinterTest {
    private val service = mockk<SunmiPrinterService>(relaxed = true)
    private val manager = mockk<InnerPrinterManager>()
    private val printer = SunmiReceiptPrinter(mockk<Context>(), manager)

    private fun connected() {
        every { manager.bindService(any(), any()) } answers {
            callbackOf(secondArg<InnerPrinterCallback>())
            true
        }
    }

    /** `onConnected` is protected in the library. */
    private fun callbackOf(callback: InnerPrinterCallback) =
        callback.javaClass
            .getDeclaredMethod("onConnected", SunmiPrinterService::class.java)
            .apply { isAccessible = true }
            .invoke(callback, service)

    private fun ends(with: (InnerResultCallback) -> Unit) =
        every { service.exitPrinterBufferWithCallback(true, any()) } answers { with(secondArg()) }

    @Test
    fun `the states of the printer`() =
        runTest {
            connected()
            val states =
                mapOf(1 to "READY", 4 to "NO_PAPER", 5 to "OVERHEATED", 6 to "COVER_OPEN", 505 to "UNAVAILABLE", 2 to "UNAVAILABLE")
            states.forEach { (code, name) ->
                every { service.updatePrinterState() } returns code
                assertEquals(name, printer.state().name)
            }
        }

    @Test
    fun `the bytes go as they are in one transaction`() =
        runTest {
            connected()
            ends { it.onPrintResult(0, "") }
            assertEquals(PrintOutcome.PRINTED, printer.print(Bytes))
            verifyOrder {
                service.enterPrinterBuffer(true)
                service.sendRAWData(Bytes, null)
                service.exitPrinterBufferWithCallback(true, any())
            }
            verify(exactly = 1) { service.sendRAWData(any(), any()) }
        }

    @Test
    fun `accepted commands are not a printed ticket`() =
        runTest {
            connected()
            ends { it.onRunResult(true) }
            assertEquals(PrintOutcome.UNKNOWN, printer.print(Bytes))
            assertEquals("the printer had its time", 20_000L, testScheduler.currentTime)
        }

    @Test
    fun `a paper that ends in the middle is unknown`() =
        runTest {
            connected()
            ends { it.onPrintResult(1, "out of paper") }
            assertEquals(PrintOutcome.UNKNOWN, printer.print(Bytes))
        }

    @Test
    fun `a service that dies before the bytes printed nothing`() =
        runTest {
            connected()
            every { service.enterPrinterBuffer(true) } throws RemoteException("gone")
            assertEquals(PrintOutcome.NOTHING_SENT, printer.print(Bytes))
        }

    @Test
    fun `a service that dies after the bytes is unknown`() =
        runTest {
            connected()
            every { service.exitPrinterBufferWithCallback(any(), any()) } throws RemoteException("gone")
            assertEquals(PrintOutcome.UNKNOWN, printer.print(Bytes))
        }

    @Test
    fun `a device without the service prints nothing and may be asked again`() =
        runTest {
            every { manager.bindService(any(), any()) } throws InnerPrinterException("none")
            assertEquals(PrinterState.UNAVAILABLE, printer.state())
            assertEquals(PrintOutcome.NOTHING_SENT, printer.print(Bytes))
            connected()
            every { service.updatePrinterState() } returns 1
            assertEquals(PrinterState.READY, printer.state())
        }
}
