package com.photon.remote.viewmodel

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.photon.remote.PhotonApplication
import com.photon.remote.data.local.entity.Device
import com.photon.remote.data.local.entity.Macro
import com.photon.remote.data.local.entity.RemoteButton
import com.photon.remote.data.model.MacroStep
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/**
 * 宏 ViewModel（计划 §5.9 / Todo 33）。
 *
 * 依赖统一从手动 DI 容器（PhotonApplication.container）获取（AndroidViewModel 模式）：
 * DeviceRepository（宏 CRUD + 设备/按键查询）、CodeResolver（resolveOneShot 一次性路径）、
 * IrDispatcher + TransmitterManager（串行发射）。
 *
 * 执行流程（executeMacro）：一次性加载设备/按键映射 → 逐步骤
 * 设备+按键解析 → resolveOneShot（open→decode→close 自包含）→ transmit →
 * 按步骤 delayMs 等待；每步前置 Running(stepIndex) 供 UI 高亮；
 * 引用的设备/按键已删除 → Failed（中文原因）；发送失败停止后续步骤；stop() 取消执行。
 */
class MacroViewModel(application: Application) : AndroidViewModel(application) {

    /** 手动 DI 容器（依赖统一从容器获取） */
    private val container get() = (getApplication<PhotonApplication>()).container
    private val repository get() = container.repository
    private val codeResolver get() = container.codeResolver
    private val dispatcher get() = container.irDispatcher
    private val transmitter get() = container.transmitterManager

    /** 宏列表（Room Flow，按 sortOrder 升序） */
    val macros: Flow<List<Macro>> = repository.macros

    /** 设备列表（编辑页设备下拉用） */
    val devices: Flow<List<Device>> = repository.devices

    /** 宏摘要列表（名称 + 步骤摘要文本，列表卡片渲染用） */
    private val _summaries = MutableStateFlow<List<MacroSummary>>(emptyList())
    val summaries = _summaries.asStateFlow()

    private val execution = MacroExecutionController(viewModelScope)
    val execState = execution.execState
    val executingMacroId = execution.executingMacroId

    init {
        // 宏列表 → 摘要（每步"设备名 → 按键 label"，步骤间以" → "连接）
        viewModelScope.launch {
            repository.macros.collect { macros ->
                val devices = repository.devices.first()
                val nameOf = devices.associate { it.id to it.name }
                val buttonOf = devices.associate { d ->
                    d.id to runCatching { repository.getButtons(d.id) }
                        .getOrDefault(emptyList())
                        .associate { it.id to it.label }
                }
                _summaries.value = macros.map { m ->
                    val steps = parseSteps(m.stepsJson)
                    val text = if (steps.isEmpty()) "空宏（无步骤）"
                    else steps.joinToString(" → ") { s ->
                        val d = nameOf[s.deviceId] ?: "已删除设备"
                        val b = buttonOf[s.deviceId]?.get(s.buttonId) ?: "已删除按键"
                        "$d → $b"
                    }
                    MacroSummary(m, steps, text)
                }
            }
        }
    }

    // ---------- 宏 CRUD ----------

    /** 删除宏 */
    fun deleteMacro(macro: Macro) {
        viewModelScope.launch { repository.deleteMacro(macro) }
    }

    /**
     * 新增/编辑宏：existingId > 0 为编辑（保留 id/sortOrder/createdAt），否则新建；
     * 写库成功后回调 onSaved（编辑页据此返回列表页）。
     */
    fun saveMacro(
        name: String,
        steps: List<MacroStep>,
        existingId: Long? = null,
        onSaved: () -> Unit = {},
    ) {
        val trimmed = name.trim()
        if (trimmed.isEmpty()) return
        viewModelScope.launch {
            val json = MacroStep.codec.encodeToString(steps)
            if (existingId != null && existingId > 0) {
                repository.getMacro(existingId)?.let {
                    repository.updateMacro(it.copy(name = trimmed, stepsJson = json))
                }
            } else {
                repository.addMacro(Macro(name = trimmed, stepsJson = json))
            }
            onSaved()
        }
    }

    /** 读取某设备全部按键（编辑页按键下拉用） */
    suspend fun buttonsOf(deviceId: Long): List<RemoteButton> = repository.getButtons(deviceId)

    // ---------- 执行 ----------

    /**
     * Resolve and send each step atomically through the shared IR queue.
     * An unsuccessful step stops the sequence; already sent signals cannot be undone.
     */
    fun executeMacro(macro: Macro) {
        val steps = parseSteps(macro.stepsJson)
        execution.execute(macro.id, steps) {
            // Snapshot only the devices referenced by this macro.
            val referenced = steps.map { it.deviceId }.toSet()
            val devices = repository.devices.first()
                .filter { it.id in referenced }
                .associateBy { it.id }
            val buttons = devices.keys.associateWith { deviceId ->
                repository.getButtons(deviceId).associateBy { it.id }
            }
            val sendStep: suspend (MacroStep) -> MacroStepOutcome = { step ->
                val device = devices[step.deviceId]
                val button = device?.let { buttons[it.id]?.get(step.buttonId) }
                if (device == null || button == null) {
                    MacroStepOutcome.MissingReference
                } else {
                    val ok = dispatcher.onQueue {
                        codeResolver.resolveOneShot(device, button)
                            ?.let { transmitter.transmit(it) } ?: false
                    }
                    if (ok) MacroStepOutcome.Sent else MacroStepOutcome.SendFailed
                }
            }
            sendStep
        }
    }

    fun stop() = execution.stop()

    fun clearExecState() = execution.clearExecState()

    override fun onCleared() {
        execution.stop()
        super.onCleared()
    }

    companion object {
        /** 解析宏步骤 JSON（空串/损坏数据 → 空列表，不抛异常） */
        fun parseSteps(stepsJson: String): List<MacroStep> {
            if (stepsJson.isBlank()) return emptyList()
            return try {
                MacroStep.codec.decodeFromString<List<MacroStep>>(stepsJson)
            } catch (e: Exception) {
                emptyList()
            }
        }
    }
}

/** 宏摘要（列表卡片数据：宏 + 解析后的步骤 + 摘要文本） */
data class MacroSummary(
    val macro: Macro,
    val steps: List<MacroStep>,
    val summary: String,
)
