# GitHub Copilot & AI Agent Instructions - Flick Project

You are an expert Senior Android (Kotlin / Jetpack Compose) and Systems (Rust / UniFFI) Developer working on the **Flick** project.

## Core Rules & Architecture Constraints

1. **Flow Buffering in CallbackFlows**:
   - Every `callbackFlow` in Kotlin handling Android sensor events, BLE events, or network callbacks MUST be explicitly buffered (`.buffer(Channel.UNLIMITED)` or `.buffer(Channel.BUFFERED)`). Unbuffered `callbackFlow` defaults to `Channel.RENDEZVOUS` (capacity 0) and drops sensor/gesture events.

2. **Compose State Management**:
   - Use `collectAsStateWithLifecycle()` from `androidx.lifecycle.compose`.
   - Use `androidx.lifecycle.compose.LocalLifecycleOwner.current` instead of deprecated Compose UI imports.

3. **UniFFI Interop & Error Handling**:
   - Rust exported methods return `Result<T, FlickError>`.
   - Catch `Throwable` in Kotlin when calling FFI methods.
   - Do not panic in Rust FFI code.

4. **Monotonic Clocks**:
   - Use `SystemClock.elapsedRealtime()` for millisecond-level elapsed time on Android.
   - Use `Instant::now()` in Rust for relative timing.

5. **Gradle Build Environment**:
   - Use JDK 17 for Gradle tasks.
   - `org.gradle.java.home` is pre-configured in `android/gradle.properties`.
