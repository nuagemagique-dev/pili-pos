package dev.nuagemagique.pilipos

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** The release build allows clear text to no host; only the debug build opens the loopback for the host mocks. */
class NetworkSecurityConfigTest {
    private fun config(sourceSet: String): String {
        val root = checkNotNull(System.getProperty("piliRepoRoot")) { "piliRepoRoot is not set" }
        return File(root, "android/app/src/$sourceSet/res/xml/network_security_config.xml").readText()
    }

    private fun withoutComments(xml: String): String = xml.replace(Regex("(?s)<!--.*?-->"), "")

    @Test
    fun theMainConfigAllowsNoClearText() {
        val xml = withoutComments(config("main"))
        assertTrue(xml.contains("""<base-config cleartextTrafficPermitted="false" />"""))
        assertFalse(xml.contains("""cleartextTrafficPermitted="true""""))
        assertFalse(xml.contains("127.0.0.1"))
        assertFalse(xml.contains("localhost"))
    }

    @Test
    fun theDebugConfigOpensOnlyTheLoopback() {
        val xml = withoutComments(config("debug"))
        assertTrue(xml.contains("""<base-config cleartextTrafficPermitted="false" />"""))
        assertTrue(xml.contains(">127.0.0.1<"))
        assertTrue(xml.contains(">localhost<"))
    }
}
