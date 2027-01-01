package com.photon.remote.viewmodel

import com.photon.remote.data.model.MacroStep
import com.photon.remote.ui.macro.MacroExecState
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** Outcome of resolving and attempting a single macro step. */
internal enum class MacroStepOutcome { Sent, MissingReference, SendFailed }

/**
 * A single macro may own the list's execution state at any time.
 * Called from the ViewModel's main-thread scope; dependencies are injected for
 * tests without an IR transmitter or Android database.
 */
internal class MacroExecutionController(private val scope: CoroutineScope) {
    private val _execState = MutableStateFlow<MacroExecState>(MacroExecState.Idle)
    val execState = _execState.asStateFlow()
    private val _executingMacroId = MutableStateFlow<Long?>(null)
    val executingMacroId = _executingMacroId.asStateFlow()

    private var execJob: Job? = null
    private var generation = 0L

    fun execute(
        macroId: Long,
        steps: List<MacroStep>,
        prepare: suspend () -> (suspend (MacroStep) -> MacroStepOutcome),
    ) {
        if (execJob?.isActive == true) return
        if (steps.isEmpty()) {
            _execState.value = MacroExecState.Failed("该宏没有可执行的步骤")
            return
        }
        val owner = ++generation
        _executingMacroId.value = macroId
        _execState.value = MacroExecState.Running(0)
        // Install ownership before a Main.immediate coroutine can finish.
        val job = scope.launch(start = CoroutineStart.LAZY) {
            var stepNumber: Int? = null
            try {
                val sendStep = prepare()
                currentCoroutineContext().ensureActive()
                for ((index, step) in steps.withIndex()) {
                    currentCoroutineContext().ensureActive()
                    if (owner != generation) return@launch
                    stepNumber = index + 1
                    _execState.value = MacroExecState.Running(index)
                    val outcome = sendStep(step)
                    currentCoroutineContext().ensureActive()
                    if (owner != generation) return@launch
                    when (outcome) {
                        MacroStepOutcome.Sent -> Unit
                        MacroStepOutcome.MissingReference -> {
                            _execState.value = MacroExecState.Failed(
                                "第 $stepNumber 步引用的设备或按键已删除，已停止执行"
                            )
                            return@launch
                        }
                        MacroStepOutcome.SendFailed -> {
                            _execState.value = MacroExecState.Failed(
                                "第 $stepNumber 步发送失败，已停止执行；请检查发射器或遥控码"
                            )
                            return@launch
                        }
                    }
                    if (index < steps.lastIndex && step.delayMs > 0) delay(step.delayMs)
                }
                if (owner == generation) _execState.value = MacroExecState.Done
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                if (owner == generation) {
                    _execState.value = MacroExecState.Failed(
                        stepNumber?.let { "第 $it 步执行异常，已停止执行；请检查发射器或遥控码" }
                            ?: "无法读取宏所需的设备或按键，已停止执行"
                    )
                }
            } finally {
                // A stopped coroutine may finish after a replacement starts.
                // It must not clear that replacement's active card or banner.
                if (owner == generation) {
                    _executingMacroId.value = null
                    execJob = null
                    if (_execState.value is MacroExecState.Running) {
                        _execState.value = MacroExecState.Idle
                    }
                }
            }
        }
        execJob = job
        job.start()
    }

    fun stop() {
        ++generation
        val previous = execJob
        execJob = null
        _execState.value = MacroExecState.Idle
        _executingMacroId.value = null
        previous?.cancel()
    }

    fun clearExecState() {
        if (_execState.value is MacroExecState.Done || _execState.value is MacroExecState.Failed) {
            _execState.value = MacroExecState.Idle
        }
    }
}
