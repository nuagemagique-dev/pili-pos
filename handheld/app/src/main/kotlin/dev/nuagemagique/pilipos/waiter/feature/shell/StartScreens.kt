package dev.nuagemagique.pilipos.waiter.feature.shell

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ErrorOutline
import androidx.compose.material.icons.outlined.SystemUpdate
import androidx.compose.runtime.Composable
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.ErrorView
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.CenterState
import dev.nuagemagique.pilipos.waiter.ui.components.CenterText
import dev.nuagemagique.pilipos.waiter.ui.components.CenterTitle
import dev.nuagemagique.pilipos.waiter.ui.components.IconDisc
import dev.nuagemagique.pilipos.waiter.ui.components.Lead
import dev.nuagemagique.pilipos.waiter.ui.components.Screen
import dev.nuagemagique.pilipos.waiter.ui.components.Shell
import dev.nuagemagique.pilipos.waiter.ui.components.Spinner
import dev.nuagemagique.pilipos.waiter.ui.components.WaiterHeader
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

/** The core opens, a moment. */
@Composable
fun OpeningScreen() = Plain { Spinner() }

/** The device cannot keep anything: no order or payment may start. */
@Composable
fun BrokenScreen(error: ErrorView) =
    Plain {
        IconDisc(Icons.Outlined.ErrorOutline, PiliTheme.colors.accentDanger)
        CenterText(txt(errorText(error)))
    }

/** The till speaks a newer language. No button: only a new version helps. */
@Composable
fun UpdateScreen() =
    Plain {
        IconDisc(Icons.Outlined.SystemUpdate, PiliTheme.colors.accentWarning)
        CenterTitle(txt(R.string.hh_update_title))
        CenterText(txt(R.string.hh_update_text))
    }

@Composable
private fun Plain(content: @Composable () -> Unit) =
    Screen(Shell(), header = { WaiterHeader(txt(R.string.hh_app_name), lead = Lead.LOGO) }) { CenterState { content() } }
