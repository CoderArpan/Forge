//! Universal AI Drawing & Agent Bridge for FORGE.
//!
//! Allows connecting any AI provider (Offline Built-in, Ollama local LLMs, OpenAI-compatible,
//! Google Gemini, or Anthropic Claude) to generate structured drawing strokes, vector paths,
//! layers, and 3D objects directly on the FORGE canvas.

use crate::{ForgeError, ForgeResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::process::Command;

/// Supported AI provider backends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AiProviderKind {
    /// Zero-config built-in procedural AI drawer (works offline with no API key).
    #[default]
    OfflineDemo,
    /// Any OpenAI-compatible `/v1/chat/completions` endpoint (OpenAI, Ollama, LM Studio, OpenRouter).
    OpenAiCompatible,
    /// Google Gemini `generateContent` REST API.
    Gemini,
    /// Anthropic Claude `/v1/messages` REST API.
    Anthropic,
}

impl AiProviderKind {
    pub const ALL: [Self; 4] = [
        Self::OfflineDemo,
        Self::OpenAiCompatible,
        Self::Gemini,
        Self::Anthropic,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::OfflineDemo => "Built-in Offline AI",
            Self::OpenAiCompatible => "OpenAI / Ollama / Local",
            Self::Gemini => "Google Gemini",
            Self::Anthropic => "Anthropic Claude",
        }
    }

    #[must_use]
    pub const fn default_endpoint(self) -> &'static str {
        match self {
            Self::OfflineDemo => "local://forge-offline",
            Self::OpenAiCompatible => "http://localhost:11434/v1/chat/completions",
            Self::Gemini => {
                "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.0-flash:generateContent"
            }
            Self::Anthropic => "https://api.anthropic.com/v1/messages",
        }
    }

    #[must_use]
    pub const fn default_model(self) -> &'static str {
        match self {
            Self::OfflineDemo => "forge-sketch-v1",
            Self::OpenAiCompatible => "llama3.2",
            Self::Gemini => "gemini-2.0-flash",
            Self::Anthropic => "claude-3-5-sonnet-latest",
        }
    }
}

/// Runtime connection settings for an external or local AI model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiConnectionConfig {
    pub provider: AiProviderKind,
    pub endpoint_url: String,
    pub model: String,
    #[serde(default)]
    pub api_key: String,
}

impl Default for AiConnectionConfig {
    fn default() -> Self {
        Self {
            provider: AiProviderKind::OfflineDemo,
            endpoint_url: AiProviderKind::OfflineDemo.default_endpoint().to_owned(),
            model: AiProviderKind::OfflineDemo.default_model().to_owned(),
            api_key: String::new(),
        }
    }
}

/// A single drawing or scene action emitted by an AI model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AiDrawAction {
    AddLayer {
        name: String,
        #[serde(default)]
        blend_mode: Option<String>,
    },
    AddAnimationLayer {
        name: String,
        #[serde(default)]
        fps: Option<f32>,
        #[serde(default)]
        frame_count: Option<u32>,
        #[serde(default)]
        onion_skin: Option<bool>,
        #[serde(default)]
        blend_mode: Option<String>,
    },
    SetFrame {
        frame: u32,
    },
    ImportImage {
        path: String,
        #[serde(default)]
        layer_name: Option<String>,
        #[serde(default)]
        blend_mode: Option<String>,
    },
    LinearGradient {
        from: [f32; 2],
        to: [f32; 2],
        color_start: [u8; 4],
        color_end: [u8; 4],
    },
    RadialGradient {
        cx: f32,
        cy: f32,
        radius: f32,
        inner_color: [u8; 4],
        outer_color: [u8; 4],
    },
    Rect {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        color: [u8; 4],
        #[serde(default = "default_true")]
        filled: bool,
        #[serde(default = "default_one")]
        stroke_width: f32,
    },
    Polygon {
        points: Vec<[f32; 2]>,
        color: [u8; 4],
        #[serde(default = "default_true")]
        filled: bool,
        #[serde(default = "default_one")]
        stroke_width: f32,
    },
    Stroke {
        points: Vec<[f32; 2]>,
        color: [u8; 4],
        size: f32,
        #[serde(default = "default_one")]
        opacity: f32,
    },
    Circle {
        cx: f32,
        cy: f32,
        radius: f32,
        color: [u8; 4],
        #[serde(default = "default_true")]
        filled: bool,
    },
    Add3DPrimitive {
        primitive: String,
        name: String,
        color: [u8; 4],
        position: [f32; 3],
    },
}

const fn default_one() -> f32 {
    1.0
}

const fn default_true() -> bool {
    true
}

/// Structured drawing plan returned by an AI model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiPlanResponse {
    #[serde(default)]
    pub summary: String,
    pub actions: Vec<AiDrawAction>,
}

/// Parse an AI response string into an [`AiPlanResponse`], stripping optional markdown code fences.
pub fn parse_ai_draw_plan(raw: &str) -> ForgeResult<AiPlanResponse> {
    let trimmed = raw.trim();
    let json_slice = if let Some(start) = trimmed.find('{')
        && let Some(end) = trimmed.rfind('}')
        && end >= start
    {
        &trimmed[start..=end]
    } else {
        trimmed
    };

    serde_json::from_str::<AiPlanResponse>(json_slice).map_err(|e| {
        ForgeError::Serialization(format!("AI response did not match FORGE draw schema: {e}"))
    })
}

/// Execute a user prompt against the configured AI provider and return a drawing plan.
pub fn execute_ai_prompt(
    config: &AiConnectionConfig,
    prompt: &str,
    canvas_w: u32,
    canvas_h: u32,
) -> ForgeResult<AiPlanResponse> {
    if config.provider == AiProviderKind::OfflineDemo {
        return Ok(run_offline_ai_sketch(prompt, canvas_w, canvas_h));
    }

    let system_prompt = format!(
        "You are an illustration & anime AI inside FORGE. Canvas size is {canvas_w}x{canvas_h} pixels. \
         Respond ONLY with valid JSON matching: \
         {{\"summary\":\"...\",\"actions\":[...]}}. \
         Supported action types: \
         add_layer(name,blend_mode?), add_animation_layer(name,fps?,frame_count?,onion_skin?,blend_mode?), \
         set_frame(frame), import_image(path,layer_name?,blend_mode?), \
         linear_gradient(from,to,color_start,color_end), radial_gradient(cx,cy,radius,inner_color,outer_color), \
         rect(x,y,width,height,color,filled?,stroke_width?), polygon(points,color,filled?,stroke_width?), \
         stroke(points,color,size,opacity?), circle(cx,cy,radius,color,filled?), add_3d_primitive(primitive,name,color,position)."
    );

    let body = match config.provider {
        AiProviderKind::OfflineDemo => unreachable!(),
        AiProviderKind::OpenAiCompatible => json!({
            "model": config.model,
            "messages": [
                { "role": "system", "content": system_prompt },
                { "role": "user", "content": prompt }
            ],
            "temperature": 0.4
        }),
        AiProviderKind::Gemini => json!({
            "contents": [{
                "parts": [{ "text": format!("{system_prompt}\n\nUser request: {prompt}") }]
            }]
        }),
        AiProviderKind::Anthropic => json!({
            "model": config.model,
            "max_tokens": 2048,
            "system": system_prompt,
            "messages": [{ "role": "user", "content": prompt }]
        }),
    };

    let body_str = serde_json::to_string(&body)
        .map_err(|e| ForgeError::Serialization(format!("failed to encode AI request: {e}")))?;

    let mut cmd = Command::new("curl");
    cmd.arg("-sS")
        .arg("-X")
        .arg("POST")
        .arg(&config.endpoint_url)
        .arg("-H")
        .arg("Content-Type: application/json");

    if !config.api_key.trim().is_empty() {
        match config.provider {
            AiProviderKind::OpenAiCompatible => {
                cmd.arg("-H")
                    .arg(format!("Authorization: Bearer {}", config.api_key.trim()));
            }
            AiProviderKind::Gemini => {
                cmd.arg("-H")
                    .arg(format!("x-goog-api-key: {}", config.api_key.trim()));
            }
            AiProviderKind::Anthropic => {
                cmd.arg("-H")
                    .arg(format!("x-api-key: {}", config.api_key.trim()))
                    .arg("-H")
                    .arg("anthropic-version: 2023-06-01");
            }
            AiProviderKind::OfflineDemo => {}
        }
    }

    cmd.arg("-d").arg(&body_str);

    let output = cmd.output().map_err(|e| {
        ForgeError::Io(std::io::Error::new(
            e.kind(),
            format!("failed to invoke curl for AI request: {e}"),
        ))
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ForgeError::Io(std::io::Error::other(format!(
            "AI HTTP request failed: {stderr}"
        ))));
    }

    let resp_text = String::from_utf8_lossy(&output.stdout);
    let resp_json: Value = serde_json::from_str(&resp_text)
        .map_err(|e| ForgeError::Serialization(format!("invalid JSON from AI endpoint: {e}")))?;

    if let Some(err) = resp_json.get("error") {
        return Err(ForgeError::Serialization(format!(
            "AI provider error: {err}"
        )));
    }

    let content = match config.provider {
        AiProviderKind::OpenAiCompatible => resp_json["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or(""),
        AiProviderKind::Gemini => resp_json["candidates"][0]["content"]["parts"][0]["text"]
            .as_str()
            .unwrap_or(""),
        AiProviderKind::Anthropic => resp_json["content"][0]["text"].as_str().unwrap_or(""),
        AiProviderKind::OfflineDemo => "",
    };

    parse_ai_draw_plan(content)
}

fn run_offline_ai_sketch(prompt: &str, canvas_w: u32, canvas_h: u32) -> AiPlanResponse {
    let w = canvas_w as f32;
    let h = canvas_h as f32;
    let lower = prompt.to_lowercase();

    if lower.contains("3d") || lower.contains("cube") || lower.contains("sphere") {
        return AiPlanResponse {
            summary: format!("Offline AI created 3D scene for: {prompt}"),
            actions: vec![
                AiDrawAction::Add3DPrimitive {
                    primitive: "Sphere".to_owned(),
                    name: "AI Hero Sphere".to_owned(),
                    color: [242, 201, 76, 255],
                    position: [0.0, 0.4, 0.0],
                },
                AiDrawAction::Add3DPrimitive {
                    primitive: "Torus".to_owned(),
                    name: "AI Orbit Ring".to_owned(),
                    color: [45, 156, 219, 255],
                    position: [0.0, -0.2, 0.0],
                },
            ],
        };
    }

    // Default: expressive sunset / anime-style landscape sketch
    AiPlanResponse {
        summary: format!("Offline AI sketched illustration for: {prompt}"),
        actions: vec![
            AiDrawAction::AddLayer {
                name: "AI Illustration".to_owned(),
                blend_mode: None,
            },
            AiDrawAction::LinearGradient {
                from: [0.0, 0.0],
                to: [0.0, h * 0.72],
                color_start: [28, 34, 72, 255],
                color_end: [242, 128, 92, 255],
            },
            AiDrawAction::RadialGradient {
                cx: w * 0.5,
                cy: h * 0.34,
                radius: (w.min(h) * 0.24).max(40.0),
                inner_color: [255, 224, 130, 220],
                outer_color: [255, 160, 80, 0],
            },
            AiDrawAction::Stroke {
                points: vec![
                    [w * 0.05, h * 0.72],
                    [w * 0.28, h * 0.48],
                    [w * 0.52, h * 0.68],
                    [w * 0.76, h * 0.42],
                    [w * 0.95, h * 0.72],
                ],
                color: [45, 58, 92, 255],
                size: 14.0,
                opacity: 1.0,
            },
            AiDrawAction::Stroke {
                points: vec![
                    [w * 0.08, h * 0.80],
                    [w * 0.35, h * 0.76],
                    [w * 0.65, h * 0.82],
                    [w * 0.92, h * 0.77],
                ],
                color: [39, 174, 96, 255],
                size: 18.0,
                opacity: 0.9,
            },
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fenced_json_ai_plan_and_runs_offline_demo() {
        let fenced = "Here is the drawing:\n```json\n{\"summary\":\"ok\",\"actions\":[{\"type\":\"add_layer\",\"name\":\"AI\"},{\"type\":\"circle\",\"cx\":100,\"cy\":100,\"radius\":20,\"color\":[255,0,0,255],\"filled\":true}]}\n```";
        let plan = parse_ai_draw_plan(fenced).expect("fenced JSON should parse");
        assert_eq!(plan.actions.len(), 2);

        let offline =
            execute_ai_prompt(&AiConnectionConfig::default(), "sunset mountain", 1280, 720)
                .expect("offline AI should succeed");
        assert!(offline.actions.len() >= 3);
    }
}
