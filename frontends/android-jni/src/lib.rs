//! Android JNI bridge for Sovereign GenEmu (`WO-010`, `ADR-0005`, 16 KB ELF page-aligned).
//!
//! Build with:
//! `RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384" cargo build --release --target aarch64-linux-android`

use genemu_core::input::PadType;
use genemu_core::rom::build_cleanroom_homebrew_rom;
use genemu_core::{GenEmu, DEFAULT_ACTIVE_HEIGHT, DEFAULT_ACTIVE_WIDTH, DEFAULT_SAMPLE_RATE_HZ};
use jni::objects::{JByteArray, JByteBuffer, JClass, JShortArray};
use jni::sys::{jboolean, jbyteArray, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;

struct NativeHandle {
    emu: GenEmu,
    audio_scratch: Vec<i16>,
    active_width: usize,
    active_height: usize,
}

impl NativeHandle {
    fn new(sample_rate: u32) -> Self {
        let rate = if sample_rate == 0 {
            DEFAULT_SAMPLE_RATE_HZ
        } else {
            sample_rate
        };
        Self {
            emu: GenEmu::new(rate),
            audio_scratch: vec![0i16; 4096],
            active_width: DEFAULT_ACTIVE_WIDTH,
            active_height: DEFAULT_ACTIVE_HEIGHT,
        }
    }
}

#[inline]
unsafe fn handle_mut<'a>(handle: jlong) -> Option<&'a mut NativeHandle> {
    if handle == 0 {
        None
    } else {
        Some(&mut *(handle as *mut NativeHandle))
    }
}

fn sanitize_title(title: &str) -> String {
    title
        .chars()
        .map(|c| match c {
            '|' | '\r' | '\n' => ' ',
            _ => c,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

#[no_mangle]
pub extern "system" fn Java_com_sovereign_genemu_NativeEmulator_nativeCreate(
    _env: JNIEnv,
    _class: JClass,
    sample_rate: jint,
) -> jlong {
    catch_unwind(|| {
        let rate = sample_rate.max(0) as u32;
        let boxed = Box::new(NativeHandle::new(rate));
        Box::into_raw(boxed) as jlong
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_sovereign_genemu_NativeEmulator_nativeDestroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    let _ = catch_unwind(|| {
        if handle != 0 {
            unsafe {
                drop(Box::from_raw(handle as *mut NativeHandle));
            }
        }
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sovereign_genemu_NativeEmulator_nativeLoadRom<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    rom_bytes: JByteArray<'local>,
) -> jstring {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(state) = (unsafe { handle_mut(handle) }) else {
            return ptr::null_mut();
        };
        let bytes = match env.convert_byte_array(&rom_bytes) {
            Ok(b) if b.is_empty() => build_cleanroom_homebrew_rom(),
            Ok(b) => b,
            Err(_) => return ptr::null_mut(),
        };
        match state.emu.load_rom(&bytes) {
            Ok(hdr) => {
                let title = sanitize_title(&hdr.overseas_title);
                let summary = format!("{title}|{:?}|0x{:08X}", hdr.region, hdr.crc32);
                env.new_string(summary)
                    .map(|s| s.into_raw())
                    .unwrap_or(ptr::null_mut())
            }
            Err(_) => ptr::null_mut(),
        }
    }))
    .unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_sovereign_genemu_NativeEmulator_nativeReset(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    hard: jboolean,
) {
    let _ = catch_unwind(|| {
        if let Some(state) = unsafe { handle_mut(handle) } {
            state.emu.reset(hard != JNI_FALSE);
        }
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sovereign_genemu_NativeEmulator_nativeSetInput(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    port: jint,
    buttons: jint,
) {
    let _ = catch_unwind(|| {
        if let Some(state) = unsafe { handle_mut(handle) } {
            if port >= 0 {
                state
                    .emu
                    .set_input(port as usize, (buttons & 0x0FFF) as u16);
            }
        }
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sovereign_genemu_NativeEmulator_nativeSetPadType(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
    port: jint,
    six_button: jboolean,
) {
    let _ = catch_unwind(|| {
        if let Some(state) = unsafe { handle_mut(handle) } {
            if port >= 0 {
                let pad_type = if six_button != JNI_FALSE {
                    PadType::SixButton
                } else {
                    PadType::ThreeButton
                };
                state.emu.set_pad_type(port as usize, pad_type);
            }
        }
    });
}

#[no_mangle]
pub extern "system" fn Java_com_sovereign_genemu_NativeEmulator_nativeStepFrame<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    rgba_direct_buf: JByteBuffer<'local>,
    audio_out: JShortArray<'local>,
) -> jint {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(state) = (unsafe { handle_mut(handle) }) else {
            return 0;
        };

        let geom = state.emu.step_frame();
        state.active_width = geom.width;
        state.active_height = geom.height;

        let fb = state.emu.framebuffer_rgba();
        if let (Ok(ptr), Ok(cap)) = (
            env.get_direct_buffer_address(&rgba_direct_buf),
            env.get_direct_buffer_capacity(&rgba_direct_buf),
        ) {
            let copy_len = fb.len().min(cap);
            unsafe {
                ptr::copy_nonoverlapping(fb.as_ptr(), ptr, copy_len);
            }
        }

        let drained = state.emu.drain_audio_i16(&mut state.audio_scratch);
        if drained > 0 {
            let out_len = env.get_array_length(&audio_out).unwrap_or(0).max(0) as usize;
            let to_copy = drained.min(out_len);
            let _ = env.set_short_array_region(&audio_out, 0, &state.audio_scratch[..to_copy]);
            to_copy as jint
        } else {
            0
        }
    }))
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_sovereign_genemu_NativeEmulator_nativeActiveWidth(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(|| {
        unsafe { handle_mut(handle) }
            .map(|s| s.active_width as jint)
            .unwrap_or(DEFAULT_ACTIVE_WIDTH as jint)
    })
    .unwrap_or(DEFAULT_ACTIVE_WIDTH as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_sovereign_genemu_NativeEmulator_nativeActiveHeight(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(|| {
        unsafe { handle_mut(handle) }
            .map(|s| s.active_height as jint)
            .unwrap_or(DEFAULT_ACTIVE_HEIGHT as jint)
    })
    .unwrap_or(DEFAULT_ACTIVE_HEIGHT as jint)
}

#[no_mangle]
pub extern "system" fn Java_com_sovereign_genemu_NativeEmulator_nativeFramebufferCrc32(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jint {
    catch_unwind(|| {
        unsafe { handle_mut(handle) }
            .map(|s| s.emu.framebuffer_crc32() as jint)
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_sovereign_genemu_NativeEmulator_nativeSaveState<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jbyteArray {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(state) = (unsafe { handle_mut(handle) }) else {
            return ptr::null_mut();
        };
        match state.emu.save_state() {
            Ok(bytes) => env
                .byte_array_from_slice(&bytes)
                .map(|a| a.into_raw())
                .unwrap_or(ptr::null_mut()),
            Err(_) => ptr::null_mut(),
        }
    }))
    .unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_sovereign_genemu_NativeEmulator_nativeLoadState<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    data: JByteArray<'local>,
) -> jboolean {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(state) = (unsafe { handle_mut(handle) }) else {
            return JNI_FALSE;
        };
        let Ok(bytes) = env.convert_byte_array(&data) else {
            return JNI_FALSE;
        };
        if state.emu.load_state(&bytes).is_ok() {
            JNI_TRUE
        } else {
            JNI_FALSE
        }
    }))
    .unwrap_or(JNI_FALSE)
}

#[no_mangle]
pub extern "system" fn Java_com_sovereign_genemu_NativeEmulator_nativeLoadSram<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    data: JByteArray<'local>,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let Some(state) = (unsafe { handle_mut(handle) }) else {
            return;
        };
        if let Ok(bytes) = env.convert_byte_array(&data) {
            state.emu.load_sram(&bytes);
        }
    }));
}

#[no_mangle]
pub extern "system" fn Java_com_sovereign_genemu_NativeEmulator_nativeTakeDirtySram<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
) -> jbyteArray {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(state) = (unsafe { handle_mut(handle) }) else {
            return ptr::null_mut();
        };
        match state.emu.take_sram_if_dirty() {
            Some(bytes) => env
                .byte_array_from_slice(&bytes)
                .map(|a| a.into_raw())
                .unwrap_or(ptr::null_mut()),
            None => ptr::null_mut(),
        }
    }))
    .unwrap_or(ptr::null_mut())
}
