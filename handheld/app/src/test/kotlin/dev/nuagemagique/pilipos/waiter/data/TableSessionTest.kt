package dev.nuagemagique.pilipos.waiter.data

import dev.nuagemagique.pilipos.waiter.Rig
import dev.nuagemagique.pilipos.waiter.Samples
import dev.nuagemagique.pilipos.waiter.core.NewLine
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import org.junit.Assert.assertEquals
import org.junit.Test

class TableSessionTest {
    private val rig = Rig().begin()
    private val scope = CoroutineScope(rig.dispatcher)
    private val session = TableSession(rig.store, rig.plan, scope)
    private val estimate get() = checkNotNull(session.table.value.view).tableEstimateCents
    private val sent = Samples.sentOrder().totalCents

    @Test
    fun `the estimate of the table follows its draft`() {
        session.open(Samples.TABLE)
        rig.settle()
        assertEquals(sent, estimate)
        scope.launch { session.edit { client, table -> client.draftAdd(table, NewLine(403, 2, emptyList(), null)) } }
        rig.settle()
        assertEquals(sent + 700, estimate)
        scope.launch { session.clear() }
        rig.settle()
        assertEquals(sent, estimate)
    }
}
