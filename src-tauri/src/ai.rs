//! AI, speech-to-text, and text-to-speech integration.
//!
//! All network/audio work lives here (Rust), because the Tauri CSP blocks
//! frontend HTTP and desktop webviews don't reliably support the Web Speech
//! API. The frontend only adds UI affordances and `invoke()`s these commands.
//!
//! - `interpret_command` → local LLM (Ollama) maps free text to a routine plan
//! - `transcribe_audio`  → local STT (OpenAI-compatible, e.g. Parakeet server)
//! - `speak`             → OS-native TTS via the `tts` crate
//!
//! Every feature degrades gracefully: if its server is down or the feature is
//! disabled in Settings, commands return a clear error and the caller falls
//! back to the existing typed/notification behavior.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::db::DbExt;
use crate::platform::get_setting;

// --- settings --------------------------------------------------------------

/// Pulls a setting as bool (anything not "true" is false).
async fn setting_bool(pool: &sqlx::SqlitePool, key: &str) -> bool {
    get_setting(pool, key, "false").await.unwrap_or_default() == "true"
}

// --- types -----------------------------------------------------------------

/// The LLM's parsed plan: which routine to run and with what argument.
/// `arg` is the single numeric parameter routines take (rounds for focus,
/// minutes for relax/meditation/timer).
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiPlan {
    /// Routine key: focus | relax | meditation | learning | stopwatch | gaming | cancel.
    pub action: String,
    /// Numeric argument (rounds or minutes). None for open-ended / cancel.
    pub arg: Option<i64>,
    /// Short human-readable reason, shown in the UI confirmation row.
    pub explanation: String,
}

/// OpenAI-compatible transcription response shape (Parakeet FastAPI, Whisper, etc.).
#[derive(Deserialize)]
struct TranscriptionResponse {
    text: String,
}

// --- TTS state -------------------------------------------------------------

/// Lazily-initialized TTS backend, held in app state. Constructing a TTS
/// instance is relatively expensive (it loads OS voices), so we do it once.
pub struct TtsState(pub Mutex<Option<tts::Tts>>);

impl Default for TtsState {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

// --- commands --------------------------------------------------------------

/// Maps free-form text (typed or transcribed) to a routine plan via a local
/// Ollama model. Returns a plan the UI can confirm-and-run.
#[tauri::command]
pub async fn interpret_command(app: AppHandle, text: String) -> Result<AiPlan, String> {
    let pool = app.db()?;
    if !setting_bool(&pool, "ai_enabled").await {
        return Err("AI is disabled in Settings".into());
    }
    let url = get_setting(&pool, "ai_ollama_url", "http://localhost:11434").await?;
    let model = get_setting(&pool, "ai_ollama_model", "qwen2.5:7b").await?;

    let prompt = build_prompt(&text);

    // Ollama chat API. `format: "json"` asks the model to emit valid JSON.
    let body = serde_json::json!({
        "model": model,
        "stream": false,
        "format": "json",
        "messages": [
            { "role": "system", "content": SYSTEM_PROMPT },
            { "role": "user", "content": prompt }
        ]
    });

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .post(format!("{}/api/chat", url.trim_end_matches('/')))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Ollama request failed: {e}. Is `ollama serve` running?"))?;

    if !resp.status().is_success() {
        return Err(format!("Ollama returned HTTP {}", resp.status()));
    }

    let payload: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let content = payload["message"]["content"]
        .as_str()
        .ok_or("Ollama response missing message.content")?;

    parse_plan(content)
}

/// Transcribes a recorded audio file via an OpenAI-compatible STT endpoint
/// (default: a local Parakeet server). Returns the transcribed text.
#[tauri::command]
pub async fn transcribe_audio(app: AppHandle, audio_path: String) -> Result<String, String> {
    let pool = app.db()?;
    if !setting_bool(&pool, "stt_enabled").await {
        return Err("Speech-to-text is disabled in Settings".into());
    }
    let url = get_setting(&pool, "stt_url", "http://localhost:8000/v1").await?;

    let file_bytes =
        std::fs::read(&audio_path).map_err(|e| format!("Could not read recording: {e}"))?;

    // Some part is needed to give the multipart upload a filename + content-type.
    let part = reqwest::multipart::Part::bytes(file_bytes)
        .file_name("recording.wav")
        .mime_str("audio/wav")
        .map_err(|e| e.to_string())?;
    let form = reqwest::multipart::Form::new().part("file", part);

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .post(format!(
            "{}/audio/transcriptions",
            url.trim_end_matches('/')
        ))
        .multipart(form)
        .send()
        .await
        .map_err(|e| format!("STT request failed: {e}. Is the Parakeet server running?"))?;

    if !resp.status().is_success() {
        return Err(format!("STT returned HTTP {}", resp.status()));
    }

    let parsed: TranscriptionResponse = resp.json().await.map_err(|e| e.to_string())?;
    Ok(parsed.text.trim().to_owned())
}

/// Speaks text through the OS-native voice (Windows SAPI / macOS AVSpeech /
/// Linux Speech Dispatcher). Respects the `tts_enabled` setting.
#[tauri::command]
pub async fn speak(app: AppHandle, text: String) -> Result<(), String> {
    let pool = app.db()?;
    if !setting_bool(&pool, "tts_enabled").await {
        return Ok(());
    }
    speak_internal(&app, &text)
}

/// Internal speak, callable from timer.rs phase transitions without the
/// `#[tauri::command]` wrapper. Checks the enabled flag then speaks.
pub fn speak_if_enabled(app: &AppHandle, text: &str) {
    let app = app.clone();
    let text = text.to_owned();
    tauri::async_runtime::spawn(async move {
        let pool = match app.db() {
            Ok(p) => p,
            Err(_) => return,
        };
        if setting_bool(&pool, "tts_enabled").await {
            let _ = speak_internal(&app, &text);
        }
    });
}

fn speak_internal(app: &AppHandle, text: &str) -> Result<(), String> {
    let state = app.state::<TtsState>();
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    if guard.is_none() {
        let tts = tts::Tts::default().map_err(|e| format!("TTS init failed: {e}"))?;
        *guard = Some(tts);
    }
    if let Some(tts) = guard.as_mut() {
        tts.speak(text, false)
            .map_err(|e| format!("TTS speak failed: {e}"))?;
    }
    Ok(())
}

// --- prompt engineering ----------------------------------------------------

/// System prompt: teaches the model the available routines and demands strict JSON.
const SYSTEM_PROMPT: &str = "\
You are the command interpreter for Trackit, a desktop focus app. \
Map the user's request to ONE routine. Respond ONLY with a JSON object, no prose.

Available routines:
- focus: Pomodoro-style focus blocks. arg = number of rounds (2-4). Each round is 25 min focus + a break.
- relax: a restorative timed break. arg = minutes (5-30).
- meditation: a quiet timed block. arg = minutes (5-20).
- learning: open-ended study/practice tracker. No arg.
- stopwatch: open-ended elapsed-time tracker. No arg.
- gaming: open-ended gaming session tracker. No arg.
- cancel: stop the currently running routine. No arg.

Rules:
- Pick the single best-matching routine.
- For focus, infer rounds from intent (\"a quick one\" → 2, \"deep session\" → 4, default 3). If minutes are given instead, round up to rounds of 25 min, clamped 2-4.
- For relax/meditation, pick a sensible default duration if unspecified (relax 15, meditation 10).
- If the user wants to stop/end/cancel, action = cancel.

Respond in exactly this shape:
{\"action\":\"focus\",\"arg\":3,\"explanation\":\"Starting 3 focus rounds.\"}";

fn build_prompt(user_text: &str) -> String {
    format!("User request: {user_text}")
}

/// Parses the model's JSON content into an AiPlan, tolerating trivial noise
/// (leading/trailing prose) by extracting the first {...} block.
fn parse_plan(content: &str) -> Result<AiPlan, String> {
    let json_str =
        extract_json(content).ok_or_else(|| format!("Model did not return JSON: {content}"))?;
    let plan: AiPlan =
        serde_json::from_str(&json_str).map_err(|e| format!("Could not parse plan: {e}"))?;
    if plan.action.trim().is_empty() {
        return Err("Plan had no action".into());
    }
    Ok(plan)
}

/// Finds the first balanced `{...}` substring (models occasionally wrap JSON in prose).
fn extract_json(s: &str) -> Option<String> {
    let start = s.find('{')?;
    let mut depth = 0i32;
    for (i, ch) in s[start..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(s[start..=start + i].to_owned());
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_plain_json() {
        let p = parse_plan(r#"{"action":"focus","arg":3,"explanation":"x"}"#).unwrap();
        assert_eq!(p.action, "focus");
        assert_eq!(p.arg, Some(3));
    }

    #[test]
    fn extracts_json_wrapped_in_prose() {
        let p = parse_plan(
            r#"Sure! {"action":"relax","arg":15,"explanation":"15-min break"} Hope that helps."#,
        )
        .unwrap();
        assert_eq!(p.action, "relax");
        assert_eq!(p.arg, Some(15));
    }

    #[test]
    fn rejects_missing_action() {
        assert!(parse_plan(r#"{"action":"","arg":1,"explanation":"x"}"#).is_err());
    }
}
