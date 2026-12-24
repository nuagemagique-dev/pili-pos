package dev.nuagemagique.pilipos.waiter.payment

/** The action of `Simulator` in `crates/pos-softpos`: [SimulatorActivity] answers it, in debug builds only. */
@Suppress("MayBeConst") // Null in a release: a value of the same shape in both.
internal val SimulatorAction: String? = "dev.nuagemagique.pilipos.waiter.SIMULATE_PAYMENT"
