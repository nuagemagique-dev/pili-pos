package dev.nuagemagique.pilipos.ui.scaffold

import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.components.SingletonComponent
import dev.nuagemagique.pilipos.engine.EngineGateway
import dev.nuagemagique.pilipos.i18n.MessageCatalog
import dev.nuagemagique.pilipos.ui.fdm.FdmStore
import dev.nuagemagique.pilipos.ui.feedback.ErrorPresenter
import dev.nuagemagique.pilipos.ui.feedback.ToastStore
import dev.nuagemagique.pilipos.ui.state.EftStore
import dev.nuagemagique.pilipos.ui.state.ForgottenShiftStore
import dev.nuagemagique.pilipos.ui.state.IntegrationsStore
import dev.nuagemagique.pilipos.ui.state.LessonStore
import dev.nuagemagique.pilipos.ui.state.OrderStore
import dev.nuagemagique.pilipos.ui.state.PosSettingsStore
import dev.nuagemagique.pilipos.ui.state.SessionStore
import dev.nuagemagique.pilipos.ui.state.WebshopOrdersStore

/**
 * What the staff scaffold reads from the Hilt graph (PD205: no Hilt view model factory, the foundation tests host
 * the screens in a plain activity). [PosScaffold] builds [HeaderViewModel] from these with `viewModel { }`.
 */
@Suppress("TooManyFunctions") // One accessor per store the scaffold reads.
@EntryPoint
@InstallIn(SingletonComponent::class)
internal interface ScaffoldEntryPoint {
    /** Who is logged in, and the lock. */
    fun session(): SessionStore

    /** The language and the training mode. */
    fun settings(): PosSettingsStore

    /** The HubRise switch: the online orders button and light only show while it is visible. */
    fun integrations(): IntegrationsStore

    /** The order being taken: the table number, the leave guard, the new takeaway. */
    fun order(): OrderStore

    /** The lesson in progress and its banner. */
    fun lesson(): LessonStore

    /** The question about a forgotten end of shift, after a login. */
    fun forgottenShift(): ForgottenShiftStore

    /** The FDM health: the light and the blocking veil. */
    fun fdm(): FdmStore

    /** The linked card terminal: the header light is checked again when a payment starts or ends. */
    fun eft(): EftStore

    /** The pending online orders for the badge. */
    fun webshop(): WebshopOrdersStore

    /** The only way to call the engine. */
    fun gateway(): EngineGateway

    /** The text of a refusal. */
    fun errors(): ErrorPresenter

    /** The toasts. */
    fun toasts(): ToastStore

    /** The Vue texts. */
    fun catalog(): MessageCatalog
}
