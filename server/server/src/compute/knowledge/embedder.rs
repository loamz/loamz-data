use async_trait::async_trait;
use sha2::{Digest, Sha256};

use super::model::VECTOR_SIZE;
use crate::kernel::error::{Error, Result};

#[async_trait]
pub trait Embedder: Send + Sync {
    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>>;
}

#[derive(Clone, Copy, Default)]
pub struct FakeEmbedder;

#[async_trait]
impl Embedder for FakeEmbedder {
    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        Ok(texts.iter().map(|text| fake_vector(text)).collect())
    }
}

#[derive(Clone, Copy, Default)]
pub struct GatewayEmbedder;

#[async_trait]
impl Embedder for GatewayEmbedder {
    async fn embed(&self, _texts: &[String]) -> Result<Vec<Vec<f32>>> {
        Err(Error::Unavailable("no embedding endpoint is set up".into()))
    }
}

fn fake_vector(text: &str) -> Vec<f32> {
    let mut vector = vec![0.0; VECTOR_SIZE];
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
    {
        let hash = Sha256::digest(word.as_bytes());
        let index =
            u64::from_le_bytes(hash[..8].try_into().unwrap_or([0; 8])) as usize % VECTOR_SIZE;
        vector[index] += if hash[8] & 1 == 0 { 1.0 } else { -1.0 };
    }
    let norm = vector.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 0.0 {
        for v in &mut vector {
            *v /= norm;
        }
    }
    vector
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fake_embeddings_are_stable_and_normalized() {
        let fake = FakeEmbedder;
        let text = vec!["Same words, same vector".to_owned()];
        let first = fake.embed(&text).await.unwrap();
        let second = fake.embed(&text).await.unwrap();
        assert_eq!(first, second);
        assert_eq!(first[0].len(), VECTOR_SIZE);
        let norm = first[0].iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 0.0001);
    }
}
