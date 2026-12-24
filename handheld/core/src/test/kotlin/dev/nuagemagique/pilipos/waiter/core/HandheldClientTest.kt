package dev.nuagemagique.pilipos.waiter.core

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The generated bindings against the real client core: the library loads, its checksums match, errors come through. */
class HandheldClientTest {
    @get:Rule
    val folder = TemporaryFolder()

    private object PlainStore : SecretStore {
        override fun seal(plain: ByteArray): ByteArray = plain

        override fun open(sealed: ByteArray): ByteArray = sealed
    }

    private fun client(): HandheldClient =
        HandheldClient.open(folder.root.absolutePath, PlainStore, DeviceInfo(hardwareId = null, model = "V3H", appVersion = "test"))

    @Test
    fun aNewDeviceIsUnpairedAndHasNothingOpen() {
        client().use { client ->
            assertEquals(Phase.Unpaired, client.phase())
            assertTrue(client.openPayments().isEmpty())
            assertTrue(client.printJobs().isEmpty())
            client.shutdown()
            assertEquals(ClientEvent.Closed, runBlocking { client.nextEvent() })
        }
    }

    @Test
    fun anotherQrCodeIsRefusedWithItsLocalCode() {
        client().use { client ->
            val error =
                assertThrows(HandheldException.Local::class.java) {
                    runBlocking { client.pair("https://example.com", "VC1234567890") }
                }
            assertEquals("qr_invalid", error.code)
            client.shutdown()
        }
    }
}
