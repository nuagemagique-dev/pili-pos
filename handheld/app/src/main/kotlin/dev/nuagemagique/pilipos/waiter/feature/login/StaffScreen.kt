package dev.nuagemagique.pilipos.waiter.feature.login

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nuagemagique.pilipos.waiter.R
import dev.nuagemagique.pilipos.waiter.core.StaffMember
import dev.nuagemagique.pilipos.waiter.core.StaffRole
import dev.nuagemagique.pilipos.waiter.data.LockReason
import dev.nuagemagique.pilipos.waiter.i18n.AppLanguage
import dev.nuagemagique.pilipos.waiter.i18n.Codes
import dev.nuagemagique.pilipos.waiter.i18n.UiText
import dev.nuagemagique.pilipos.waiter.i18n.errorOf
import dev.nuagemagique.pilipos.waiter.i18n.errorText
import dev.nuagemagique.pilipos.waiter.i18n.txt
import dev.nuagemagique.pilipos.waiter.ui.components.Avatar
import dev.nuagemagique.pilipos.waiter.ui.components.CenterState
import dev.nuagemagique.pilipos.waiter.ui.components.CenterText
import dev.nuagemagique.pilipos.waiter.ui.components.LanguageChoice
import dev.nuagemagique.pilipos.waiter.ui.components.Lead
import dev.nuagemagique.pilipos.waiter.ui.components.Screen
import dev.nuagemagique.pilipos.waiter.ui.components.Shell
import dev.nuagemagique.pilipos.waiter.ui.components.Skeleton
import dev.nuagemagique.pilipos.waiter.ui.components.WaiterHeader
import dev.nuagemagique.pilipos.waiter.ui.theme.PiliTheme

private const val GREY_TILES = 6
private const val OFFLINE_ALPHA = 0.4f

/** The first letter of a name, for its circle. */
fun initialOf(name: String): String = name.trim().take(1).uppercase()

/** The word for a role on the till. */
fun roleText(role: StaffRole): UiText =
    UiText(
        when (role) {
            StaffRole.WAITER -> R.string.hh_role_waiter
            StaffRole.CASHIER -> R.string.hh_role_cashier
            StaffRole.ADMIN -> R.string.hh_role_admin
        },
    )

/** Who works here (L1). [online] false keeps the last people, greyed. */
@Composable
fun StaffScreen(
    shell: Shell,
    till: String,
    login: LoginState,
    online: Boolean,
    reason: LockReason?,
    draftTables: List<String>,
    language: AppLanguage,
    onLanguage: (AppLanguage) -> Unit,
    onChoose: (StaffMember) -> Unit,
) {
    Screen(
        shell = shell,
        header = { WaiterHeader(txt(R.string.hh_login_title), subtitle = till, lead = Lead.LOGO, light = shell.light) },
        footer = { LanguageChoice(language, onLanguage) },
    ) {
        Notices(reason, draftTables, login)
        val staff = login.staff
        when {
            staff == null -> GreyStaff()
            staff.isEmpty() -> CenterState { CenterText(txt(R.string.hh_login_empty), quiet = true) }
            else ->
                LazyVerticalGrid(
                    columns = GridCells.Fixed(2),
                    modifier = Modifier.weight(1f).alpha(if (online) 1f else OFFLINE_ALPHA).testTag("staff"),
                    contentPadding = PaddingValues(16.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) { items(staff, key = { it.staffId }) { member -> StaffTile(member, online) { onChoose(member) } } }
        }
    }
}

@Composable
private fun Notices(
    reason: LockReason?,
    draftTables: List<String>,
    login: LoginState,
) {
    val lines =
        listOfNotNull(
            when (reason) {
                is LockReason.Idle -> txt(R.string.hh_login_locked_idle, reason.minutes.toString())
                LockReason.SessionExpired -> txt(errorText(errorOf(Codes.SESSION_EXPIRED)))
                null -> null
            },
            // Offline has its banner.
            login.error?.takeIf { it.code != Codes.OFFLINE }?.let { txt(errorText(it)) },
            draftTables.takeIf { it.isNotEmpty() }?.let { txt(R.string.hh_login_drafts_kept, it.joinToString(", ")) },
        )
    if (lines.isEmpty()) return
    Column(Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp)) {
        lines.forEach { line ->
            Text(line, style = PiliTheme.typography.body.copy(fontSize = 16.sp, lineHeight = 22.sp), color = PiliTheme.colors.textSecondary)
        }
    }
}

@Composable
private fun StaffTile(
    member: StaffMember,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    val colors = PiliTheme.colors
    val type = PiliTheme.typography
    Row(
        Modifier
            .fillMaxWidth()
            .height(88.dp)
            .background(colors.bgSecondary, RoundedCornerShape(PiliTheme.dimens.radiusMd))
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .testTag("staff_${member.staffId}")
            .padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Avatar(initialOf(member.name), 48.dp)
        Column(Modifier.weight(1f)) {
            Text(
                member.name,
                style = type.body.copy(fontSize = 18.sp, lineHeight = 22.sp, fontWeight = type.weightBold),
                color = colors.textPrimary,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Text(txt(roleText(member.role)), style = type.body.copy(fontSize = 14.sp), color = colors.textSecondary, maxLines = 1)
        }
    }
}

@Composable
private fun GreyStaff() {
    Column(Modifier.padding(16.dp).testTag("staff_loading"), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        repeat(GREY_TILES / 2) {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) { repeat(2) { Skeleton(88.dp, Modifier.weight(1f)) } }
        }
    }
}
