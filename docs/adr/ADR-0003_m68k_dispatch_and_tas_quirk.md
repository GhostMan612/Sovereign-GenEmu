# ADR-0003: Static M68000 Opcode Dispatch & Genesis TAS Bus Quirk

- **Status**: Accepted (Locked in Phase 0)
- **Context**: The Motorola 68000 has a 16-bit opcode word with rich addressing modes and one famous Genesis-specific hardware bug: the Genesis bus arbiter blocks the read-modify-write writeback phase of the `TAS` instruction.
- **Decision**: Decode 68000 opcodes via a flat 65,536-entry static function-pointer table (or zero-alloc nibble dispatch) and expose a `genesis_tas_quirk: bool` flag (default `true` during gameplay, `false` when running generic Motorola 68000 SingleStepTests).
- **Consequences**: Fast branch-predictable dispatch on ARM64 and WASM, 100% compliance with generic SingleStepTests/m68000, and accurate behavior on Genesis titles that rely on the `TAS` quirk (e.g., *Gargoyles*).
