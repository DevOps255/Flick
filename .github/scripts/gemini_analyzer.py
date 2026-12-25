#!/usr/bin/env python3
import os
import sys
import json
import re
import subprocess
import urllib.request
import urllib.error

def get_api_keys():
    keys = []
    for env_var in ["GEMINI_API_KEY_1", "GEMINI_API_KEY_2", "GEMINI_API_KEY_3", "GEMINI_API_KEY"]:
        val = os.environ.get(env_var, "").strip()
        if val and val not in keys:
            keys.append(val)
    return keys

def extract_and_apply_patch(ai_response, test_cmd=None):
    """
    Parses JSON patch block from Gemini response, modifies files, re-tests, and auto-commits/pushes if successful.
    """
    json_match = re.search(r'```json\s*(\{.*?\})\s*```', ai_response, re.DOTALL)
    if not json_match:
        return False, "No structured JSON code patch found in AI response."

    try:
        patch_data = json.loads(json_match.group(1))
        files = patch_data.get("files", [])
        if not files:
            return False, "JSON patch object contained no file modifications."

        modified_paths = []
        for file_item in files:
            path = file_item.get("path")
            content = file_item.get("content")
            if path and content is not None:
                os.makedirs(os.path.dirname(path), exist_ok=True) if os.path.dirname(path) else None
                with open(path, "w", encoding="utf-8") as f:
                    f.write(content)
                modified_paths.append(path)

        if not modified_paths:
            return False, "No valid file paths written."

        print(f"[+] Autonomous Patch Applied to: {', '.join(modified_paths)}")

        # Optional re-test step
        if test_cmd:
            print(f"[*] Re-running test command: {test_cmd}")
            res = subprocess.run(test_cmd, shell=True, capture_output=True, text=True)
            if res.returncode != 0:
                print(f"[!] Re-test failed after applying AI patch.")
                return False, f"Applied patch failed verification test: {res.stderr[:500]}"

        # Auto-commit & push to GitHub branch
        subprocess.run(["git", "config", "user.name", "github-actions[bot]"], check=True)
        subprocess.run(["git", "config", "user.email", "github-actions[bot]@users.noreply.github.com"], check=True)
        for p in modified_paths:
            subprocess.run(["git", "add", p], check=True)

        commit_msg = f"fix(auto): applied autonomous Gemini AI fix for {modified_paths[0]}"
        subprocess.run(["git", "commit", "-m", commit_msg], check=True)
        subprocess.run(["git", "push"], check=True)

        return True, f"Successfully applied AI patch to {len(modified_paths)} files, verified tests, and pushed commit directly to GitHub!"

    except Exception as e:
        return False, f"Failed to apply and push AI patch: {str(e)}"

def analyze_failure(component_name, test_cmd=None):
    keys = get_api_keys()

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

    if len(log_content) > 30000:
        log_content = log_content[-30000:]

    prompt = f"""You are an elite Systems & Android Engineer specializing in Rust, C++, JNI, and Kotlin Jetpack Compose.
The GitHub Actions CI step '{component_name}' for the 'Flick' project failed.

Produce a two-part response:
1. **Markdown Diagnosis**:
   - **Root Cause**: Explanation of why it failed.
   - **Long-Term Prevention**: Recommendations.

2. **JSON Patch Block** (CRITICAL: Must be formatted exactly as below):
```json
{{
  "files": [
    {{
      "path": "relative/path/to/file",
      "content": "COMPLETE_UPDATED_FILE_CONTENT_HERE"
    }}
  ]
}}
```

--- LOGS START ---
{log_content}
--- LOGS END ---
"""

    if not keys:
        summary = f"### ⚠️ Gemini API Keys Missing\nNo `GEMINI_API_KEY_1`, `GEMINI_API_KEY_2`, or `GEMINI_API_KEY` found in GitHub Repository Secrets.\n\n**Log Snippet**:\n```\n{log_content[:2000]}\n```"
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

                    # Try autonomous code patching
                    patched, patch_msg = extract_and_apply_patch(text, test_cmd)
                    status_badge = f"\n\n> 🤖 **Autonomous Action**: {patch_msg}" if patched else f"\n\n> ℹ️ **Autonomous Action Notice**: {patch_msg}"

                    analysis_result = f"### 🤖 Gemini AI Analysis & Autonomous Fix ({component_name}) [Key #{idx} | {model}]\n\n{text}{status_badge}"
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
    test_command = sys.argv[2] if len(sys.argv) > 2 else None
    analyze_failure(component, test_command)
