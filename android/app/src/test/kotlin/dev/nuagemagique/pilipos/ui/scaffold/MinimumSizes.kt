package dev.nuagemagique.pilipos.ui.scaffold

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import org.junit.Assert.assertTrue

private const val MIN_SP = 18f
private const val MIN_TOUCH = 56f

/** Half a dp for the rounding of the measures. */
private const val ROUNDING = 0.5f

/**
 * The owner's minimums (2026-12-26) on what is drawn under [tag]: every text of 18 sp or more and never shortened, every
 * control of 56 dp or more both ways, but the dimmed screen behind a dialog.
 */
internal fun ComposeTestRule.assertMinimumSizes(tag: String) {
    val inside = hasAnyAncestor(hasTestTag(tag)) or hasTestTag(tag)
    val texts =
        onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.GetTextLayoutResult) and inside, useUnmergedTree = true)
            .fetchSemanticsNodes()
            .flatMap { node ->
                mutableListOf<TextLayoutResult>().also { node.config[SemanticsActions.GetTextLayoutResult].action?.invoke(it) }
            }
    assertTrue("no text under $tag", texts.isNotEmpty())
    texts.forEach { layout ->
        val text = layout.layoutInput.text.text
        assertTrue("« $text » is too small", layout.layoutInput.style.fontSize.value >= MIN_SP)
        assertTrue("« $text » is cut", (0 until layout.lineCount).none(layout::isLineEllipsized))
    }
    val controls = onAllNodes(hasClickAction() and inside and !hasTestTag("pili_dialog_scrim"))
    val count = controls.fetchSemanticsNodes().size
    assertTrue("nothing to tap under $tag", count > 0)
    repeat(count) {
        val box = controls[it].getUnclippedBoundsInRoot()
        assertTrue("${box.width} x ${box.height}", minOf(box.width.value, box.height.value) >= MIN_TOUCH - ROUNDING)
    }
}
