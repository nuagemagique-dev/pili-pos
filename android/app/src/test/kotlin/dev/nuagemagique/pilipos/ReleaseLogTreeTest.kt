package dev.nuagemagique.pilipos

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import timber.log.Timber
import java.io.File
import java.time.Instant

class ReleaseLogTreeTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private lateinit var dir: File

    @Before
    fun setUp() {
        Timber.uprootAll()
        dir = File(tmp.root, "logs")
    }

    @After
    fun tearDown() = Timber.uprootAll()

    private fun plant(maxBytes: Long = ReleaseLogTree.MAX_BYTES) =
        Timber.plant(ReleaseLogTree(dir, maxBytes) { Instant.parse("2026-12-17T10:00:00Z") })

    private fun text(): String = File(dir, ReleaseLogTree.FILE).readText()

    @Test
    fun warningsAndErrorsAreWrittenOthersAreNot() {
        plant()
        Timber.d("debug line")
        Timber.i("info line")
        Timber.w("engine still open: %s", "busy")
        Timber.e("engine fatal")

        val text = text()
        assertFalse(text.contains("debug line"))
        assertFalse(text.contains("info line"))
        assertTrue(text.contains("2026-12-17T10:00:00Z W "))
        assertTrue(text.contains("engine still open: busy"))
        assertTrue(text.contains(" E "))
        assertTrue(text.contains("engine fatal"))
    }

    @Test
    fun aThrowableGivesItsClassAndFramesButNotItsMessage() {
        plant()
        Timber.e(IllegalStateException("insz 85073100123"), "Engine fatal")
        Timber.w(IllegalArgumentException("token abc"))

        val text = text()
        assertTrue(text.contains("Engine fatal"))
        assertTrue(text.contains("java.lang.IllegalStateException"))
        assertTrue(text.contains("java.lang.IllegalArgumentException"))
        assertTrue(text.contains("    at "))
        assertFalse(text.contains("85073100123"))
        assertFalse(text.contains("token abc"))
    }

    @Test
    fun aThrowableWithoutAMessageOfItsOwnLeaksNoLineOfAMultiLineMessage() {
        plant()
        Timber.e(IllegalStateException("refused for insz 85073100123\nsecond line 85073100124"))
        Timber.w(IllegalArgumentException("first line\ntoken abc"), "Update failed")

        val text = text()
        assertFalse(text.contains("85073100123"))
        assertFalse(text.contains("85073100124"))
        assertFalse(text.contains("first line"))
        assertFalse(text.contains("token abc"))
        assertTrue(text.contains("E -: -\n  java.lang.IllegalStateException\n"))
        assertTrue(text.contains("Update failed"))
        assertTrue(text.contains("java.lang.IllegalArgumentException"))
    }

    @Test
    fun aFullFileIsRotatedOnce() {
        plant(maxBytes = 200)
        repeat(20) { Timber.w("line %d of the warnings", it) }

        val current = File(dir, ReleaseLogTree.FILE)
        val previous = File(dir, "${ReleaseLogTree.FILE}.1")
        assertTrue(previous.isFile)
        assertTrue(current.length() <= 200)
        assertTrue(current.readText().contains("line 19 of the warnings"))
        assertEquals(listOf("app.log", "app.log.1"), dir.list()!!.sorted())
    }
}
