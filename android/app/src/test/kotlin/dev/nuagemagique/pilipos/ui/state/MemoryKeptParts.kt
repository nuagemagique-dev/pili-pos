package dev.nuagemagique.pilipos.ui.state

/** The kept parts in memory: hand the same one to a second [OrderStore] for a restart of the app. */
internal class MemoryKeptParts : KeptPartsStorage {
    val kept = mutableMapOf<Long, HeldParts>()

    override fun read(): Map<Long, HeldParts> = kept.toMap()

    override fun write(held: HeldParts) {
        kept[held.orderId] = held
    }

    override fun delete(orderId: Long) {
        kept.remove(orderId)
    }
}
