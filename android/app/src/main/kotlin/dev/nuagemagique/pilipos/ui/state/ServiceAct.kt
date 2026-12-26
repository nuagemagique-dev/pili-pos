package dev.nuagemagique.pilipos.ui.state

/** Something the staff really did on the till ([OrderStore.acts]): the exercises of the lesson, in its order. */
enum class ServiceAct {
    /** A table's new dishes were registered and went to the kitchen. */
    TABLE_SENT,

    /** A line got a note for the kitchen. */
    NOTE_WRITTEN,

    /** A dish the kitchen already had was taken off. */
    SENT_DISH_REMOVED,

    /** A takeaway of the till was sold. */
    TAKEAWAY_SOLD,

    /** A bill was paid in several parts, or one person's part on its own ticket. */
    PAID_SEPARATELY,
}
