//! Separate local cleanup process. Accepts one JSON request per line and writes
//! one JSON reply per line. The model and context live for the process lifetime.

use std::io::{BufRead, Write};
use std::num::NonZeroU32;

use anyhow::{ensure, Context, Result};
use llama_cpp_2::context::{params::LlamaContextParams, LlamaContext};
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{AddBos, LlamaChatMessage, LlamaChatTemplate, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use llama_cpp_2::TokenToStringError;
use serde::{Deserialize, Serialize};

const CONTEXT_SIZE: u32 = 4096;

#[derive(Deserialize)]
struct Msg {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct Request {
    #[serde(default)]
    messages: Vec<Msg>,
    #[serde(default)]
    system: String,
    #[serde(default)]
    user: String,
    #[serde(default = "default_max")]
    max_tokens: i32,
}

impl Request {
    fn messages(self) -> Result<(Vec<LlamaChatMessage>, bool)> {
        let messages = if self.messages.is_empty() {
            vec![
                Msg {
                    role: "system".into(),
                    content: self.system,
                },
                Msg {
                    role: "user".into(),
                    content: self.user,
                },
            ]
        } else {
            self.messages
        };
        let has_system = messages
            .first()
            .is_some_and(|message| message.role == "system");
        let messages = messages
            .into_iter()
            .map(|message| LlamaChatMessage::new(message.role, message.content))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| anyhow::anyhow!("cleanup messages contain a NUL character"))?;
        Ok((messages, has_system))
    }
}

fn default_max() -> i32 {
    400
}

#[derive(Serialize)]
struct Response {
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn main() -> Result<()> {
    let model_path = std::env::args_os()
        .nth(1)
        .or_else(|| std::env::var_os("VOICEFLOW_LLM_MODEL"))
        .or_else(|| std::env::var_os("WHIMPR_LLM_MODEL"))
        .context("model path required (argv[1] or VOICEFLOW_LLM_MODEL)")?;

    let backend = LlamaBackend::init()?;
    let model_params = LlamaModelParams::default().with_n_gpu_layers(999);
    let model = LlamaModel::load_from_file(&backend, model_path, &model_params)
        .context("could not load cleanup model")?;
    let mut generator = Generator::new(&backend, &model)?;

    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let result = serde_json::from_str::<Request>(&line)
            .map_err(|_| anyhow::anyhow!("invalid cleanup request JSON"))
            .and_then(|request| generator.generate(request));
        let response = match result {
            Ok(text) => Response { text, error: None },
            Err(error) => Response {
                text: String::new(),
                error: Some(format!("{error:#}")),
            },
        };
        serde_json::to_writer(&mut stdout, &response)?;
        stdout.write_all(b"\n")?;
        stdout.flush()?;
    }
    Ok(())
}

struct Generator<'model> {
    model: &'model LlamaModel,
    context: LlamaContext<'model>,
    template: LlamaChatTemplate,
    system_prefix: Vec<LlamaToken>,
}

impl<'model> Generator<'model> {
    fn new(backend: &LlamaBackend, model: &'model LlamaModel) -> Result<Self> {
        let context = model.new_context(
            backend,
            LlamaContextParams::default()
                .with_n_ctx(NonZeroU32::new(CONTEXT_SIZE))
                .with_n_batch(512),
        )?;
        let template = model
            .chat_template(None)
            .or_else(|_| LlamaChatTemplate::new("chatml"))?;
        Ok(Self {
            model,
            context,
            template,
            system_prefix: Vec::new(),
        })
    }

    fn generate(&mut self, request: Request) -> Result<String> {
        let limit = request.max_tokens;
        let (messages, has_system) = request.messages()?;
        let prompt = self
            .model
            .apply_chat_template(&self.template, &messages, true)?;
        let tokens = self.model.str_to_token(&prompt, AddBos::Always)?;
        let max_tokens = generation_budget(
            tokens.len(),
            limit,
            self.context.n_ctx().min(CONTEXT_SIZE) as usize,
        )?;
        // Compare tokens from both renderings so a tokenizer merge at the
        // system/user boundary cannot cause reuse of the wrong KV positions.
        let prefix = if has_system {
            self.model
                .apply_chat_template(&self.template, &messages[..1], false)
                .ok()
                .and_then(|system| self.model.str_to_token(&system, AddBos::Always).ok())
                .map_or(0, |system| {
                    common_prefix(&system, &tokens).min(tokens.len() - 1)
                })
        } else {
            0
        };
        let mut reused = common_prefix(&self.system_prefix, &tokens[..prefix]);
        if reused == 0
            || !self
                .context
                .clear_kv_cache_seq(Some(0), Some(reused as u32), None)?
        {
            self.context.clear_kv_cache();
            reused = 0;
        }

        self.system_prefix.clear();
        let result = self.decode(&tokens, reused, max_tokens);
        if result.is_ok() {
            self.system_prefix.extend_from_slice(&tokens[..prefix]);
        } else {
            // A partially decoded batch has no reliable cache state.
            self.context.clear_kv_cache();
        }
        result
    }

    fn decode(&mut self, tokens: &[LlamaToken], start: usize, max_tokens: usize) -> Result<String> {
        let batch_size = self.context.n_batch() as usize;
        let mut batch = LlamaBatch::new(batch_size, 1);
        let mut position = start;
        for chunk in tokens[start..].chunks(batch_size) {
            batch.clear();
            for &token in chunk {
                batch.add(token, position as i32, &[0], position == tokens.len() - 1)?;
                position += 1;
            }
            self.context.decode(&mut batch)?;
        }

        let mut sampler = LlamaSampler::greedy();
        let mut bytes = Vec::new();
        // The last allowed token still has to be decoded so we can check
        // whether the next token ends the response.
        for _ in 0..max_tokens {
            let token = sampler.sample(&self.context, batch.n_tokens() - 1);
            if self.model.is_eog_token(token) {
                return Ok(finish_text(&bytes));
            }
            sampler.accept(token);
            bytes.extend(token_bytes(self.model, token)?);
            batch.clear();
            batch.add(token, position as i32, &[0], true)?;
            self.context.decode(&mut batch)?;
            position += 1;
        }
        let next = sampler.sample(&self.context, batch.n_tokens() - 1);
        ensure!(
            self.model.is_eog_token(next),
            "cleanup reached max_tokens ({max_tokens}) before the end of the response"
        );
        Ok(finish_text(&bytes))
    }
}

fn token_bytes(model: &LlamaModel, token: LlamaToken) -> Result<Vec<u8>, TokenToStringError> {
    match model.token_to_piece_bytes(token, 128, true, None) {
        Err(TokenToStringError::InsufficientBufferSpace(required)) => {
            model.token_to_piece_bytes(token, required.unsigned_abs() as usize, true, None)
        }
        piece => piece,
    }
}

fn common_prefix<T: PartialEq>(left: &[T], right: &[T]) -> usize {
    left.iter()
        .zip(right)
        .take_while(|(left, right)| left == right)
        .count()
}

fn generation_budget(prompt: usize, output: i32, context: usize) -> Result<usize> {
    ensure!(output > 0, "max_tokens must be positive");
    ensure!(prompt != 0, "cleanup prompt contains no tokens");
    let output = output as usize;
    ensure!(
        output <= context.saturating_sub(prompt),
        "prompt too long for {context}-token context ({prompt} prompt tokens plus {output} output tokens)"
    );
    Ok(output)
}

fn finish_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    static MODEL_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn oversized_prompt_is_rejected_with_room_reserved_for_output() {
        assert_eq!(generation_budget(4095, 1, 4096).unwrap(), 1);
        assert!(generation_budget(4096, 1, 4096)
            .unwrap_err()
            .to_string()
            .contains("prompt too long"));
        assert!(generation_budget(3900, 400, 4096).is_err());
        assert!(generation_budget(1, -1, 4096).is_err());
    }

    #[test]
    fn joins_token_bytes_before_decoding_a_split_character() {
        let pieces: [&[u8]; 2] = [b"caf\xc3", b"\xa9"];
        assert!(pieces
            .iter()
            .all(|piece| std::str::from_utf8(piece).is_err()));
        assert_eq!(finish_text(&pieces.concat()), "café");
    }

    #[test]
    fn reusable_prefix_stops_before_any_changed_tokens() {
        assert_eq!(common_prefix(&[1, 2, 3, 4], &[1, 2, 8, 4]), 2);
        assert_eq!(common_prefix(&[1, 2], &[1, 2, 3]), 2);
        assert_eq!(common_prefix(&[1, 2], &[]), 0);
    }

    #[test]
    #[ignore = "requires SONOR_TEST_LLM_MODEL"]
    fn model_rejects_oversized_request_and_reuses_context_for_valid_requests() {
        let _guard = MODEL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let path = std::env::var_os("SONOR_TEST_LLM_MODEL").unwrap();
        let backend = LlamaBackend::init().unwrap();
        let model =
            LlamaModel::load_from_file(&backend, path, &LlamaModelParams::default()).unwrap();
        let split = ["🧪", "🦥", "🪿", "𐍈"]
            .into_iter()
            .find_map(|character| {
                let pieces: Vec<_> = model
                    .str_to_token(character, AddBos::Never)
                    .unwrap()
                    .into_iter()
                    .map(|token| token_bytes(&model, token).unwrap())
                    .collect();
                pieces
                    .iter()
                    .any(|piece| std::str::from_utf8(piece).is_err())
                    .then_some((character, pieces))
            })
            .expect("expected the local tokenizer to split a UTF-8 character across tokens");
        assert_eq!(finish_text(&split.1.concat()), split.0);

        let mut generator = Generator::new(&backend, &model).unwrap();
        let request = |user: String| Request {
            messages: Vec::new(),
            system: "Correct punctuation. Return only the corrected text.".into(),
            user,
            max_tokens: 64,
        };

        let long = generator.generate(request("The rain stopped. ".repeat(2_000)));
        assert!(long.unwrap_err().to_string().contains("prompt too long"));

        let first = generator
            .generate(request("the train has left".into()))
            .unwrap();
        assert!(!first.is_empty());
        assert!(!generator.system_prefix.is_empty());
        let second = generator
            .generate(request("the train has left".into()))
            .unwrap();
        assert_eq!(first, second);
    }

    #[test]
    #[ignore = "requires SONOR_TEST_LLM_MODEL"]
    fn long_dictation_keeps_its_final_word_or_returns_an_error() {
        let _guard = MODEL_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let path = std::env::var_os("SONOR_TEST_LLM_MODEL").unwrap();
        let backend = LlamaBackend::init().unwrap();
        let model =
            LlamaModel::load_from_file(&backend, path, &LlamaModelParams::default()).unwrap();
        let mut generator = Generator::new(&backend, &model).unwrap();
        let mut user = (1..=45)
            .map(|i| format!("On day {i} the team checked the inventory and updated the notes. "))
            .collect::<String>();
        user.push_str("The final word is quartzfinch.");
        assert!(user.split_whitespace().count() > 400);
        let request = |max_tokens| {
            Request {
            messages: Vec::new(),
            system: "Copy every word of the dictation exactly, including its ending. Output only the dictation.".into(),
            user: user.clone(),
            max_tokens,
        }
        };

        assert!(
            generator.generate(request(1)).is_err(),
            "one token cannot complete the dictation"
        );
        match generator.generate(request(default_max())) {
            Ok(text) => assert!(
                text.to_lowercase().contains("quartzfinch"),
                "the final word was lost"
            ),
            Err(error) => assert!(error.to_string().contains("max_tokens")),
        }
    }
}
