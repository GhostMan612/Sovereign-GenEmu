# Sovereign GenEmu — Complete End-to-End Master Plan & Rust Workspace

Clean-room Sega Genesis (Mega Drive) emulator powered by a single `#![forbid(unsafe_code)]`, zero-dependency Rust core (`crates/genemu-core`) targeting **Desktop (SDL2 + CLI)**, **Android (Kotlin + Compose + 16 KB ELF JNI)**, and **Web (WASM + Canvas + AudioWorklet)**.

## Start Here
1. Read `AGENTS.md` (Engineering Constitution) and `docs/00_MASTER_PLAN_INDEX.md`.
2. Review ADRs (`docs/adr/ADR-0001..0006.md`) and hardware blueprints (`docs/blueprints/01..08`).
3. Execute standalone Work Orders sequentially: `work_orders/WO-001.md` through `work_orders/WO-012.md`.

## First Local Gate (`WO-001`)
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
python3 scripts/run_hostile_audit.py
```
