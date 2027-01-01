package com.photon.remote.viewmodel

import com.photon.remote.data.model.MacroStep
import com.photon.remote.ui.macro.MacroExecState
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MacroExecutionControllerTest {
    private fun steps(vararg ids: Long) = ids.map { MacroStep(1, it, 0) }

    @Test
    fun successfulMacroSendsEveryStepInOrder() = runBlocking {
        val controller = MacroExecutionController(this)
        val sent = mutableListOf<Long>()
        controller.execute(9, steps(1, 2, 3)) {
            { step -> sent += step.buttonId; MacroStepOutcome.Sent }
        }
        yield()
        assertEquals(listOf(1L, 2L, 3L), sent)
        assertEquals(MacroExecState.Done, controller.execState.value)
        assertNull(controller.executingMacroId.value)
    }

    @Test
    fun falseTransmitTerminatesAtFailedStep() = runBlocking {
        val controller = MacroExecutionController(this)
        val sent = mutableListOf<Long>()
        controller.execute(9, steps(1, 2, 3)) {
            { step ->
                sent += step.buttonId
                if (step.buttonId == 2L) MacroStepOutcome.SendFailed else MacroStepOutcome.Sent
            }
        }
        yield()
        assertEquals(listOf(1L, 2L), sent)
        val failure = controller.execState.value as MacroExecState.Failed
        assertTrue(failure.message.contains("2"))
        assertTrue(failure.message.contains("发送失败"))
        assertNull(controller.executingMacroId.value)
    }

    @Test
    fun missingReferenceStopsAndNeverReportsDone() = runBlocking {
        val controller = MacroExecutionController(this)
        val requested = mutableListOf<Long>()
        controller.execute(9, steps(1, 2, 3)) {
            { step ->
                requested += step.buttonId
                if (step.buttonId == 2L) MacroStepOutcome.MissingReference else MacroStepOutcome.Sent
            }
        }
        yield()
        assertEquals(listOf(1L, 2L), requested)
        assertTrue((controller.execState.value as MacroExecState.Failed).message.contains("已删除"))
    }

    @Test
    fun transmitExceptionShowsFailureAndStops() = runBlocking {
        val controller = MacroExecutionController(this)
        val requested = mutableListOf<Long>()
        controller.execute(9, steps(1, 2)) {
            { step ->
                requested += step.buttonId
                throw IllegalStateException("mock failure")
            }
        }
        yield()
        assertEquals(listOf(1L), requested)
        assertTrue((controller.execState.value as MacroExecState.Failed).message.contains("执行异常"))
        assertNull(controller.executingMacroId.value)
    }

    @Test
    fun preparationExceptionBecomesUserVisibleFailure() = runBlocking {
        val controller = MacroExecutionController(this)
        controller.execute(9, steps(1)) { throw IllegalStateException("mock DB read failure") }
        yield()
        assertTrue(controller.execState.value is MacroExecState.Failed)
        assertNull(controller.executingMacroId.value)
    }

    @Test
    fun emptyMacroFailsWithoutPreparingHardware() = runBlocking {
        val controller = MacroExecutionController(this)
        var prepared = false
        controller.execute(9, emptyList()) {
            prepared = true
            { _: MacroStep -> MacroStepOutcome.Sent }
        }
        assertFalse(prepared)
        assertTrue(controller.execState.value is MacroExecState.Failed)
        assertNull(controller.executingMacroId.value)
    }

    @Test
    fun stopAndRestartProtectNewRunFromOldCleanup() = runBlocking {
        val controller = MacroExecutionController(this)
        val oldStarted = CompletableDeferred<Unit>()
        val oldCleanupEntered = CompletableDeferred<Unit>()
        val releaseOldCleanup = CompletableDeferred<Unit>()
        val newStarted = CompletableDeferred<Unit>()
        val releaseNew = CompletableDeferred<Unit>()
        try {
            controller.execute(1, steps(1, 2)) {
                { _: MacroStep ->
                    oldStarted.complete(Unit)
                    try {
                        awaitCancellation()
                    } finally {
                        withContext(NonCancellable) {
                            oldCleanupEntered.complete(Unit)
                            releaseOldCleanup.await()
                        }
                    }
                }
            }
            oldStarted.await()
            controller.stop()
            oldCleanupEntered.await()
            assertEquals(MacroExecState.Idle, controller.execState.value)
            controller.execute(2, steps(3)) {
                { _: MacroStep ->
                    newStarted.complete(Unit)
                    releaseNew.await()
                    MacroStepOutcome.Sent
                }
            }
            newStarted.await()
            assertEquals(2L, controller.executingMacroId.value)
            releaseOldCleanup.complete(Unit)
            yield()
            yield()
            assertEquals(2L, controller.executingMacroId.value)
            assertEquals(MacroExecState.Running(0), controller.execState.value)
            releaseNew.complete(Unit)
            yield()
            assertEquals(MacroExecState.Done, controller.execState.value)
            assertNull(controller.executingMacroId.value)
        } finally {
            releaseOldCleanup.complete(Unit)
            releaseNew.complete(Unit)
            controller.stop()
        }
    }

    @Test
    fun runningMacroRejectsDuplicateStart() = runBlocking {
        val controller = MacroExecutionController(this)
        val running = CompletableDeferred<Unit>()
        val release = CompletableDeferred<Unit>()
        var duplicateStarted = false
        try {
            controller.execute(1, steps(1)) {
                { _: MacroStep ->
                    running.complete(Unit)
                    release.await()
                    MacroStepOutcome.Sent
                }
            }
            running.await()
            controller.execute(2, steps(2)) {
                duplicateStarted = true
                { _: MacroStep -> MacroStepOutcome.Sent }
            }
            yield()
            assertFalse(duplicateStarted)
            assertEquals(1L, controller.executingMacroId.value)
            release.complete(Unit)
            yield()
            assertEquals(MacroExecState.Done, controller.execState.value)
        } finally {
            release.complete(Unit)
            controller.stop()
        }
    }

    @Test
    fun stopDuringDelayDoesNotSendRemainingSteps() = runBlocking {
        val controller = MacroExecutionController(this)
        val firstSent = CompletableDeferred<Unit>()
        val sent = mutableListOf<Long>()
        controller.execute(1, listOf(MacroStep(1, 1, 5000), MacroStep(1, 2, 0))) {
            { step ->
                sent += step.buttonId
                firstSent.complete(Unit)
                MacroStepOutcome.Sent
            }
        }
        firstSent.await()
        controller.stop()
        yield()
        assertEquals(listOf(1L), sent)
        assertEquals(MacroExecState.Idle, controller.execState.value)
        assertNull(controller.executingMacroId.value)
    }
}
