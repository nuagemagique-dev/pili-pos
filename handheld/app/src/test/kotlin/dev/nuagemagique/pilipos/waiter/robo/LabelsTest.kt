package dev.nuagemagique.pilipos.waiter.robo

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.text.TextLayoutResult
import androidx.test.core.app.ApplicationProvider
import dev.nuagemagique.pilipos.waiter.Samples
import dev.nuagemagique.pilipos.waiter.core.Phase
import dev.nuagemagique.pilipos.waiter.core.TableView
import dev.nuagemagique.pilipos.waiter.data.AppState
import dev.nuagemagique.pilipos.waiter.data.MenuState
import dev.nuagemagique.pilipos.waiter.data.PlanState
import dev.nuagemagique.pilipos.waiter.data.TableState
import dev.nuagemagique.pilipos.waiter.feature.menu.MenuActions
import dev.nuagemagique.pilipos.waiter.feature.menu.MenuScreen
import dev.nuagemagique.pilipos.waiter.feature.order.DeskState
import dev.nuagemagique.pilipos.waiter.feature.order.OrderActions
import dev.nuagemagique.pilipos.waiter.feature.order.OrderScreen
import dev.nuagemagique.pilipos.waiter.feature.order.OrderUi
import dev.nuagemagique.pilipos.waiter.feature.shell.lightOf
import dev.nuagemagique.pilipos.waiter.feature.tables.TablesScreen
import dev.nuagemagique.pilipos.waiter.i18n.AppLanguage
import dev.nuagemagique.pilipos.waiter.i18n.LocalLanguage
import dev.nuagemagique.pilipos.waiter.i18n.LocalTexts
import dev.nuagemagique.pilipos.waiter.i18n.ResourceTexts
import dev.nuagemagique.pilipos.waiter.ui.components.Shell
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme
import dev.nuagemagique.pilipos.waiter.ui.theme.WaiterDensity
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** At the width of the V3H no label is cut and no word is broken without a hyphen. Texts are measured with Android's fonts. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = android.app.Application::class, qualifiers = "fr-w360dp-h760dp-xhdpi")
class LabelsTest {
    @get:Rule
    val rule = createComposeRule()

    private val app = AppState(phase = Phase.LoggedIn(Samples.mei()), status = Samples.status())
    private val shell = Shell(light = lightOf(app), initial = "M")
    private val menu = MenuState(Samples.menu())
    private val table: TableState
        get() {
            val card = Samples.plan(draftCount = 3).tables.first { it.number == Samples.TABLE }
            val order = Samples.sentOrder()
            val draft = Samples.draft()
            val view = TableView(card, order, draft, order.totalCents + draft.estimateCents, payment = null, stale = false)
            return TableState(Samples.TABLE, Samples.LABEL, view, touchedKey = "6")
        }

    private fun show(content: @Composable () -> Unit) {
        val texts = ResourceTexts(ApplicationProvider.getApplicationContext(), AppLanguage.FR)
        rule.setContent {
            WaiterDensity(WIDTH_PX) {
                CompositionLocalProvider(LocalTexts provides texts, LocalLanguage provides AppLanguage.FR) {
                    PiliTheme(training = false) { content() }
                }
            }
        }
        rule.waitForIdle()
    }

    /** Every text on the screen, as it was laid out. */
    private fun layouts(): List<TextLayoutResult> =
        rule
            .onAllNodes(SemanticsMatcher.keyIsDefined(SemanticsActions.GetTextLayoutResult), useUnmergedTree = true)
            .fetchSemanticsNodes()
            .flatMap { node ->
                mutableListOf<TextLayoutResult>().also {
                    node.config
                        .getOrNull(SemanticsActions.GetTextLayoutResult)
                        ?.action
                        ?.invoke(it)
                }
            }

    private fun TextLayoutResult.ellipsized() = (0 until lineCount).any(::isLineEllipsized)

    /**
     * Text outside its place. Not `hasVisualOverflow`: Compose lays a text out again for the semantics, in the width it
     * was offered instead of the one it took, and then that flag is always set.
     */
    private fun TextLayoutResult.overflows() =
        multiParagraph.didExceedMaxLines ||
            multiParagraph.height > size.height + 1 ||
            (0 until lineCount).any { getLineRight(it) - getLineLeft(it) > size.width + 1 }

    private fun TextLayoutResult.shown() = layoutInput.text.text

    private fun TextLayoutResult.breaksAWord(): Boolean {
        val text = shown()
        return (1 until lineCount).map(::getLineStart).any { at ->
            text[at - 1].isLetterOrDigit() && text[at].isLetterOrDigit() && !Character.isIdeographic(text[at].code)
        }
    }

    /** No text is broken or cut off without a sign, and each of [whole] is there from its first to its last letter. */
    private fun assertReadable(vararg whole: String) {
        val all = layouts()
        assertTrue("texts found", all.size > whole.size)
        assertEquals("broken words", emptyList<String>(), all.filter { it.breaksAWord() }.map { it.shown() })
        val cut = all.filter { it.overflows() && !it.ellipsized() }
        assertEquals("cut without an ellipsis", emptyList<String>(), cut.map { it.shown() })
        val complete = all.filterNot { it.overflows() || it.ellipsized() }.map { it.shown().replace("-\n", "") }
        assertEquals("not shown whole", emptyList<String>(), whole.filterNot { it in complete })
    }

    @Test
    fun `the categories, products and buttons of the menu`() {
        show { MenuScreen(shell, menu, table, 4, MenuActions()) }
        assertReadable(
            "Accompagnement",
            "California",
            "Spring roll",
            "Plateaux",
            "Chirashi",
            "Cheese concombre",
            "Concombre sésame",
            "Épuisé",
            "Commande",
            "Vérifier · 3 art.",
        )
    }

    @Test
    fun `the tags and zones of the tables, and the whole logo`() {
        show { TablesScreen(shell, PlanState(Samples.plan(3)), null, {}, {}, {}) }
        assertReadable("Addition", "Sur le POS", "À vérifier", "À envoyer", "Toutes", "A · Salle", "B · Terrasse")
        val logo = rule.onNodeWithTag("logo", useUnmergedTree = true).fetchSemanticsNode()
        assertTrue("the logo has a size", logo.size.width > 0 && logo.size.height > 0)
        assertEquals("nothing cuts the logo", logo.size.width.toFloat(), logo.boundsInRoot.width, 1f)
        assertEquals("nothing cuts the logo", logo.size.height.toFloat(), logo.boundsInRoot.height, 1f)
    }

    @Test
    fun `the buttons of the order`() {
        show { OrderScreen(shell, OrderUi(table, menu, DeskState(), true, false, Samples.status().provider), OrderActions()) }
        assertReadable("Supprimer", "Note", "Ajouter", "Envoyer · 3 art.", "Tout retirer")
    }

    private companion object {
        const val WIDTH_PX = 720
    }
}
