package dev.nuagemagique.pilipos.waiter.ui.components

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.withStyle
import dev.nuagemagique.pilipos.waiter.core.Names
import dev.nuagemagique.pilipos.waiter.i18n.AppLanguage
import dev.nuagemagique.pilipos.waiter.i18n.shown

private const val SEPARATOR = " · "

/** The line under a product name: code, category, options, and the kitchen note in [noteColor]. */
@Suppress("LongParameterList")
fun productDetail(
    code: String?,
    category: String?,
    options: List<String>,
    note: String?,
    figures: FontFamily,
    noteColor: Color,
): AnnotatedString =
    buildAnnotatedString {
        fun part(add: AnnotatedString.Builder.() -> Unit) {
            if (length > 0) append(SEPARATOR)
            add()
        }
        if (!code.isNullOrBlank()) part { withStyle(SpanStyle(fontFamily = figures)) { append(code) } }
        if (category != null) part { append(category) }
        // The same option twice reads "2× Edamame".
        options.groupingBy { it }.eachCount().forEach { (name, times) -> part { append(if (times > 1) "$times× $name" else name) } }
        if (!note.isNullOrBlank()) part { withStyle(SpanStyle(color = noteColor)) { append(note) } }
    }

/** The category to show next to [name]; null when the name starts with it already (UX section 1, "Product"). */
fun lineCategory(
    name: Names,
    category: Names?,
    language: AppLanguage,
): String? = category?.shown(language)?.takeUnless { name.shown(language).startsWith(it, ignoreCase = true) }
