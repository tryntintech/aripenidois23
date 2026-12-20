//! The ECAPA-TDNN speaker model (SpeechBrain's `spkrec-ecapa-voxceleb`, Apache-2.0) on candle, CPU.
//!
//! It reads the checkpoint SpeechBrain publishes (`embedding_model.ckpt`, a PyTorch file) and turns
//! [`crate::voice::Fbank`] features into a unit-length 192-dimension voice print. The layers follow
//! `speechbrain.lobes.models.ECAPA_TDNN`: a TDNN block, three SE-Res2Net blocks (dilations 2, 3, 4),
//! multi-layer aggregation, attentive statistics pooling and a final projection. Batch norms are
//! folded into a scale and shift when the weights load; convolutions pad by reflection, as
//! SpeechBrain's do.

use std::collections::HashMap;
use std::path::Path;

use candle_core::{D, DType, Device, Tensor};

use crate::voice::{DIM, MELS};

/// The model's file in the SpeechBrain repository.
pub const CHECKPOINT: &str = "embedding_model.ckpt";

/// Why the model could not load or run.
#[derive(Debug, thiserror::Error)]
pub enum EcapaError {
    #[error("the voice model could not be read: {0}")]
    Read(String),
    #[error("the voice model is missing `{0}`")]
    Missing(String),
    #[error("the voice model failed: {0}")]
    Run(String),
}

impl From<candle_core::Error> for EcapaError {
    fn from(e: candle_core::Error) -> Self {
        EcapaError::Run(e.to_string())
    }
}

type Result<T> = std::result::Result<T, EcapaError>;

/// A 1-D convolution with bias and "same" reflection padding.
struct Conv {
    w: Tensor,
    b: Tensor,
    pad: usize,
    dilation: usize,
}

impl Conv {
    fn forward(&self, x: &Tensor) -> Result<Tensor> {
        let x = if self.pad > 0 { reflect(x, self.pad)? } else { x.clone() };
        Ok(x.conv1d(&self.w, 0, 1, self.dilation, 1)?.broadcast_add(&self.b)?)
    }
}

/// Reflection padding of the time axis of `[batch, channels, time]`.
fn reflect(x: &Tensor, pad: usize) -> Result<Tensor> {
    let t = x.dim(2)?;
    if t <= pad {
        return Err(EcapaError::Run(format!("{t} frames are too few to pad by {pad}")));
    }
    let idx: Vec<u32> = (0..t + 2 * pad)
        .map(|i| {
            let j = i as isize - pad as isize;
            let j = if j < 0 {
                -j
            } else if j >= t as isize {
                2 * (t as isize - 1) - j
            } else {
                j
            };
            j as u32
        })
        .collect();
    let idx = Tensor::new(idx.as_slice(), x.device())?;
    Ok(x.index_select(&idx, 2)?)
}

/// A batch norm in evaluation, as `x * scale + shift` per channel.
struct Norm {
    scale: Tensor,
    shift: Tensor,
}

impl Norm {
    fn forward(&self, x: &Tensor) -> Result<Tensor> {
        Ok(x.broadcast_mul(&self.scale)?.broadcast_add(&self.shift)?)
    }
}

/// Convolution, ReLU, batch norm.
struct Tdnn {
    conv: Conv,
    norm: Norm,
}

impl Tdnn {
    fn forward(&self, x: &Tensor) -> Result<Tensor> {
        self.norm.forward(&self.conv.forward(x)?.relu()?)
    }
}

struct SeRes2Net {
    tdnn1: Tdnn,
    res2net: Vec<Tdnn>,
    tdnn2: Tdnn,
    se1: Conv,
    se2: Conv,
}

impl SeRes2Net {
    fn forward(&self, x: &Tensor) -> Result<Tensor> {
        let h = self.tdnn1.forward(x)?;
        let chunks = h.chunk(self.res2net.len() + 1, 1)?;
        let mut ys: Vec<Tensor> = Vec::with_capacity(chunks.len());
        for (i, xi) in chunks.iter().enumerate() {
            let y = match (i, ys.last(), self.res2net.get(i.wrapping_sub(1))) {
                (0, _, _) => xi.clone(),
                (1, _, Some(block)) => block.forward(xi)?,
                (_, Some(prev), Some(block)) => block.forward(&(xi + prev)?)?,
                _ => return Err(EcapaError::Run("Res2Net block out of range".into())),
            };
            ys.push(y);
        }
        let h = self.tdnn2.forward(&Tensor::cat(&ys, 1)?)?;
        // squeeze and excitation
        let s = h.mean_keepdim(2)?;
        let s = candle_nn::ops::sigmoid(&self.se2.forward(&self.se1.forward(&s)?.relu()?)?)?;
        Ok((h.broadcast_mul(&s)? + x)?)
    }
}

/// The loaded model.
pub struct Ecapa {
    first: Tdnn,
    blocks: Vec<SeRes2Net>,
    mfa: Tdnn,
    asp_tdnn: Tdnn,
    asp_conv: Conv,
    asp_norm: Norm,
    fc: Conv,
    device: Device,
}

struct Weights(HashMap<String, Tensor>);

impl Weights {
    fn get(&self, key: &str) -> Result<Tensor> {
        let t = self.0.get(key).ok_or_else(|| EcapaError::Missing(key.to_string()))?;
        Ok(t.to_dtype(DType::F32)?)
    }

    fn conv(&self, prefix: &str, dilation: usize) -> Result<Conv> {
        let w = self.get(&format!("{prefix}.weight"))?;
        let kernel = w.dim(2)?;
        Ok(Conv { b: self.get(&format!("{prefix}.bias"))?.reshape((1, (), 1))?, pad: dilation * (kernel - 1) / 2, dilation, w })
    }

    fn norm(&self, prefix: &str) -> Result<Norm> {
        let w = self.get(&format!("{prefix}.weight"))?;
        let b = self.get(&format!("{prefix}.bias"))?;
        let mean = self.get(&format!("{prefix}.running_mean"))?;
        let var = self.get(&format!("{prefix}.running_var"))?;
        let scale = (w / (var + 1e-5)?.sqrt()?)?;
        let shift = (b - (mean * &scale)?)?;
        Ok(Norm { scale: scale.reshape((1, (), 1))?, shift: shift.reshape((1, (), 1))? })
    }

    fn tdnn(&self, prefix: &str, dilation: usize) -> Result<Tdnn> {
        Ok(Tdnn { conv: self.conv(&format!("{prefix}.conv.conv"), dilation)?, norm: self.norm(&format!("{prefix}.norm.norm"))? })
    }

    fn block(&self, i: usize, dilation: usize) -> Result<SeRes2Net> {
        let p = format!("blocks.{i}");
        Ok(SeRes2Net {
            tdnn1: self.tdnn(&format!("{p}.tdnn1"), 1)?,
            res2net: (0..7).map(|j| self.tdnn(&format!("{p}.res2net_block.blocks.{j}"), dilation)).collect::<Result<_>>()?,
            tdnn2: self.tdnn(&format!("{p}.tdnn2"), 1)?,
            se1: self.conv(&format!("{p}.se_block.conv1.conv"), 1)?,
            se2: self.conv(&format!("{p}.se_block.conv2.conv"), 1)?,
        })
    }
}

impl Ecapa {
    /// Loads SpeechBrain's `embedding_model.ckpt`.
    pub fn load(path: &Path) -> Result<Ecapa> {
        let tensors = candle_core::pickle::read_all(path).map_err(|e| EcapaError::Read(e.to_string()))?;
        Self::from_weights(Weights(tensors.into_iter().collect()))
    }

    fn from_weights(w: Weights) -> Result<Ecapa> {
        Ok(Ecapa {
            first: w.tdnn("blocks.0", 1)?,
            blocks: vec![w.block(1, 2)?, w.block(2, 3)?, w.block(3, 4)?],
            mfa: w.tdnn("mfa", 1)?,
            asp_tdnn: w.tdnn("asp.tdnn", 1)?,
            asp_conv: w.conv("asp.conv.conv", 1)?,
            asp_norm: w.norm("asp_bn.norm")?,
            fc: w.conv("fc.conv", 1)?,
            device: Device::Cpu,
        })
    }

    /// The unit-length print of a window's features (rows of [`MELS`] values, at least a few).
    pub fn embed(&self, features: &[[f32; MELS]]) -> Result<Vec<f32>> {
        let frames = features.len();
        let flat: Vec<f32> = features.iter().flat_map(|r| r.iter().copied()).collect();
        let x = Tensor::from_vec(flat, (1, frames, MELS), &self.device)?.transpose(1, 2)?.contiguous()?;
        let mut h = self.first.forward(&x)?;
        let mut outs = Vec::with_capacity(self.blocks.len());
        for b in &self.blocks {
            h = b.forward(&h)?;
            outs.push(h.clone());
        }
        let h = self.mfa.forward(&Tensor::cat(&outs, 1)?)?;
        let pooled = self.asp_norm.forward(&self.pool(&h)?)?;
        let v = self.fc.forward(&pooled)?.flatten_all()?.to_vec1::<f32>()?;
        if v.len() != DIM {
            return Err(EcapaError::Run(format!("a print of {} values", v.len())));
        }
        Ok(crate::voice::normalize(v))
    }

    /// Attentive statistics pooling with global context: `[1, C, T]` to `[1, 2C, 1]`.
    fn pool(&self, x: &Tensor) -> Result<Tensor> {
        let t = x.dim(2)?;
        let (mean, std) = stats(x, None)?;
        let attn = Tensor::cat(&[x.clone(), mean.repeat((1, 1, t))?, std.repeat((1, 1, t))?], 1)?;
        let attn = self.asp_conv.forward(&self.asp_tdnn.forward(&attn)?.tanh()?)?;
        let attn = candle_nn::ops::softmax(&attn, D::Minus1)?;
        let (mean, std) = stats(x, Some(&attn))?;
        Ok(Tensor::cat(&[mean, std], 1)?)
    }
}

/// Weighted mean and standard deviation over time (`[1, C, 1]` each); plain when `weights` is `None`.
fn stats(x: &Tensor, weights: Option<&Tensor>) -> Result<(Tensor, Tensor)> {
    let (mean, var) = match weights {
        None => {
            let mean = x.mean_keepdim(2)?;
            let var = x.broadcast_sub(&mean)?.sqr()?.mean_keepdim(2)?;
            (mean, var)
        }
        Some(w) => {
            let mean = (w * x)?.sum_keepdim(2)?;
            let var = (w * x.broadcast_sub(&mean)?.sqr()?)?.sum_keepdim(2)?;
            (mean, var)
        }
    };
    Ok((mean, var.clamp(1e-12f32, f32::MAX)?.sqrt()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflection_padding_mirrors_without_the_edge() {
        let x = Tensor::new(&[[[1f32, 2., 3., 4.]]], &Device::Cpu).unwrap();
        let p = reflect(&x, 2).unwrap().flatten_all().unwrap().to_vec1::<f32>().unwrap();
        assert_eq!(p, vec![3., 2., 1., 2., 3., 4., 3., 2.]);
    }
}
