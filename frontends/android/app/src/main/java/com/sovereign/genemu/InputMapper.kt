package com.sovereign.genemu

import android.view.InputDevice
import android.view.KeyEvent
import kotlin.math.abs

/**
 * Pure controller mapping & 4:3 viewport geometry helpers shared by Android UI and JVM tests.
 */
object InputMapper {
    const val BTN_UP = 0x0001
    const val BTN_DOWN = 0x0002
    const val BTN_LEFT = 0x0004
    const val BTN_RIGHT = 0x0008
    const val BTN_A = 0x0010
    const val BTN_B = 0x0020
    const val BTN_C = 0x0040
    const val BTN_START = 0x0080
    const val BTN_X = 0x0100
    const val BTN_Y = 0x0200
    const val BTN_Z = 0x0400
    const val BTN_MODE = 0x0800

    fun keyCodeToGenesisMask(keyCode: Int): Int = when (keyCode) {
        KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_W -> BTN_UP
        KeyEvent.KEYCODE_DPAD_DOWN -> BTN_DOWN
        KeyEvent.KEYCODE_DPAD_LEFT -> BTN_LEFT
        KeyEvent.KEYCODE_DPAD_RIGHT -> BTN_RIGHT
        KeyEvent.KEYCODE_BUTTON_X, KeyEvent.KEYCODE_Z -> BTN_A
        KeyEvent.KEYCODE_BUTTON_A, KeyEvent.KEYCODE_X -> BTN_B
        KeyEvent.KEYCODE_BUTTON_B, KeyEvent.KEYCODE_C -> BTN_C
        KeyEvent.KEYCODE_BUTTON_L1, KeyEvent.KEYCODE_A -> BTN_X
        KeyEvent.KEYCODE_BUTTON_Y, KeyEvent.KEYCODE_S -> BTN_Y
        KeyEvent.KEYCODE_BUTTON_R1, KeyEvent.KEYCODE_D -> BTN_Z
        KeyEvent.KEYCODE_BUTTON_START, KeyEvent.KEYCODE_ENTER -> BTN_START
        KeyEvent.KEYCODE_BUTTON_SELECT, KeyEvent.KEYCODE_TAB -> BTN_MODE
        else -> 0
    }

    /**
     * Maps normalized 2D D-pad touch coordinates (`nx, ny` in `[-1f, 1f]`) to an 8-way bitmask.
     */
    fun dpadTouchToMask(nx: Float, ny: Float, deadzone: Float = 0.22f): Int {
        var mask = 0
        if (abs(nx) >= deadzone) {
            mask = mask or if (nx < 0f) BTN_LEFT else BTN_RIGHT
        }
        if (abs(ny) >= deadzone) {
            mask = mask or if (ny < 0f) BTN_UP else BTN_DOWN
        }
        return mask
    }

    data class Viewport(val x: Int, val y: Int, val width: Int, val height: Int)

    fun compute4x3Viewport(surfaceWidth: Int, surfaceHeight: Int): Viewport {
        val w = surfaceWidth.coerceAtLeast(4)
        val h = surfaceHeight.coerceAtLeast(3)
        return if (w.toLong() * 3L >= h.toLong() * 4L) {
            val targetW = ((h.toLong() * 4L) / 3L).toInt().coerceAtLeast(1)
            Viewport((w - targetW) / 2, 0, targetW, h)
        } else {
            val targetH = ((w.toLong() * 3L) / 4L).toInt().coerceAtLeast(1)
            Viewport(0, (h - targetH) / 2, w, targetH)
        }
    }

    fun hasExternalGamepad(): Boolean {
        return InputDevice.getDeviceIds().any { id ->
            val dev = InputDevice.getDevice(id) ?: return@any false
            val sources = dev.sources
            val isGamepad = (sources and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD
            val isJoystick = (sources and InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK
            (isGamepad || isJoystick) && !dev.isVirtual
        }
    }
}
