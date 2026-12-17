package dev.burrow.runtime

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SessionFreezerTest {
    private val calls = mutableListOf<String>()
    private val log = mutableListOf<String>()

    private fun TestScope.freezer(delay: Long = 300_000L) = SessionFreezer(
        backgroundScope, delay,
        freeze = { calls += "freeze"; 19 },
        thaw = { calls += "thaw"; 19 },
        log = { log += it },
    )

    @Test
    fun hiddenForTheDelayFreezesAndVisibleThaws() = runTest {
        val f = freezer()
        f.sessionRunning(true)
        f.visible(false)
        advanceTimeBy(299_999); runCurrent()
        assertEquals(emptyList<String>(), calls)
        advanceTimeBy(2); runCurrent()
        assertEquals(listOf("freeze"), calls)
        assertTrue(f.frozen)
        f.visible(true); runCurrent()
        assertEquals(listOf("freeze", "thaw"), calls)
        assertFalse(f.frozen)
        assertTrue(log.any { "frozen after 5.0 min hidden (19 guest processes stopped)" in it })
    }

    @Test
    fun returningBeforeTheDelayNeitherFreezesNorThaws() = runTest {
        val f = freezer()
        f.sessionRunning(true)
        f.visible(false)
        advanceTimeBy(100_000); runCurrent()
        f.visible(true)
        advanceTimeBy(600_000); runCurrent()
        assertEquals(emptyList<String>(), calls)
    }

    @Test
    fun stopThawsAFrozenSessionFirst() = runTest {
        val f = freezer()
        f.sessionRunning(true)
        f.visible(false)
        advanceTimeBy(300_001); runCurrent()
        f.beforeStop(); runCurrent()
        assertEquals(listOf("freeze", "thaw"), calls)
        // Still hidden: no second freeze while it logs out.
        advanceTimeBy(600_000); runCurrent()
        assertEquals(listOf("freeze", "thaw"), calls)
    }

    @Test
    fun noSessionNoFreeze() = runTest {
        val f = freezer()
        f.visible(false)
        advanceTimeBy(600_000); runCurrent()
        assertEquals(emptyList<String>(), calls)
        // A session that starts while hidden (the desktop opened, then left at once) is frozen too.
        f.sessionRunning(true)
        advanceTimeBy(300_001); runCurrent()
        assertEquals(listOf("freeze"), calls)
    }

    @Test
    fun aReturnDuringAFreezeEndsThawed() = runTest {
        var gate: kotlinx.coroutines.CompletableDeferred<Unit>? = kotlinx.coroutines.CompletableDeferred()
        val f = SessionFreezer(
            backgroundScope, 1_000L,
            freeze = { calls += "freeze"; gate?.await(); 3 },
            thaw = { calls += "thaw"; 3 },
            log = { log += it },
        )
        f.sessionRunning(true)
        f.visible(false)
        advanceTimeBy(1_001); runCurrent()
        assertEquals(listOf("freeze"), calls)
        f.visible(true); runCurrent()   // the freeze is still running
        gate!!.complete(Unit); gate = null
        runCurrent()
        assertEquals(listOf("freeze", "thaw"), calls)
        assertFalse(f.frozen)
    }

    @Test
    fun anEndedSessionIsNotThawed() = runTest {
        val f = freezer()
        f.sessionRunning(true)
        f.visible(false)
        advanceTimeBy(300_001); runCurrent()
        f.sessionRunning(false)
        f.visible(true); runCurrent()
        assertEquals(listOf("freeze"), calls)
    }
}
