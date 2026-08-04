-- AI / STT / TTS provider settings. All default to off/disabled so the app
-- behaves identically to before until the user opts in via Settings.
-- Values are plaintext; local providers (Ollama, Parakeet) need no secret.
INSERT OR IGNORE INTO settings (key, value) VALUES
  ('ai_enabled', 'false'),
  ('ai_ollama_url', 'http://localhost:11434'),
  ('ai_ollama_model', 'qwen2.5:7b'),
  ('stt_enabled', 'false'),
  ('stt_url', 'http://localhost:8000/v1'),
  ('tts_enabled', 'false');
