use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DenseLayer {
    pub in_dim: usize,
    pub out_dim: usize,
    pub weights: Vec<f32>,
    pub bias: Vec<f32>,
}

impl DenseLayer {
    pub fn new(in_dim: usize, out_dim: usize, seed: u64) -> Self {
        let scale = (2.0 / in_dim.max(1) as f32).sqrt();
        let mut weights = Vec::with_capacity(in_dim * out_dim);
        let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
        for _ in 0..(in_dim * out_dim) {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            let unit = ((z & 0xFF_FFFF) as f32 / 16_777_216.0) * 2.0 - 1.0;
            weights.push(unit * scale * 0.85);
        }
        Self {
            in_dim,
            out_dim,
            weights,
            bias: vec![0.0; out_dim],
        }
    }

    pub fn forward_linear(&self, input: &[f32]) -> Vec<f32> {
        let mut out = self.bias.clone();
        for o in 0..self.out_dim {
            let row = o * self.in_dim;
            let mut sum = out[o];
            for i in 0..self.in_dim {
                sum += self.weights[row + i] * input[i];
            }
            out[o] = sum;
        }
        out
    }

    pub fn forward_relu(&self, input: &[f32]) -> Vec<f32> {
        let mut out = self.forward_linear(input);
        for v in &mut out {
            if *v < 0.0 {
                *v = 0.0;
            }
        }
        out
    }

    pub fn backward_linear(&mut self, input: &[f32], grad_out: &[f32], lr: f32) -> Vec<f32> {
        let mut grad_in = vec![0.0f32; self.in_dim];
        for o in 0..self.out_dim {
            let g = grad_out[o].clamp(-2.0, 2.0);
            let row = o * self.in_dim;
            self.bias[o] -= lr * g;
            for i in 0..self.in_dim {
                grad_in[i] += self.weights[row + i] * g;
                self.weights[row + i] -= lr * g * input[i];
            }
        }
        grad_in
    }

    pub fn backward_relu(&mut self, input: &[f32], act_out: &[f32], grad_out: &[f32], lr: f32) -> Vec<f32> {
        let mut pre_grad = vec![0.0f32; self.out_dim];
        for o in 0..self.out_dim {
            if act_out[o] > 0.0 {
                pre_grad[o] = grad_out[o];
            }
        }
        self.backward_linear(input, &pre_grad, lr)
    }
}

pub fn softmax(logits: &[f32]) -> Vec<f32> {
    if logits.is_empty() {
        return Vec::new();
    }
    let max_v = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut exps = Vec::with_capacity(logits.len());
    let mut sum = 0.0f32;
    for &v in logits {
        let e = (v - max_v).clamp(-30.0, 30.0).exp();
        exps.push(e);
        sum += e;
    }
    let inv = if sum > 0.0 { 1.0 / sum } else { 1.0 };
    for v in &mut exps {
        *v *= inv;
    }
    exps
}
