package com.sovereign.genemu

import java.io.File
import java.io.FileOutputStream
import java.io.IOException

/**
 * Atomic storage helper for battery SRAM (`.srm`) and save states (`.sgen`) (`AGENTS.md` Rule 6).
 */
object AtomicStorage {
    @Throws(IOException::class)
    fun writeAtomic(target: File, data: ByteArray) {
        val parent = target.parentFile
        if (parent != null && !parent.exists()) {
            parent.mkdirs()
        }
        val tmp = File(parent, "${target.name}.tmp")
        FileOutputStream(tmp).use { fos ->
            fos.write(data)
            fos.fd.sync()
        }
        if (target.exists() && !target.delete()) {
            // Best-effort replace on platforms where renameTo does not overwrite existing files
        }
        if (!tmp.renameTo(target)) {
            tmp.delete()
            throw IOException("Atomic rename failed for ${target.absolutePath}")
        }
    }

    fun readOrNull(file: File): ByteArray? {
        if (!file.exists() || !file.isFile) return null
        return runCatching { file.readBytes() }.getOrNull()
    }
}
