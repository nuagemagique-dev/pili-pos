package dev.nuagemagique.pilipos.waiter

import dev.nuagemagique.pilipos.waiter.core.AppLaunch
import dev.nuagemagique.pilipos.waiter.core.DraftLine
import dev.nuagemagique.pilipos.waiter.core.DraftState
import dev.nuagemagique.pilipos.waiter.core.DraftView
import dev.nuagemagique.pilipos.waiter.core.ErrorView
import dev.nuagemagique.pilipos.waiter.core.MenuCategory
import dev.nuagemagique.pilipos.waiter.core.MenuProduct
import dev.nuagemagique.pilipos.waiter.core.MenuView
import dev.nuagemagique.pilipos.waiter.core.Names
import dev.nuagemagique.pilipos.waiter.core.OptionGroup
import dev.nuagemagique.pilipos.waiter.core.OptionItem
import dev.nuagemagique.pilipos.waiter.core.OrderLineView
import dev.nuagemagique.pilipos.waiter.core.OrderView
import dev.nuagemagique.pilipos.waiter.core.PaymentStep
import dev.nuagemagique.pilipos.waiter.core.PaymentView
import dev.nuagemagique.pilipos.waiter.core.PrintJob
import dev.nuagemagique.pilipos.waiter.core.PrintKind
import dev.nuagemagique.pilipos.waiter.core.PrintState
import dev.nuagemagique.pilipos.waiter.core.Provider
import dev.nuagemagique.pilipos.waiter.core.StaffMember
import dev.nuagemagique.pilipos.waiter.core.StaffRole
import dev.nuagemagique.pilipos.waiter.core.StatusView
import dev.nuagemagique.pilipos.waiter.core.TableBusy
import dev.nuagemagique.pilipos.waiter.core.TableCard
import dev.nuagemagique.pilipos.waiter.core.TablesView
import dev.nuagemagique.pilipos.waiter.core.UserView
import dev.nuagemagique.pilipos.waiter.core.Zone
import dev.nuagemagique.pilipos.waiter.payment.SimulatorAction
import java.time.OffsetDateTime
import java.time.temporal.ChronoUnit

/** The data of the mock-ups (docs/internal/design/waiter-handheld/mockups): the same table A-12, menu and people. */
@Suppress("TooManyFunctions")
object Samples {
    const val TILL = "Tokyo Sushi Bar"
    const val TABLE = 12
    const val LABEL = "A-12"
    const val ORDER = 4012L
    const val TOTAL = 4130L

    fun error(
        code: String,
        vararg params: Pair<String, String>,
    ) = ErrorView(code, params.toMap())

    fun names(
        fr: String,
        zh: String? = null,
    ) = Names(fr, fr, zh)

    fun staff(): List<StaffMember> =
        listOf(
            StaffMember("1", "Mei", StaffRole.CASHIER),
            StaffMember("2", "Ahmed", StaffRole.CASHIER),
            StaffMember("3", "Lin", StaffRole.WAITER),
            StaffMember("4", "Sofie", StaffRole.CASHIER),
            StaffMember("5", "Wei", StaffRole.ADMIN),
        )

    fun mei() = UserView("Mei", StaffRole.CASHIER, canCharge = true, idleLockSeconds = 300u)

    fun status(provider: Provider = Provider.WORLDLINE_TAP) =
        StatusView(TILL, "Terrasse 1", "VC23446L70128", training = false, fdmConnected = true, provider, acceptUnvalidated = false)

    @Suppress("LongParameterList")
    private fun card(
        number: Int,
        zone: String,
        initial: String? = null,
        cents: Long = 0,
        minutes: Long = 0,
        busy: TableBusy? = null,
    ) = TableCard(
        number = number,
        label = "$zone-$number",
        zone = zone,
        orderId = if (cents > 0) ORDER - TABLE + number else null,
        totalCents = cents,
        lineCount = if (cents > 0) 3 else 0,
        openedAt =
            OffsetDateTime
                .now()
                .minus(minutes, ChronoUnit.MINUTES)
                .toString()
                .takeIf { cents > 0 },
        openedByInitial = initial,
        preBillPrinted = false,
        busy = busy,
        draftCount = 0u,
    )

    fun plan(draftCount: Int = 0) =
        TablesView(
            tablesRev = "1",
            zones = listOf(Zone("A", "Salle"), Zone("B", "Terrasse")),
            tables =
                listOf(
                    card(1, "A"),
                    card(2, "A", "A", 6240, 51),
                    card(3, "A", "M", 2380, 12),
                    card(4, "A"),
                    card(5, "A", "M", 11860, 80).copy(preBillPrinted = true),
                    card(6, "A"),
                    card(7, "A"),
                    card(8, "A", "A", 4380, 20, TableBusy.ON_TILL),
                    card(9, "A", "L", 3150, 40, TableBusy.PAYMENT_UNKNOWN),
                    card(10, "A"),
                    card(11, "A"),
                    card(TABLE, "A", "M", 2840, 25).copy(draftCount = draftCount.toUInt()),
                    card(21, "B", "L", 1760, 8),
                    card(22, "B"),
                    card(23, "B", "A", 7430, 64),
                    card(24, "B"),
                    card(25, "B"),
                    card(26, "B"),
                ),
            staleSince = null,
        )

    private val makis =
        listOf(
            "Avocat" to 420L,
            "Radis japonais" to 420L,
            "Concombre sésame" to 420L,
            "Surimi" to 430L,
            "Cheese concombre" to 450L,
            "Saumon" to 470L,
            "Saumon spicy" to 480L,
            "Cheese avocat" to 480L,
            "Thon cuit spicy" to 500L,
            "Mangue" to 480L,
            "Ciboulette cheese" to 500L,
            "Thon" to 520L,
            "Dorade mangue" to 550L,
            "Tempura crevette" to 550L,
        )

    private fun category(
        id: Long,
        name: String,
        color: String,
        products: List<MenuProduct> = emptyList(),
    ) = MenuCategory(id, names(name), color, products)

    private fun product(
        id: Long,
        name: String,
        code: String,
        cents: Long,
        groups: List<OptionGroup> = emptyList(),
    ) = MenuProduct(id, names(name), code, cents, soldOut = false, groups = groups)

    /** Product 200 needs a sauce and takes up to two extras. */
    val sauce =
        OptionGroup(1, names("Sauce"), 1, 1, listOf(OptionItem(11, names("Soja salée"), 0), OptionItem(12, names("Soja sucrée"), 0)))
    val extras =
        OptionGroup(2, names("Suppléments"), 0, 2, listOf(OptionItem(21, names("Gingembre"), 50), OptionItem(22, names("Avocat"), 150)))

    fun menu() =
        MenuView(
            menuRev = "1",
            categories =
                listOf(
                    category(4, "Maki", "#F1C40F", makis.mapIndexed { i, (name, cents) -> maki(i, name, cents) }),
                    category(1, "Plateaux", "#E74C3C"),
                    category(2, "Bento", "#E67E22", listOf(product(200, "Bento saumon grillé", "B3", 1690, listOf(extras, sauce)))),
                    category(3, "Sushi", "#F39C12", listOf(product(105, "Saumon", "S5", 200), product(111, "Saumon cheese", "S11", 230))),
                    category(5, "Gunkan", "#2ECC71"),
                    category(6, "Spring roll", "#27AE60"),
                    category(7, "California", "#1ABC9C", listOf(product(304, "Saumon mangue", "C4", 580))),
                    category(8, "Accompagnement", "#16A085", listOf(product(403, "Edamame", "K3", 350))),
                    category(9, "Boisson", "#3498DB", listOf(product(509, "Bière Asahi", "D9", 390))),
                    category(10, "Chirashi", "#9B59B6", listOf(product(601, "Chirashi saumon avocat", "H1", 1480))),
                ),
            quickNotes = listOf(names("Sans wasabi"), names("Sans gingembre"), names("Allergie"), names("À emporter")),
            stale = false,
        )

    private fun maki(
        index: Int,
        name: String,
        cents: Long,
    ) = product(index + 1L, name, "M${index + 1}", cents).copy(soldOut = name == "Mangue")

    fun product(id: Long): MenuProduct = menu().categories.flatMap { it.products }.first { it.id == id }

    fun draftLine(
        key: String,
        product: MenuProduct,
        quantity: Int,
        note: String? = null,
    ) = DraftLine(
        key = key,
        productId = product.id,
        names = product.names,
        code = product.code,
        category =
            menu()
                .categories
                .first { c -> c.products.any { it.id == product.id } }
                .names,
        quantity = quantity,
        optionIds = emptyList(),
        options = emptyList(),
        note = note,
        totalCents = product.priceCents * quantity,
        soldOut = false,
    )

    fun emptyDraft() = DraftView(TABLE, emptyList(), 0, DraftState.EDITING)

    fun draft(state: DraftState = DraftState.EDITING) =
        DraftView(TABLE, listOf(draftLine("6", product(6), 2, "Sans wasabi"), draftLine("403", product(403), 1)), 1290, state)

    private val sent =
        listOf(
            OrderLineView(1, 601, "Chirashi saumon avocat", 1, emptyList(), null, 1480),
            OrderLineView(2, 304, "Saumon mangue", 1, emptyList(), null, 580),
            OrderLineView(3, 509, "Bière Asahi", 2, emptyList(), null, 780),
        )

    fun order(lines: List<OrderLineView>): OrderView {
        val total = lines.sumOf { it.totalCents }
        return OrderView(ORDER, TABLE, LABEL, lines, total, 0, total, unregistered = false)
    }

    fun sentOrder() = order(sent)

    fun fullOrder() =
        order(
            sent +
                OrderLineView(4, 6, "Saumon", 2, emptyList(), "Sans wasabi", 940) +
                OrderLineView(5, 403, "Edamame", 1, emptyList(), null, 350),
        )

    fun payment(
        step: PaymentStep,
        reference: String = "PAY-1",
        cents: Long = TOTAL,
        message: ErrorView? = null,
    ) = PaymentView(reference, TABLE, ORDER, cents, step, message, ticketJob = null)

    fun launch(
        kind: String,
        reference: String,
    ) = AppLaunch(
        action = checkNotNull(SimulatorAction),
        `package` = null,
        extras = mapOf("SIM_SESSION" to "S-$reference", "SIM_KIND" to kind, "SIM_REFERENCE" to reference, "SIM_AMOUNT" to "$TOTAL"),
    )

    fun job(
        id: String,
        kind: PrintKind,
        state: PrintState,
    ) = PrintJob(id, kind, byteArrayOf(0x1B, 0x40), state, LABEL, TOTAL, kitchenSlip = null)
}
