#!/usr/bin/env python3
import os
import sys
import json
import urllib.request
import urllib.error

def get_api_keys():
    keys = []
    # Check numbered keys first, then fallback to default GEMINI_API_KEY
    for env_var in ["GEMINI_API_KEY_1", "GEMINI_API_KEY_2", "GEMINI_API_KEY_3", "GEMINI_API_KEY"]:
        val = os.environ.get(env_var, "").strip()
        if val and val not in keys:
            keys.append(val)
    return keys

def analyze_failure(component_name):
    keys = get_api_keys()

    # Read failed logs if present
    log_content = ""
    log_paths = ["ci_logs/failed_logs.txt", "failed_logs.txt", "android_logs.txt"]
    for path in log_paths:
        if os.path.exists(path):
            try:
                with open(path, "r", encoding="utf-8", errors="ignore") as f:
                    log_content = f.read()
                    break
            except Exception:
                pass

    if not log_content:
        log_content = f"CI Step '{component_name}' failed. No specific log file captured."

    # Truncate logs if too large (keep last 30,000 chars)
    if len(log_content) > 30000:
        log_content = log_content[-30000:]

    prompt = f"""You are an elite Systems & Android Engineer specializing in Rust, C++, JNI, and Kotlin Jetpack Compose.
The GitHub Actions CI step '{component_name}' for the 'Flick' project failed.

Analyze the build / test failure below and produce a structured Markdown report:
1. **🔍 Root Cause Diagnosis**: Direct explanation of why it failed.
2. **🛠️ Exact Code Fix**: The exact Kotlin, Rust, C++, or Gradle code diff/patch needed to resolve it.
3. **💡 Long-Term Prevention**: Recommendations to prevent future regressions.

--- LOGS START ---
{log_content}
--- LOGS END ---
"""

    if not keys:
        summary = f"###  Gemini API Keys Missing\nNo `GEMINI_API_KEY_1`, `GEMINI_API_KEY_2`, or `GEMINI_API_KEY` was found in GitHub Repository Secrets.\n\n**Failure Log Snippet**:\n```\n{log_content[:2000]}\n```"
        write_summary(summary)
        return

    analysis_result = None
    last_error = None

    models = [
        "gemini-3.7-flash",
        "gemini-3.6-flash",
        "gemini-3.5-flash",
        "gemini-2.5-flash",
        "gemini-2.0-flash-exp",
        "gemini-2.0-flash",
        "gemini-1.5-flash",
        "gemini-1.5-pro"
    ]

    for idx, key in enumerate(keys, 1):
        for model in models:
            url = f"https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={key}"
            payload = json.dumps({"contents": [{"parts": [{"text": prompt}]}]}).encode("utf-8")
            req = urllib.request.Request(url, data=payload, headers={"Content-Type": "application/json"})

            try:
                print(f"[*] Attempting Gemini API call with Key #{idx} (Model: {model})...")
                with urllib.request.urlopen(req, timeout=30) as resp:
                    data = json.loads(resp.read().decode("utf-8"))
                    text = data["candidates"][0]["content"]["parts"][0]["text"]
                    analysis_result = f"###  Gemini AI Analysis & Auto-Fix ({component_name}) [Key #{idx} | {model}]\n\n{text}"
                    print(f"[+] Gemini API call succeeded with Key #{idx} ({model})!")
                    break
            except urllib.error.HTTPError as e:
                last_error = f"HTTP {e.code}: {e.reason}"
                print(f"[!] Key #{idx} ({model}) failed with {last_error}. Trying next model/key...")
            except Exception as e:
                last_error = str(e)
                print(f"[!] Key #{idx} ({model}) failed with error: {last_error}...")

        if analysis_result:
            break

    if not analysis_result:
        analysis_result = f"### ⚠️ Gemini API Calls Exhausted\nAll {len(keys)} provided Gemini API keys failed or were rate-limited.\nLast error: `{last_error}`\n\n**Log Snippet**:\n```\n{log_content[:2000]}\n```"

    write_summary(analysis_result)

def write_summary(text):
    summary_path = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary_path:
        with open(summary_path, "a", encoding="utf-8") as f:
            f.write(text + "\n\n")
    print(text)

if __name__ == "__main__":
    component = sys.argv[1] if len(sys.argv) > 1 else "CI Pipeline"
    analyze_failure(component)
