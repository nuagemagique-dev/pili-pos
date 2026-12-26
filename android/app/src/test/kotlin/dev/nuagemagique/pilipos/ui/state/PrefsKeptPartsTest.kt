package dev.nuagemagique.pilipos.ui.state

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import uniffi.pos_ffi.PaymentMethod
import java.io.File

/** The parts a customer already paid, on the disk of the till. */
@RunWith(RobolectricTestRunner::class)
class PrefsKeptPartsTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val file = File(context.dataDir, "shared_prefs/pili_kept_parts.xml")

    private val full =
        HeldParts(
            orderId = 29L,
            parts =
                listOf(
                    HeldPart(PaymentMethod.CASH, 1_290L, 710L, givenCents = 2_000L, units = listOf(DishUnits(3L, 2))),
                    HeldPart(PaymentMethod.GIFT_VOUCHER, 500L, 0L, giftVoucherId = 4L, codeMasked = "****1234"),
                ),
            eftUnits = mapOf(21L to listOf(DishUnits(5L, 1))),
            createdAt = "2026-12-26T12:00:00",
        )

    @Test
    fun everythingIsReadBackAsItWasWritten() {
        PrefsKeptParts(context).write(full)
        PrefsKeptParts(context).write(full.copy(orderId = 30L))

        assertEquals(mapOf(29L to full, 30L to full.copy(orderId = 30L)), PrefsKeptParts(context).read())
    }

    /** The app may die right after the payment: the file must hold the part when the call returns. */
    @Test
    fun aPartIsOnTheDiskWhenItIsKept() {
        PrefsKeptParts(context).write(full)
        assertTrue(file.readText().contains("1290"))

        PrefsKeptParts(context).delete(29L)
        assertFalse(file.readText().contains("1290"))
        assertTrue(PrefsKeptParts(context).read().isEmpty())
    }

    @Test
    fun anUnreadableEntryDoesNotHideTheOthers() {
        PrefsKeptParts(context).write(full)
        context
            .getSharedPreferences("pili_kept_parts", Context.MODE_PRIVATE)
            .edit()
            .putString("1", "{")
            .putString("2", """{"order":2,"createdAt":"","parts":[{"method":"SEASHELLS"}],"eftUnits":[]}""")
            .putInt("3", 3)
            .commit()

        assertEquals(setOf(29L), PrefsKeptParts(context).read().keys)
    }
}
