//! LM Studio client: configuration plus the OpenAI-compatible endpoints we use
//! (`/models`, `/embeddings`, streaming `/chat/completions`).
//! LM Studio defaults to `http://localhost:1234/v1`.

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AiConfig {
    pub base_url: String,
    pub chat_model: String,
    pub embed_model: String,
    /// How many LLM requests to run concurrently for batch work (extraction,
    /// import). Clamped to 1–8 by callers.
    #[serde(default = "default_parallel")]
    pub parallel_requests: usize,
}

fn default_parallel() -> usize {
    4
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            base_url: "http://localhost:1234/v1".to_string(),
            chat_model: String::new(),
            embed_model: String::new(),
            parallel_requests: 4,
        }
    }
}

fn config_file(app: &AppHandle) -> Option<PathBuf> {
    let dir = app.path().app_config_dir().ok()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("onyx-ai.json"))
}

pub fn load_config(app: &AppHandle) -> AiConfig {
    config_file(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_config(app: &AppHandle, cfg: &AiConfig) {
    if let Some(path) = config_file(app) {
        if let Ok(data) = serde_json::to_string_pretty(cfg) {
            let _ = std::fs::write(path, data);
        }
    }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

fn join(base: &str, path: &str) -> String {
    format!("{}/{}", base.trim_end_matches('/'), path.trim_start_matches('/'))
}

// ---- /models ----

#[derive(Deserialize)]
struct ModelsResponse {
    data: Vec<ModelEntry>,
}
#[derive(Deserialize)]
struct ModelEntry {
    id: String,
}

/// List model ids currently available in LM Studio.
pub async fn list_models(base_url: &str) -> Result<Vec<String>, String> {
    let url = join(base_url, "models");
    let resp = client()
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("LM Studio returned HTTP {}", resp.status()));
    }
    let parsed: ModelsResponse = resp
        .json()
        .await
        .map_err(|e| format!("Bad /models response: {e}"))?;
    Ok(parsed.data.into_iter().map(|m| m.id).collect())
}

// ---- /embeddings ----

#[derive(Serialize)]
struct EmbeddingsRequest<'a> {
    model: &'a str,
    input: Vec<String>,
}
#[derive(Deserialize)]
struct EmbeddingsResponse {
    data: Vec<EmbeddingEntry>,
}
#[derive(Deserialize)]
struct EmbeddingEntry {
    embedding: Vec<f32>,
    #[serde(default)]
    index: usize,
}

/// Embed a batch of texts. Returns one vector per input, in input order.
pub async fn embed(cfg: &AiConfig, inputs: Vec<String>) -> Result<Vec<Vec<f32>>, String> {
    if cfg.embed_model.is_empty() {
        return Err("No embedding model configured (set one in Settings).".into());
    }
    if inputs.is_empty() {
        return Ok(vec![]);
    }
    let url = join(&cfg.base_url, "embeddings");
    let body = EmbeddingsRequest {
        model: &cfg.embed_model,
        input: inputs,
    };
    let resp = client()
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Request failed: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("Embeddings HTTP {status}: {text}"));
    }
    let mut parsed: EmbeddingsResponse = resp
        .json()
        .await
        .map_err(|e| format!("Bad /embeddings response: {e}"))?;
    // Restore input order by the returned index.
    parsed.data.sort_by_key(|e| e.index);
    Ok(parsed.data.into_iter().map(|e| e.embedding).collect())
}

// ---- /chat/completions (streaming) ----

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    stream: bool,
}

#[derive(Deserialize)]
struct ChatCompletion {
    choices: Vec<ChatChoice>,
}
#[derive(Deserialize)]
struct ChatChoice {
    message: ChatMessage,
}

/// Non-streaming chat completion — returns the full assistant text. Used for
/// structured outputs (tags, link suggestions, synthesis) that we parse.
pub async fn chat_complete(cfg: &AiConfig, messages: Vec<ChatMessage>) -> Result<String, String> {
    if cfg.chat_model.is_empty() {
        return Err("No chat model configured (set one in Settings).".into());
    }
    let url = join(&cfg.base_url, "chat/completions");
    let body = ChatRequest {
        model: &cfg.chat_model,
        messages: &messages,
        stream: false,
    };
    let resp = client()
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Request failed: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("Chat HTTP {status}: {text}"));
    }
    let parsed: ChatCompletion = resp
        .json()
        .await
        .map_err(|e| format!("Bad chat response: {e}"))?;
    parsed
        .choices
        .into_iter()
        .next()
        .map(|c| c.message.content)
        .ok_or_else(|| "Empty chat response".into())
}

/// Pull the first JSON array out of a model response, tolerating the prose and
/// ``` fences models wrap structured output in. Returns None if there is no
/// bracketed span or it doesn't parse.
pub fn json_array(s: &str) -> Option<Vec<serde_json::Value>> {
    let start = s.find('[')?;
    let end = s.rfind(']')?;
    if end <= start {
        return None;
    }
    serde_json::from_str(&s[start..=end]).ok()
}

#[derive(Serialize, Clone)]
struct TokenEvent {
    id: String,
    delta: String,
}
#[derive(Serialize, Clone)]
struct DoneEvent {
    id: String,
}
#[derive(Serialize, Clone)]
struct ErrorEvent {
    id: String,
    error: String,
}

/// Move the longest valid UTF-8 prefix of `pending` onto `out`, leaving behind
/// only the bytes of a character that is still incomplete. Invalid sequences are
/// replaced and skipped so a corrupt byte can't stall the stream.
fn decode_utf8_prefix(pending: &mut Vec<u8>, out: &mut String) {
    loop {
        match std::str::from_utf8(pending) {
            Ok(s) => {
                out.push_str(s);
                pending.clear();
                return;
            }
            Err(e) => {
                let valid = e.valid_up_to();
                if valid > 0 {
                    // Checked immediately above.
                    out.push_str(std::str::from_utf8(&pending[..valid]).unwrap());
                }
                match e.error_len() {
                    // Genuinely invalid — drop it and keep decoding.
                    Some(n) => {
                        pending.drain(..valid + n);
                        out.push(char::REPLACEMENT_CHARACTER);
                    }
                    // Truncated trailing character — wait for the next chunk.
                    None => {
                        pending.drain(..valid);
                        return;
                    }
                }
            }
        }
    }
}

/// Stream a chat completion, emitting `ai-chat:token` / `ai-chat:done` /
/// `ai-chat:error` events tagged with `request_id`.
pub async fn chat_stream(
    app: AppHandle,
    cfg: AiConfig,
    messages: Vec<ChatMessage>,
    request_id: String,
) {
    if cfg.chat_model.is_empty() {
        let _ = app.emit(
            "ai-chat:error",
            ErrorEvent {
                id: request_id,
                error: "No chat model configured (set one in Settings).".into(),
            },
        );
        return;
    }

    let url = join(&cfg.base_url, "chat/completions");
    let body = ChatRequest {
        model: &cfg.chat_model,
        messages: &messages,
        stream: true,
    };

    let resp = match client().post(&url).json(&body).send().await {
        Ok(r) => r,
        Err(e) => {
            let _ = app.emit(
                "ai-chat:error",
                ErrorEvent {
                    id: request_id,
                    error: format!("Request failed: {e}"),
                },
            );
            return;
        }
    };

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        let _ = app.emit(
            "ai-chat:error",
            ErrorEvent {
                id: request_id,
                error: format!("Chat HTTP {status}: {text}"),
            },
        );
        return;
    }

    let mut stream = resp.bytes_stream();
    let mut buffer = String::new();
    // Bytes of a multi-byte character split across two chunks. Decoding each
    // chunk on its own would turn every such character into replacement chars.
    let mut pending: Vec<u8> = Vec::new();

    while let Some(chunk) = stream.next().await {
        let bytes = match chunk {
            Ok(b) => b,
            Err(e) => {
                let _ = app.emit(
                    "ai-chat:error",
                    ErrorEvent {
                        id: request_id.clone(),
                        error: format!("Stream error: {e}"),
                    },
                );
                return;
            }
        };
        pending.extend_from_slice(&bytes);
        decode_utf8_prefix(&mut pending, &mut buffer);

        // Process complete SSE lines.
        while let Some(nl) = buffer.find('\n') {
            let line = buffer[..nl].trim().to_string();
            buffer.drain(..=nl);
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data == "[DONE]" {
                let _ = app.emit("ai-chat:done", DoneEvent { id: request_id.clone() });
                return;
            }
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(data) {
                if let Some(delta) = json["choices"][0]["delta"]["content"].as_str() {
                    if !delta.is_empty() {
                        let _ = app.emit(
                            "ai-chat:token",
                            TokenEvent {
                                id: request_id.clone(),
                                delta: delta.to_string(),
                            },
                        );
                    }
                }
            }
        }
    }

    let _ = app.emit("ai-chat:done", DoneEvent { id: request_id });
}

#[cfg(test)]
mod tests {
    use super::{decode_utf8_prefix, json_array};

    #[test]
    fn extracts_a_json_array_from_model_prose() {
        assert_eq!(json_array(r#"["a","b"]"#).unwrap().len(), 2);
        // Models routinely wrap the array in explanation and/or a fence.
        let fenced = "Sure! Here you go:\n```json\n[{\"name\":\"x\"}]\n```\nHope that helps.";
        assert_eq!(json_array(fenced).unwrap().len(), 1);
    }

    #[test]
    fn returns_none_when_there_is_no_parseable_array() {
        assert_eq!(json_array("no brackets here"), None);
        assert_eq!(json_array("] backwards ["), None);
        assert_eq!(json_array("[not, valid, json]"), None);
        assert_eq!(json_array("["), None);
        assert_eq!(json_array(""), None);
    }

    #[test]
    fn spans_from_the_first_bracket_to_the_last() {
        // Two arrays in one response: the span covers both, so it only parses
        // when the whole thing is a valid array — otherwise None, not a guess.
        assert_eq!(json_array("[1] and [2]"), None);
        assert_eq!(json_array("[[1],[2]]").unwrap().len(), 2);
    }

    fn decode(chunks: &[&[u8]]) -> String {
        let mut pending = Vec::new();
        let mut out = String::new();
        for c in chunks {
            pending.extend_from_slice(c);
            decode_utf8_prefix(&mut pending, &mut out);
        }
        out
    }

    #[test]
    fn passes_ascii_through() {
        assert_eq!(decode(&[b"hello ", b"world"]), "hello world");
    }

    #[test]
    fn rejoins_a_character_split_across_chunks() {
        // "é" is 0xC3 0xA9; a chunk boundary between them used to yield "ï¿½ï¿½".
        assert_eq!(decode(&[&[b'a', 0xC3], &[0xA9, b'b']]), "aéb");
        // A 4-byte emoji split three ways.
        let emoji = "🎉".as_bytes();
        assert_eq!(decode(&[&emoji[..1], &emoji[1..3], &emoji[3..]]), "🎉");
    }

    #[test]
    fn holds_an_incomplete_tail_until_it_completes() {
        let mut pending = Vec::new();
        let mut out = String::new();
        pending.extend_from_slice(&[b'x', 0xE2, 0x82]); // "x" + 2 of 3 bytes
        decode_utf8_prefix(&mut pending, &mut out);
        assert_eq!(out, "x");
        assert_eq!(pending, vec![0xE2, 0x82]);

        pending.push(0xAC); // completes "€"
        decode_utf8_prefix(&mut pending, &mut out);
        assert_eq!(out, "x€");
        assert!(pending.is_empty());
    }

    #[test]
    fn replaces_invalid_bytes_without_stalling() {
        let mut pending = vec![b'a', 0xFF, b'b'];
        let mut out = String::new();
        decode_utf8_prefix(&mut pending, &mut out);
        assert_eq!(out, "a\u{FFFD}b");
        assert!(pending.is_empty());
    }
}
