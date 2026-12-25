# Sovereign 48-Hour Studio Workflow

A repeatable, spec-driven multi-agent engineering workflow for taking a new app, tool, or game from raw concept to a hardware-verified, audited release in ~48 hours.

## Core Operating Model: The 3-Role Separation

Avoid letting one agent act as visionary, coder, and grader simultaneously. Enforce strict role boundaries:

| Role | Owner | Responsibility |
| :--- | :--- | :--- |
| **Product Director & Systems Owner** | You | Owns product taste, hardware constraints, scope cuts, UI restraint, and final ship decisions. |
| **Architect / Planner** | Planning Agent | Locks invariants, schemas, data isolation, manifests, and writes tightly scoped Work Orders (`WO-001..WO-N`) with objective exit criteria. |
| **Builder + Independent Auditor** | Coding Agent + Read-Only Audit Pass | Executes Work Orders, compiles and tests on physical hardware, then runs a zero-trust read-only audit verifying `file:line` against docs and security rules. |

## The 6-Phase Execution Loop

### Phase 0 — Architecture, Invariants & Blueprint (1–2 Hours)
Lock down structural decisions *before* writing feature code:
- **Data Isolation**: Separate immutable/reference datasets (read-only SQLite/assets) from mutable user state (Room/local DB) so data upgrades never risk user creations.
- **Pre-Computed Indexes**: Push expensive lookups (phonetics, FTS5, recursive graphs, spatial keys) into offline build-time ETL rather than runtime hacks.
- **Pluggable Contracts**: Put AI providers, voice engines, storage, and asset loaders behind narrow interfaces so MVP tiers swap cleanly for local neural/native engines.
- **Manifest-Driven Assets**: Define machine-readable JSON manifests for visual assets and audio cues so procedural fallbacks and in-house master assets share identical filenames.
- **Exit Gate**: Master Blueprint package (`README.md`, `docs/`, `schema.sql`, manifests, minimal scaffold, `.gitignore`, `LICENSE`).

### Phase 1 — Seed-First Data & Vertical Slice (2–4 Hours)
Never block UI development on multi-gigabyte corpora or external APIs:
- Build a tiny, deterministic **seed dataset** (~50–100 representative records) committed in app assets alongside automated schema/query tests (`pytest`).
- Wire all ViewModels and UI screens directly to real repositories—zero hardcoded mock strings or placeholder data.
- **Exit Gate**: Seed tests 100% green; every primary screen renders real data from local storage.

### Phase 2 — Early Physical Hardware Compile Gate
Never stack multiple feature batches on uncompiled code:
- Locate local SDK/JDK/NDK toolchain, commit wrapper scripts (`gradlew`), and run unit tests + debug build immediately.
- Install on a real target device via explicit serial (`adb -s <SERIAL> install -r ...`), launch, capture screenshots, and check `logcat` for zero `FATAL` / `AndroidRuntime` / `UnsatisfiedLinkError` errors.
- Add deterministic deep-link or CLI hooks (`--es word ...`) for repeatable device verification.
- **Exit Gate**: Clean build, green unit tests, verified launch + screenshots on physical device.

### Phase 3 — Full-Scale Data, Native Runtime & Performance Pass
Scale up and profile on the **weakest** target hardware (e.g., 3–4 GB RAM phones):
- Run full-scale ETL and sideload/test on device; add a `--mobile-slim` or tiered release profile if full data exceeds practical download budgets.
- Profile real latency and memory on device—fix compiler flags (`-O3`), sampler/runtime bugs, and dominant bottlenecks (e.g., compact prompts + static KV-prefix caching).
- Implement hardware inspection (`DeviceSpecInspector`: RAM, free storage, ABI, CPU cores) before downloading large local models.
- **Exit Gate**: Committed benchmark artifact (`docs/benchmarks/*.md`) with real timestamps, device specs, and native logs.

### Phase 4 — UX Restraint & Manifest Asset Pass
Inspect real device screenshots with a critical eye:
- Cut any UI chrome, debug toggles, or visual clutter that does not earn its pixels; keep secondary controls tucked cleanly in Settings.
- Fix clipping, overlap, empty states, and missing feedback loops (splash/loading screen, subtle haptics, crisp micro-SFX).
- Verify every asset in the build is actively referenced—ship zero dead audio/image weight.
- **Exit Gate**: Fresh screenshots across all tabs showing zero visual collisions and clean logcat.

### Phase 5 — Hostile Read-Only Audit → Green-Light Remediation
Treat the finished repository like a skeptical external reviewer:
- Run a read-only audit checking:
  1. **Docs vs. Code**: Table counts, test counts, architecture claims, and CLI flags match reality verbatim.
  2. **Security & Privacy**: No plaintext secrets/API keys, `allowBackup="false"`, TLS-only external calls, parameterized SQL, atomic download swaps with byte/header/integrity checks.
  3. **Live URLs & Releases**: Every in-app download URL points to a real published release/tag with proper per-read timeouts (never short total call timeouts on large files).
  4. **Concurrency & Lifecycle**: No keystroke teardown of loaded models, no stale-job UI races, safe DB invalidation locks, `Locale.ROOT` normalization.
  5. **CI Enforcement**: GitHub Actions workflow running every test gate on push/PR to `main`.
- Convert all findings into one final **Green-Light Remediation Work Order** and re-verify until CI and device checks are 100% green.

## Work Order Prompt Template

Copy and fill this block whenever handing a batch to your coding agent:

```text
Work Order [WO-XXX] — [Concise Milestone Title]:

1. [Primary System / Feature]:
   - Concrete file paths, interfaces, and invariants.
   - Explicit edge cases to handle (lifecycle, concurrency, storage, error states).

2. [Secondary System / Polish]:
   - Exact schema, UI, or manifest changes required.

3. Verification & Exit Criteria:
   - Automated tests to add/update (`pytest`, `./gradlew :app:testDebugUnitTest`).
   - Build & device check (`./gradlew :app:assembleDebug`, `adb -s <SERIAL> install -r ...`, logcat check, screenshot/benchmark artifact).
   - Commit cleanly on `main` and report exact test counts, file sizes, and any unverified gaps.
```
