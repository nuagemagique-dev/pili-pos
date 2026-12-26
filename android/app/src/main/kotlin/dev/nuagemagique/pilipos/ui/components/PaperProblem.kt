package dev.nuagemagique.pilipos.ui.components

import androidx.compose.runtime.Composable
import dev.nuagemagique.pilipos.ui.text.vueText
import uniffi.pos_ffi.PaperOutcome

/**
 * What to tell the operator when a paper did not come out as it should (`paperProblem` of `paperOutcome.ts`): the
 * printer did not take it, or took it and then said it stopped (`printerWarning`: codes, comma separated). Null when
 * there is nothing to say. [text] reads a caption with its variables.
 */
internal inline fun paperProblem(
    paper: PaperOutcome?,
    text: (key: String, vars: Map<String, String>) -> String,
): String? {
    val warning = paper?.printerWarning
    return when {
        paper?.printed == false -> text("paper_not_printed", emptyMap())
        warning == null -> null
        else -> {
            val causes = mutableListOf<String>()
            for (code in warning.split(",")) causes += text(causeKey(code.trim()), emptyMap()).lowercase()
            text("paper_printer_stopped", mapOf("why" to causes.joinToString(", ")))
        }
    }
}

/** The caption key of a code of `printerWarning`. */
internal fun causeKey(code: String): String =
    when (code) {
        "paper_end" -> "printer_paper_out"
        "cover_open" -> "printer_cover_open"
        else -> "paper_printer_error"
    }

/** [paperProblem] in the captions of the screen. Needs `ProvideUiText` above. */
@Suppress("SpreadOperator")
@Composable
internal fun paperProblemText(paper: PaperOutcome?): String? =
    paperProblem(paper) { key, vars -> vueText(key, *vars.toList().toTypedArray()) }
