# Contributing to Flick

Thank you for your interest in contributing to **Flick**! Flick is an open-source, high-speed, local peer-to-peer file sharing application built with Rust and Kotlin Jetpack Compose.

---

## 🚀 Quick Start Guide

### Prerequisites
- **Android Studio** (2024.1+ recommended) or **IntelliJ IDEA**.
- **JDK 17** (Temurin or Zulu).
- **Rust Toolchain** (1.75+ with `clippy` and `rustfmt`).

### Building Locally

1. **Clone the Repository**:
   ```bash
   git clone https://github.com/your-username/Flick.git
   cd Flick
   ```

2. **Run Rust Verification**:
   ```bash
   cargo check --workspace --all-targets
   cargo test --workspace --all
   cargo clippy --workspace --all-targets -- -D warnings
   ```

3. **Run Android Verification**:
   ```bash
   cd android
   # Ensure JAVA_HOME points to JDK 17
   ./gradlew app:testDebugUnitTest
   ./gradlew lintDebug
   ./gradlew app:assembleDebug
   ```

---

## 📐 Code Style & Conventions

- **Kotlin**: Follow official Kotlin coding style. Format with `.editorconfig`. Ensure all `callbackFlow` handles are buffered (`.buffer(Channel.UNLIMITED)`).
- **Rust**: Format with `cargo fmt`. Pass `cargo clippy` without warnings.
- **Git Commit Messages**: Use Conventional Commits format (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `ci:`).

---

## 🤖 Working with AI Agents

If you are using AI coding assistants (Cursor, Claude, Copilot, Gemini) on this repository, please review `AGENT.md` and `.github/copilot-instructions.md` for specific architectural and concurrency guidelines.
