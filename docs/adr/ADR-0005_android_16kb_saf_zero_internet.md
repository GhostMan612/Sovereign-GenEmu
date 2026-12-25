# ADR-0005: Android 16 KB ELF Alignment, SAF-Only Storage & Zero INTERNET

- **Status**: Accepted (Locked in Phase 0)
- **Context**: Android 15+ and Google Play require 16 KB ELF page alignment for native `.so` libraries. Privacy-first offline apps should not request `INTERNET` or broad filesystem permissions.
- **Decision**: Compile `libgenemu_android_jni.so` (`arm64-v8a`) with `-C link-arg=-Wl,-z,max-page-size=16384`, enforce via `scripts/verify_android_16kb.sh`, omit `INTERNET` and `READ_EXTERNAL_STORAGE` from `AndroidManifest.xml`, set `android:allowBackup="false"`, and load ROMs strictly via Storage Access Framework (`OpenDocument`).
- **Consequences**: Play Store compliant out of the box, zero privacy surface, clean install on Motorola Moto G (2025) and Android 15+ devices.
