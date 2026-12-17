//! Embedding inputs and L2 normalization.
//!
//! The in-process MiniLM encoder needs ONNX Runtime, a C++ library. This
//! machine's linker has no libstdc++, so `knowledge run` stores a zero vector
//! per chunk. Concept edges and explicit links are still written. A semantic
//! score of zero does not fire a similarity rule.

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
