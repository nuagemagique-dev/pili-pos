package dev.nuagemagique.pilipos.waiter.feature.ticket

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ReceiptLong
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Print
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.PrintJob
import dev.nuagemagique.pilipos.waiter.core.PrintKind
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.printer.TicketState
import dev.nuagemagique.pilipos.waiter.ui.components.BackPress
import dev.nuagemagique.pilipos.waiter.ui.components.BigAmount
import dev.nuagemagique.pilipos.waiter.ui.components.CenterState
import dev.nuagemagique.pilipos.waiter.ui.components.CenterText
import dev.nuagemagique.pilipos.waiter.ui.components.CenterTitle
import dev.nuagemagique.pilipos.waiter.ui.components.IconDisc
import dev.nuagemagique.pilipos.waiter.ui.components.MainButton
import dev.nuagemagique.pilipos.waiter.ui.components.PiliButtonVariant
import dev.nuagemagique.pilipos.waiter.ui.components.Screen
import dev.nuagemagique.pilipos.waiter.ui.components.Shell
import dev.nuagemagique.pilipos.waiter.ui.components.SideButton
import dev.nuagemagique.pilipos.waiter.ui.components.Spinner
import dev.nuagemagique.pilipos.waiter.ui.components.WaiterHeader
import dev.nuagemagique.pilipos.waiter.ui.format.formatEuro
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** A document being printed: the VAT ticket after a payment (K1, K2) or the bill (A1). */
@Composable
fun TicketScreen(
    shell: Shell,
    ticket: TicketState,
    onPrint: () -> Unit,
    onLeave: () -> Unit,
) {
    BackPress { if (!ticket.printing) onLeave() }
    Screen(
        shell = shell,
        header = { WaiterHeader(txt(R.string.hh_table, ticket.label), light = shell.light) },
        footer =
            when {
                ticket.problem != null -> (
                    {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            SideButton(txt(R.string.hh_ticket_later), onLeave, Modifier.weight(1f).testTag("later"), tall = true)
                            MainButton(txt(R.string.hh_ticket_print), onPrint, Modifier.weight(1f).testTag("print"))
                        }
                    }
                )
                ticket.printed -> ({ SideButton(txt(R.string.hh_ticket_finish), onLeave, Modifier.fillMaxWidth().testTag("finish")) })
                else -> null
            },
    ) { CenterState { TicketContent(ticket) } }
}

@Composable
private fun TicketContent(ticket: TicketState) {
    val bill = ticket.kind == PrintKind.PRE_BILL
    val amount = formatEuro(ticket.amountCents)
    val problem = ticket.problem
    when {
        problem != null -> {
            IconDisc(Icons.Outlined.Print, PiliTheme.colors.accentWarning)
            CenterTitle(txt(if (bill) R.string.hh_order_pre_bill else R.string.hh_ticket_not_printed))
            CenterText(txt(errorText(problem)))
            CenterText(if (bill) amount else "${txt(R.string.hh_ticket_paid)} · $amount", quiet = true)
        }
        bill -> {
            Spinner()
            CenterTitle(txt(R.string.hh_bill_printing))
            CenterText("${txt(R.string.hh_table, ticket.label)} · $amount", quiet = true)
        }
        else -> {
            IconDisc(Icons.Outlined.Check, PiliTheme.colors.accentSuccess)
            CenterTitle(txt(R.string.hh_ticket_paid), 30.sp)
            BigAmount(ticket.amountCents)
            if (ticket.printing) CenterText(txt(R.string.hh_ticket_printing))
            if (ticket.printed && ticket.jobId != null) CenterText(txt(R.string.hh_ticket_done))
        }
    }
}

/** The print was cut short (K3): two answers of the same weight, no way round, no default. */
@Composable
fun UnsureScreen(
    shell: Shell,
    job: PrintJob,
    onAnswer: (Boolean) -> Unit,
) {
    BackPress { }
    Screen(
        shell = shell,
        header = { WaiterHeader(txt(R.string.hh_table, job.tableLabel), light = shell.light) },
        footer = {
            SideButton(
                txt(R.string.hh_ticket_unsure_no),
                { onAnswer(false) },
                Modifier.fillMaxWidth().testTag("unsure_no"),
                PiliButtonVariant.Outline,
            )
            SideButton(
                txt(R.string.hh_ticket_unsure_yes),
                { onAnswer(true) },
                Modifier.fillMaxWidth().testTag("unsure_yes"),
                PiliButtonVariant.Outline,
            )
        },
    ) {
        val bill = job.kind == PrintKind.PRE_BILL
        CenterState {
            IconDisc(Icons.AutoMirrored.Outlined.ReceiptLong, PiliTheme.colors.accentWarning)
            CenterTitle(txt(if (bill) R.string.hh_ticket_unsure_bill_title else R.string.hh_ticket_unsure_title))
            CenterText(txt(R.string.hh_ticket_unsure))
            CenterText("${txt(R.string.hh_table, job.tableLabel)} · ${formatEuro(job.amountCents)}", quiet = true)
        }
    }
}
