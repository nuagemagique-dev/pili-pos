package dev.nuagemagique.pilipos.waiter.payment

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Process
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.edit
import dev.nuagemagique.pilipos.waiter.ui.components.InputGuard
import dev.nuagemagique.pilipos.waiter.ui.components.LocalInputGuard
import dev.nuagemagique.pilipos.waiter.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.waiter.ui.components.SideButton
import dev.nuagemagique.pilipos.waiter.ui.format.formatEuro
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** What the tester picks. [result] is what the "card" did, [told] whether the app gets the answer. */
internal enum class SimulatedEnd(
    val label: String,
    val result: String,
    val told: Boolean,
    val kill: Boolean = false,
) {
    APPROVE("Approuver", "approved", told = true),
    DECLINE("Refuser", "declined", told = true),
    CANCEL("Annuler", "cancelled", told = true),
    LOSE_APPROVED("Approuver, réponse perdue", "approved", told = false),
    LOSE_DECLINED("Refuser, réponse perdue", "declined", told = false),
    KILL("Approuver, puis tuer l’app", "approved", told = false, kill = true),
}

/** The memory of the simulated payment app: the result of each session, as a real one keeps its transactions. */
internal class SimulatorMemory(
    context: Context,
) {
    private val kept = context.getSharedPreferences("simulator", Context.MODE_PRIVATE)

    /** On the disk before the process may end. */
    fun keep(
        session: String,
        reply: Map<String, String>,
    ) = kept.edit(commit = true) { putString(session, reply.entries.joinToString("\n") { "${it.key}=${it.value}" }) }

    fun recall(session: String): Map<String, String> =
        kept
            .getString(session, null)
            ?.lines()
            ?.associate { it.substringBefore('=') to it.substringAfter('=') }
            .orEmpty()
}

/**
 * The payment app of a debug build. It never touches a card. The core launches it like any payment app; a recovery is
 * answered from its memory without asking.
 */
class SimulatorActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val session = intent.getStringExtra("SIM_SESSION").orEmpty()
        if (intent.getStringExtra("SIM_KIND") != "charge") {
            reply(SimulatorMemory(this).recall(session).ifEmpty { mapOf("SIM_RESULT" to "unknown") })
            return
        }
        val amount = intent.getStringExtra("SIM_AMOUNT").orEmpty()
        // A guard of its own: the shared default would remember the last sheet of the app.
        val guard = InputGuard()
        setContent {
            CompositionLocalProvider(LocalInputGuard provides guard) {
                PiliTheme { Choices(amount.toLongOrNull() ?: 0L) { end(session, amount, it) } }
            }
        }
    }

    private fun end(
        session: String,
        amount: String,
        end: SimulatedEnd,
    ) {
        val answer =
            mapOf(
                "SIM_RESULT" to end.result,
                "SIM_REFERENCE" to intent.getStringExtra("SIM_REFERENCE").orEmpty(),
                "SIM_AMOUNT" to amount,
                "SIM_BRAND" to "VISA",
            )
        SimulatorMemory(this).keep(session, answer)
        when {
            end.kill -> Process.killProcess(Process.myPid())
            end.told -> reply(answer)
            else -> finish()
        }
    }

    private fun reply(extras: Map<String, String>) {
        setResult(Activity.RESULT_OK, Intent().apply { extras.forEach { (name, value) -> putExtra(name, value) } })
        finish()
    }
}

@Composable
private fun Choices(
    cents: Long,
    onEnd: (SimulatedEnd) -> Unit,
) {
    val type = PiliTheme.typography
    Column(
        Modifier.fillMaxSize().background(PiliTheme.colors.accentInfo).padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text("SIMULATEUR", style = type.title, color = Color.Black)
        Text(formatEuro(cents), style = type.price.copy(fontSize = 44.sp), color = Color.Black)
        SimulatedEnd.entries.forEach { end ->
            SideButton(
                end.label,
                { onEnd(end) },
                Modifier.fillMaxWidth().testTag("sim_${end.name}"),
                if (end == SimulatedEnd.APPROVE) PiliButtonVariant.Selected else PiliButtonVariant.Secondary,
            )
        }
    }
}
