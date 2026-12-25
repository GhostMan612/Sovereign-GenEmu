package com.sovereign.genemu

import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.StandardCopyOption

/**
 * Atomic storage helper for battery SRAM (`.srm`) and save states (`.sgen`) (`AGENTS.md` Rule 6).
 *
 * Writes to a sibling `.tmp` file, calls `fd.sync()`, and atomically replaces `target` via
 * `Files.move(..., REPLACE_EXISTING, ATOMIC_MOVE)` without ever deleting `target` beforehand.
 */
object AtomicStorage {
    @Throws(IOException::class)
    fun writeAtomic(target: File, data: ByteArray) {
        val parent = target.parentFile
        if (parent != null && !parent.exists()) {
            parent.mkdirs()
        }
        val tmp = File(parent, "${target.name}.tmp")
        try {
            FileOutputStream(tmp).use { fos ->
                fos.write(data)
                fos.fd.sync()
            }
            try {
                Files.move(
                    tmp.toPath(),
                    target.toPath(),
                    StandardCopyOption.REPLACE_EXISTING,
                    StandardCopyOption.ATOMIC_MOVE,
                )
            } catch (_: AtomicMoveNotSupportedException) {
                Files.move(
                    tmp.toPath(),
                    target.toPath(),
                    StandardCopyOption.REPLACE_EXISTING,
                )
            }
        } catch (exc: IOException) {
            tmp.delete()
            throw exc
        }
    }

    fun readOrNull(file: File): ByteArray? {
        if (!file.exists() || !file.isFile) return null
        return runCatching { file.readBytes() }.getOrNull()
    }
}
