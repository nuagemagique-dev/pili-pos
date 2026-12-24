package dev.nuagemagique.pilipos.waiter.i18n

import android.content.Context
import android.content.res.Configuration
import android.content.res.Resources
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import dev.nuagemagique.pilipos.waiter.core.Names

/** A text chosen by a store or a view model and read later in the language of the screen. */
@Immutable
data class UiText(
    @param:StringRes val id: Int,
    val args: List<String> = emptyList(),
) {
    constructor(
        @StringRes id: Int,
        vararg args: String,
    ) : this(id, args.toList())
}

/** The texts of one language. */
fun interface TextCatalog {
    fun text(
        @StringRes id: Int,
        args: List<String>,
    ): String
}

/** The string resources of [language], whatever the language of Android. */
class ResourceTexts(
    context: Context,
    language: AppLanguage,
) : TextCatalog {
    private val resources: Resources =
        context
            .createConfigurationContext(Configuration(context.resources.configuration).apply { setLocale(language.locale) })
            .resources

    @Suppress("SpreadOperator") // At most four short texts.
    override fun text(
        id: Int,
        args: List<String>,
    ): String = resources.getString(id, *args.toTypedArray())
}

/** The texts of the current screen. */
val LocalTexts = staticCompositionLocalOf<TextCatalog> { error("no texts") }

/** The language of the current screen. */
val LocalLanguage = staticCompositionLocalOf { AppLanguage.FR }

/** The text [id] in the language of the screen. */
@Composable
@ReadOnlyComposable
fun txt(
    @StringRes id: Int,
    vararg args: String,
): String = LocalTexts.current.text(id, args.toList())

/** [text] in the language of the screen. */
@Composable
@ReadOnlyComposable
fun txt(text: UiText): String = LocalTexts.current.text(text.id, text.args)

/** The name to read: Chinese when the screen is Chinese and the menu has it, else the text of the till. */
fun Names.shown(language: AppLanguage): String = if (language == AppLanguage.ZH) zh ?: name else name

/** [shown] in the language of the screen. */
@Composable
@ReadOnlyComposable
fun Names.shown(): String = shown(LocalLanguage.current)
