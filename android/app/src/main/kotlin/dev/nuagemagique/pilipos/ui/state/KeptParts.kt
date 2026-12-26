package dev.nuagemagique.pilipos.ui.state

import android.content.Context
import dagger.Binds
import dagger.Module
import dagger.hilt.InstallIn
import dagger.hilt.android.qualifiers.ApplicationContext
import dagger.hilt.components.SingletonComponent
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import timber.log.Timber
import uniffi.pos_ffi.Order
import uniffi.pos_ffi.OrderStatus
import uniffi.pos_ffi.PaymentMethod
import javax.inject.Inject
import javax.inject.Singleton

/** Where the parts taken by hand and not signed yet are kept, so that a restart of the app does not forget them. */
interface KeptPartsStorage {
    /** Everything kept, by order id. */
    fun read(): Map<Long, HeldParts>

    /** Keeps [held] in place of what its order had; it is on the disk when this returns. */
    fun write(held: HeldParts)

    /** Forgets what order [orderId] had. */
    fun delete(orderId: Long)
}

/**
 * [KeptPartsStorage] in the private preferences file `pili_kept_parts`, one entry per order. Each write is synchronous
 * (`commit`): the customer already paid, so the part must survive a crash right after it. An entry that cannot be read
 * is left out and logged.
 */
@Singleton
class PrefsKeptParts
    @Inject
    constructor(
        @ApplicationContext context: Context,
    ) : KeptPartsStorage {
        private val prefs = context.getSharedPreferences(PREFS_FILE, Context.MODE_PRIVATE)

        override fun read(): Map<Long, HeldParts> =
            prefs.all.values
                .mapNotNull { value -> (value as? String)?.let(::decode) }
                .associateBy { it.orderId }

        override fun write(held: HeldParts) {
            if (!prefs.edit().putString(held.orderId.toString(), encode(held)).commit()) {
                Timber.e("The kept parts of order %d were not written", held.orderId)
            }
        }

        override fun delete(orderId: Long) {
            if (!prefs.edit().remove(orderId.toString()).commit()) {
                Timber.e("The kept parts of order %d were not removed", orderId)
            }
        }

        private fun decode(text: String): HeldParts? =
            try {
                heldPartsOf(JSONObject(text))
            } catch (e: JSONException) {
                Timber.e(e, "Kept parts not readable")
                null
            } catch (e: IllegalArgumentException) {
                Timber.e(e, "Kept parts with an unknown payment method")
                null
            }

        private companion object {
            const val PREFS_FILE = "pili_kept_parts"
        }
    }

@Module
@InstallIn(SingletonComponent::class)
internal interface KeptPartsModule {
    @Binds
    fun storage(prefs: PrefsKeptParts): KeptPartsStorage
}

/**
 * The parts kept for [order]: only while it is open, and only when they were taken for this very order. Order numbers
 * start again in another database, so the time the order was opened must match too.
 */
fun Map<Long, HeldParts>.of(order: Order?): HeldParts? =
    order
        ?.takeIf { it.status == OrderStatus.OPEN }
        ?.let { open -> this[open.id]?.takeIf { it.createdAt.isEmpty() || it.createdAt == open.createdAt } }

/** How many parts are kept for [order]. */
fun Map<Long, HeldParts>.countOf(order: Order?): Int = of(order)?.parts.orEmpty().size

private fun encode(held: HeldParts): String =
    JSONObject()
        .put("order", held.orderId)
        .put("createdAt", held.createdAt)
        .put("parts", JSONArray(held.parts.map(::partJson)))
        .put(
            "eftUnits",
            JSONArray(held.eftUnits.map { (id, units) -> JSONObject().put("payment", id).put("units", unitsJson(units)) }),
        ).toString()

private fun partJson(part: HeldPart): JSONObject =
    JSONObject()
        .put("method", part.method.name)
        .put("cents", part.cents)
        .put("changeCents", part.changeCents)
        .put("givenCents", part.givenCents)
        .putOpt("giftVoucherId", part.giftVoucherId)
        .putOpt("codeMasked", part.codeMasked)
        .put("units", unitsJson(part.units))

private fun unitsJson(units: List<DishUnits>): JSONArray =
    JSONArray(units.map { JSONObject().put("line", it.lineId).put("count", it.count) })

private fun heldPartsOf(json: JSONObject): HeldParts =
    HeldParts(
        orderId = json.getLong("order"),
        parts = json.getJSONArray("parts").objects().map(::partOf),
        eftUnits = json.getJSONArray("eftUnits").objects().associate { it.getLong("payment") to unitsOf(it.getJSONArray("units")) },
        createdAt = json.getString("createdAt"),
    )

private fun partOf(json: JSONObject): HeldPart =
    HeldPart(
        method = PaymentMethod.valueOf(json.getString("method")),
        cents = json.getLong("cents"),
        changeCents = json.getLong("changeCents"),
        giftVoucherId = if (json.has("giftVoucherId")) json.getLong("giftVoucherId") else null,
        codeMasked = if (json.has("codeMasked")) json.getString("codeMasked") else null,
        givenCents = json.getLong("givenCents"),
        units = unitsOf(json.getJSONArray("units")),
    )

private fun unitsOf(json: JSONArray): List<DishUnits> = json.objects().map { DishUnits(it.getLong("line"), it.getInt("count")) }

private fun JSONArray.objects(): List<JSONObject> = List(length()) { getJSONObject(it) }
