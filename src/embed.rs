//! In-process MiniLM embeddings.
//!
//! `knowledge run` loads `sentence-transformers/all-MiniLM-L6-v2` with Candle,
//! mean-pools the last hidden state, and L2-normalizes each row. The first run
//! downloads the weights into the Hugging Face cache. Chunk token counts use
//! that model's WordPiece tokenizer, without special tokens, padding, or the
//! file's 128-token truncation, so an oversized section still reports its real length.

pub const EMBEDDING_DIM: usize = 384;

pub fn zero_vectors(texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
    Ok(texts.iter().map(|_| vec![0.0; EMBEDDING_DIM]).collect())
}

pub fn l2_normalize(row: &[f32]) -> Vec<f32> {
    let norm = row.iter().map(|value| value * value).sum::<f32>().sqrt();
    if norm == 0.0 {
        return row.to_vec();
    }
    row.iter().map(|value| value / norm).collect()
}

pub fn embedding_input(heading_path: &str, text: &str) -> String {
    if heading_path.is_empty() {
        text.to_string()
    } else {
        format!("{heading_path}\n{text}")
    }
}

/// Sentence-transformers truncates this model at 256 wordpieces.
const MAX_SEQUENCE_LENGTH: usize = 256;

pub trait TextEncoder {
    fn encode(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, String>;
    fn count_tokens(&mut self, text: &str) -> usize;
}

pub struct MiniLm {
    model: candle_transformers::models::bert::BertModel,
    tokenizer: tokenizers::Tokenizer,
    counter: tokenizers::Tokenizer,
    device: candle_core::Device,
    normalize: bool,
    batch_size: usize,
}

impl MiniLm {
    pub fn load(settings: &crate::settings::EmbeddingsSettings) -> Result<Self, String> {
        if settings.device != "cpu" {
            return Err(format!(
                "this build encodes on CPU; embeddings.device is '{}'",
                settings.device
            ));
        }
        eprintln!(
            "Loading {} (the first run downloads the weights).",
            settings.model_name
        );
        let config_path = hub_file(&settings.model_name, "config.json")?;
        let tokenizer_path = hub_file(&settings.model_name, "tokenizer.json")?;
        let weights_path = hub_file(&settings.model_name, "model.safetensors")?;
        let config_text = std::fs::read_to_string(&config_path).map_err(|err| {
            format!("failed to read '{}': {err}", config_path.display())
        })?;
        let config: candle_transformers::models::bert::Config =
            serde_json::from_str(&config_text).map_err(|err| {
                format!(
                    "failed to read the BERT config for {}: {err}",
                    settings.model_name
                )
            })?;
        if config.hidden_size != EMBEDDING_DIM {
            return Err(format!(
                "{} has hidden size {}, expected {EMBEDDING_DIM}",
                settings.model_name, config.hidden_size
            ));
        }
        let mut tokenizer = tokenizers::Tokenizer::from_file(&tokenizer_path).map_err(|err| {
            format!(
                "failed to read tokenizer '{}': {err}",
                tokenizer_path.display()
            )
        })?;
        prepare_tokenizer(&mut tokenizer)?;
        let mut counter = tokenizers::Tokenizer::from_file(&tokenizer_path).map_err(|err| {
            format!(
                "failed to read tokenizer '{}': {err}",
                tokenizer_path.display()
            )
        })?;
        // The published tokenizer.json pads and truncates every encode to 128
        // tokens. Chunk lengths must be the real WordPiece count, the same
        // count Python gets from encode(..., add_special_tokens=False).
        counter.with_padding(None);
        counter
            .with_truncation(None)
            .map_err(|err| format!("failed to disable tokenizer truncation: {err}"))?;
        let device = candle_core::Device::Cpu;
        let tensors = candle_core::safetensors::load(&weights_path, &device).map_err(|err| {
            format!(
                "failed to read weights '{}': {err}",
                weights_path.display()
            )
        })?;
        let variables = candle_nn::VarBuilder::from_tensors(tensors, candle_core::DType::F32, &device);
        let model = candle_transformers::models::bert::BertModel::load(variables, &config)
            .map_err(|err| format!("failed to load {}: {err}", settings.model_name))?;
        let batch_size = usize::try_from(settings.batch_size.max(1)).unwrap_or(1);
        Ok(Self {
            model,
            tokenizer,
            counter,
            device,
            normalize: settings.normalize,
            batch_size,
        })
    }
}

impl TextEncoder for MiniLm {
    fn encode(&mut self, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let mut vectors = Vec::with_capacity(texts.len());
        for batch in texts.chunks(self.batch_size) {
            vectors.extend(encode_batch(
                &self.model,
                &self.tokenizer,
                &self.device,
                batch,
                self.normalize,
            )?);
        }
        Ok(vectors)
    }

    fn count_tokens(&mut self, text: &str) -> usize {
        match self.counter.encode(text, false) {
            Ok(encoding) => encoding.len(),
            Err(_) => text.split_whitespace().count(),
        }
    }
}

fn prepare_tokenizer(tokenizer: &mut tokenizers::Tokenizer) -> Result<(), String> {
    use tokenizers::{
        PaddingParams, PaddingStrategy, TruncationDirection, TruncationParams, TruncationStrategy,
    };
    tokenizer.with_padding(Some(PaddingParams {
        strategy: PaddingStrategy::BatchLongest,
        ..Default::default()
    }));
    tokenizer
        .with_truncation(Some(TruncationParams {
            direction: TruncationDirection::Right,
            max_length: MAX_SEQUENCE_LENGTH,
            strategy: TruncationStrategy::LongestFirst,
            stride: 0,
        }))
        .map_err(|err| format!("failed to set the tokenizer truncation: {err}"))?;
    Ok(())
}

fn encode_batch(
    model: &candle_transformers::models::bert::BertModel,
    tokenizer: &tokenizers::Tokenizer,
    device: &candle_core::Device,
    texts: &[String],
    normalize: bool,
) -> Result<Vec<Vec<f32>>, String> {
    use candle_core::Tensor;
    let encodings = tokenizer
        .encode_batch(texts.to_vec(), true)
        .map_err(|err| format!("failed to tokenize a chunk batch: {err}"))?;
    let batch_size = encodings.len();
    let width = encodings.first().map(|row| row.len()).unwrap_or(0);
    if width == 0 {
        return Err("tokenizer returned an empty batch".to_string());
    }
    let mut ids = Vec::with_capacity(batch_size * width);
    let mut mask = Vec::with_capacity(batch_size * width);
    for encoding in &encodings {
        if encoding.len() != width {
            return Err(format!(
                "tokenizer returned a row of length {} in a batch of width {width}",
                encoding.len()
            ));
        }
        ids.extend_from_slice(encoding.get_ids());
        mask.extend_from_slice(encoding.get_attention_mask());
    }
    let input_ids = Tensor::from_vec(ids, (batch_size, width), device).map_err(candle_err)?;
    let attention_mask = Tensor::from_vec(mask, (batch_size, width), device).map_err(candle_err)?;
    let token_type_ids = input_ids.zeros_like().map_err(candle_err)?;
    let hidden = model
        .forward(&input_ids, &token_type_ids, Some(&attention_mask))
        .map_err(candle_err)?;
    let pooled = mean_pool(&hidden, &attention_mask)?;
    let pooled = if normalize {
        l2_rows(&pooled)?
    } else {
        pooled
    };
    pooled.to_vec2::<f32>().map_err(candle_err)
}

fn mean_pool(
    hidden: &candle_core::Tensor,
    attention_mask: &candle_core::Tensor,
) -> Result<candle_core::Tensor, String> {
    let mask = attention_mask
        .to_dtype(candle_core::DType::F32)
        .map_err(candle_err)?
        .unsqueeze(2)
        .map_err(candle_err)?;
    let summed = hidden
        .broadcast_mul(&mask)
        .map_err(candle_err)?
        .sum(1)
        .map_err(candle_err)?;
    let counts = mask.sum(1).map_err(candle_err)?;
    let counts = counts.clamp(1e-9, f64::MAX).map_err(candle_err)?;
    summed.broadcast_div(&counts).map_err(candle_err)
}

fn l2_rows(rows: &candle_core::Tensor) -> Result<candle_core::Tensor, String> {
    let denom = rows
        .sqr()
        .map_err(candle_err)?
        .sum_keepdim(1)
        .map_err(candle_err)?
        .sqrt()
        .map_err(candle_err)?;
    rows.broadcast_div(&denom).map_err(candle_err)
}

fn hub_file(model_name: &str, filename: &str) -> Result<std::path::PathBuf, String> {
    let (org, name) = model_name.split_once('/').ok_or_else(|| {
        format!("embeddings.model_name '{model_name}' must look like 'org/name'")
    })?;
    let client = hf_hub::HFClientSync::new()
        .map_err(|err| format!("failed to open the Hugging Face cache: {err}"))?;
    client
        .model(org, name)
        .download_file()
        .filename(filename)
        .send()
        .map_err(|err| format!("failed to download {filename} for {model_name}: {err}"))
}

fn candle_err(err: candle_core::Error) -> String {
    err.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_vector_keeps_the_minilm_width() {
        let rows = zero_vectors(&["a".into(), "b".into()]).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.len() == EMBEDDING_DIM));
        assert!(rows.iter().all(|row| row.iter().all(|value| *value == 0.0)));
    }

    #[test]
    #[ignore = "downloads sentence-transformers/all-MiniLM-L6-v2"]
    fn similar_sentences_score_higher_than_an_unrelated_one() {
        let settings = crate::settings::Settings::default().embeddings;
        let mut model = MiniLm::load(&settings).unwrap();
        let vectors = model
            .encode(&[
                "The cat sits outside".into(),
                "The cat plays in the garden".into(),
                "A man is playing guitar".into(),
            ])
            .unwrap();
        let near = dot(&vectors[0], &vectors[1]);
        let far = dot(&vectors[0], &vectors[2]);
        assert!(near > far, "near {near} far {far}");
        let norm = dot(&vectors[0], &vectors[0]).sqrt();
        assert!((norm - 1.0).abs() < 1e-3, "{norm}");
        let tokens = model.count_tokens("Apache Kafka keeps the log");
        assert!(tokens > 0 && tokens < 32, "{tokens}");
    }

    fn dot(left: &[f32], right: &[f32]) -> f32 {
        left.iter().zip(right).map(|(a, b)| a * b).sum()
    }
}
