package dev.nuagemagique.pilipos.handheld

import dagger.hilt.EntryPoint
import dagger.hilt.InstallIn
import dagger.hilt.components.SingletonComponent
import dev.nuagemagique.pilipos.di.ApplicationScope
import dev.nuagemagique.pilipos.engine.EngineGateway
import dev.nuagemagique.pilipos.engine.EngineHelpers
import dev.nuagemagique.pilipos.i18n.MessageCatalog
import dev.nuagemagique.pilipos.ui.feedback.ErrorPresenter
import dev.nuagemagique.pilipos.ui.state.PosSettingsStore
import dev.nuagemagique.pilipos.ui.state.SessionStore
import kotlinx.coroutines.CoroutineScope

/** What the waiter handhelds page reads from the Hilt graph (PD205: no Hilt view model factory). */
@EntryPoint
@InstallIn(SingletonComponent::class)
internal interface HandheldFeatureEntryPoint {
    /** The handheld administration of the engine. */
    fun admins(): HandheldAdmins

    /** The engine itself: a payment without an answer is settled there. */
    fun gateway(): EngineGateway

    /** The QR matrix of the pairing code. */
    fun helpers(): EngineHelpers

    /** Whether a manager is logged in. */
    fun session(): SessionStore

    /** The language of the refusals. */
    fun settings(): PosSettingsStore

    /** The text of a refusal of the engine. */
    fun errors(): ErrorPresenter

    /** The texts of the page's own refusals. */
    fun catalog(): MessageCatalog

    /** Where the pairing code is given up when the page is left. */
    @ApplicationScope
    fun scope(): CoroutineScope
}
