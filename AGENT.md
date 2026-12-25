# 🤖 AGENT.md - Flick AI Agent & Engineering Guidelines

Welcome to **Flick**, a high-performance, cross-platform peer-to-peer file sharing application inspired by Apple AirDrop and NameDrop.

This document serves as the **authoritative reference guide** for AI Agents (Cursor, Claude, Copilot, Gemini) and human contributors working on this codebase.

---

## 🏛️ 1. Architecture Overview

Flick uses a **hybrid polyglot architecture**: a shared high-performance Rust core bound to a modern Android UI (Jetpack Compose) via UniFFI, and a Desktop UI via Slint.

```
                   ┌─────────────────────────────────────────┐
                   │           Jetpack Compose UI            │  (Kotlin, Material 3)
                   │        (android/app/src/main)           │
                   └────────────────────┬────────────────────┘
                                        │
                                        ▼ UniFFI Auto-Generated Bindings
                   ┌─────────────────────────────────────────┐
                   │    flick-ffi (crates/flick-ffi)         │  (UniFFI Bridge)
                   └────────────────────┬────────────────────┘
                                        │
         ┌──────────────────────────────┼──────────────────────────────┐
         ▼                              ▼                              ▼
┌───────────────────┐        ┌───────────────────┐          ┌───────────────────┐
│    flick-core     │        │   flick-gesture   │          │   flick-proto     │
│ (Transfer & Link) │        │ (Flick & Tilt)    │          │ (BLE & Crypto)    │
└───────────────────┘        └───────────────────┘          └───────────────────┘
```

### Module Responsibilities:
- **`crates/flick-core`**: Core networking, TLS session handshake, stream chunking, and file I/O.
- **`crates/flick-gesture`**: Real-time signal processing for gesture detection:
  - **Flick**: Dynamic linear acceleration peak detection (accelerometer minus low-pass gravity).
  - **Tilt**: Gyroscope angular rate integration across time windows.
- **`crates/flick-proto`**: BLE frame encoding/decoding, ultrasonic announcement payloads, and pairing logic.
- **`crates/flick-acoustic`**: Ultrasonic audio signal modulation/demodulation.
- **`crates/flick-ffi`**: UniFFI interface layer exposing thread-safe Rust structs and async functions to Kotlin.
- **`android/app`**: Native Android app using Hilt dependency injection, Room database, Jetpack Navigation, Material 3, and Coroutines/Flow.

---

## ⚡ 2. Critical Engineering Rules for AI Agents

Whenever modifying or generating code in this repository, **you MUST follow these strict guidelines**:

### Rule 1: Flow Buffering in CallbackFlows (MANDATORY)
- **Problem**: Default `callbackFlow { ... }` in Kotlin Coroutines uses `Channel.RENDEZVOUS` (capacity 0). Calling `trySend()` inside high-frequency Android callbacks (such as `SensorEventListener` firing at 50–100Hz) will silently return `false` and drop 99% of events if the collector is not actively suspended in `receive()`.
- **Enforcement**: EVERY `callbackFlow` handling sensor events, BLE scan callbacks, or socket listeners MUST append `.buffer(Channel.UNLIMITED)` (or `Channel.CONFLATED` / `Channel.BUFFERED`).

```kotlin
// ✅ CORRECT:
fun flicks(): Flow<FlickEvent> = callbackFlow {
    // ...
}.buffer(Channel.UNLIMITED)

// ❌ INCORRECT (Will drop sensor gestures!):
fun flicks(): Flow<FlickEvent> = callbackFlow {
    // ...
}
```

### Rule 2: Monotonic Timestamps for Sensor & Network Logic
- On Android, `SensorEvent.timestamp` is in nanoseconds since boot (`SystemClock.elapsedRealtimeNanos()`). Always convert to milliseconds and fallback to `SystemClock.elapsedRealtime()` if zero or uninitialized.
- In Rust, use `Instant::now()` for relative durations and `u64` monotonic millisecond counts for gesture timing window comparisons.

### Rule 3: Jetpack Compose State & Lifecycle Safety
- Always collect `StateFlow` in Compose screens using `collectAsStateWithLifecycle()` from `androidx.lifecycle.compose`.
- Use `androidx.lifecycle.compose.LocalLifecycleOwner.current` instead of deprecated Compose UI imports.
- Minimize recompositions by using `remember` and immutable state models (`@Stable` / `data class`).

### Rule 4: Exception Handling & UniFFI Interop
- Rust functions exported via UniFFI MUST return `Result<T, FlickError>` and handle errors gracefully. **Never panic** in FFI code.
- In Kotlin, catch `Throwable` (not just `Exception`) when invoking native UniFFI code, as `UnsatisfiedLinkError` or `NoClassDefFoundError` extend `Error`.

---

## 🛠️ 3. Command Cheatsheet

### Environment Prerequisite:
Always set `JAVA_HOME` to JDK 17 when running Gradle commands locally:
```powershell
$env:JAVA_HOME="C:\Users\hp\.jdks\zulu-17"
```

### Android Build & Test Commands:
```bash
# Run unit tests
./gradlew app:testDebugUnitTest

# Run Android Lint analysis
./gradlew lintDebug

# Build Debug APK
./gradlew app:assembleDebug

# Build Release APK
./gradlew app:assembleRelease
```

### Rust Engine Build & Test Commands:
```bash
# Check all Rust crates
cargo check --workspace --all-targets

# Run Rust unit tests
cargo test --workspace --all

# Run Clippy linter (zero warnings policy)
cargo clippy --workspace --all-targets -- -D warnings
```

---

## 🔒 4. Security & Permission Hygiene

1. **Permissions**:
   - Android 13+ (API 33+): Requires `NEARBY_WIFI_DEVICES`, `BLUETOOTH_SCAN`, `BLUETOOTH_ADVERTISE`, `BLUETOOTH_CONNECT`, `POST_NOTIFICATIONS`, `VIBRATE`.
   - Legacy Android (API < 33): Requires `ACCESS_FINE_LOCATION`, `READ_EXTERNAL_STORAGE`.
2. **Privacy**:
   - Zero telemetry. Zero remote tracking or external analytics.
   - All file transfers occur strictly over direct local peer-to-peer links (Wi-Fi Direct or shared LAN) with TLS encryption.

---

## 🔍 5. Troubleshooting & Diagnostic Guide

| Symptom | Primary Cause | Resolution |
| :--- | :--- | :--- |
| **Gestures not firing** | Unbuffered `callbackFlow` in `SensorFlickSource.kt` | Add `.buffer(Channel.UNLIMITED)` to `flicks()` and `tilts()` |
| **Build fails with `25.0.4.1`** | System default JDK 25 incompatible with Gradle script parser | Ensure `org.gradle.java.home` points to JDK 17 in `gradle.properties` |
| **Vibration fails on gesture** | Missing `android.permission.VIBRATE` | Declare `<uses-permission android:name="android.permission.VIBRATE" />` in `AndroidManifest.xml` |
| **UnsatisfiedLinkError on native call** | UniFFI `.so` missing or wrong architecture | Re-run `bash scripts/build-android-libs.sh` or verify `jniLibs/` |
