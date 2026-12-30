//! Native CXW AI & Machine Learning Foundation (CPU reference executor; zero Python).
//! Includes dense tensors, matrix multiplication, ReLU, reverse-mode autodiff tape,
//! linear layer + MSE + SGD training, and cosine-similarity RAG vector search.

/// Dense N-dimensional floating-point tensor.
#[derive(Debug, Clone, PartialEq)]
pub struct Tensor {
    pub shape: Vec<usize>,
    pub data: Vec<f64>,
}

impl Tensor {
    pub fn new(shape: Vec<usize>, data: Vec<f64>) -> Result<Self, String> {
        let expected: usize = shape.iter().product();
        if data.len() != expected {
            return Err(format!(
                "tensor shape {:?} expects {} elements, got {}",
                shape,
                expected,
                data.len()
            ));
        }
        Ok(Self { shape, data })
    }

    pub fn zeros(shape: Vec<usize>) -> Self {
        let n: usize = shape.iter().product();
        Self {
            shape,
            data: vec![0.0; n],
        }
    }

    pub fn add(&self, other: &Tensor) -> Result<Tensor, String> {
        if self.shape != other.shape {
            return Err(format!("shape mismatch for add: {:?} vs {:?}", self.shape, other.shape));
        }
        let data = self.data.iter().zip(&other.data).map(|(a, b)| a + b).collect();
        Ok(Tensor { shape: self.shape.clone(), data })
    }

    pub fn mul_elem(&self, other: &Tensor) -> Result<Tensor, String> {
        if self.shape != other.shape {
            return Err(format!("shape mismatch for mul: {:?} vs {:?}", self.shape, other.shape));
        }
        let data = self.data.iter().zip(&other.data).map(|(a, b)| a * b).collect();
        Ok(Tensor { shape: self.shape.clone(), data })
    }

    pub fn scale(&self, factor: f64) -> Tensor {
        Tensor {
            shape: self.shape.clone(),
            data: self.data.iter().map(|a| a * factor).collect(),
        }
    }

    pub fn relu(&self) -> Tensor {
        Tensor {
            shape: self.shape.clone(),
            data: self.data.iter().map(|&a| if a > 0.0 { a } else { 0.0 }).collect(),
        }
    }

    pub fn sum(&self) -> f64 {
        self.data.iter().sum()
    }

    pub fn mean(&self) -> f64 {
        if self.data.is_empty() { 0.0 } else { self.sum() / self.data.len() as f64 }
    }

    pub fn matmul(&self, other: &Tensor) -> Result<Tensor, String> {
        if self.shape.len() != 2 || other.shape.len() != 2 {
            return Err("matmul requires 2D tensors".into());
        }
        let (m, k1) = (self.shape[0], self.shape[1]);
        let (k2, n) = (other.shape[0], other.shape[1]);
        if k1 != k2 {
            return Err(format!("matmul inner dimension mismatch: {} vs {}", k1, k2));
        }
        let mut out = vec![0.0; m * n];
        for r in 0..m {
            for k in 0..k1 {
                let lhs = self.data[r * k1 + k];
                for c in 0..n {
                    out[r * n + c] += lhs * other.data[k * n + c];
                }
            }
        }
        Ok(Tensor { shape: vec![m, n], data: out })
    }
}

/// Computes cosine similarity between two embedding vectors (RAG foundation).
pub fn cosine_similarity(a: &[f64], b: &[f64]) -> Result<f64, String> {
    if a.len() != b.len() || a.is_empty() {
        return Err("embedding vectors must be non-empty and equal length".into());
    }
    let mut dot = 0.0;
    let mut na = 0.0;
    let mut nb = 0.0;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    let denom = na.sqrt() * nb.sqrt();
    if denom == 0.0 { Ok(0.0) } else { Ok(dot / denom) }
}

/// Returns top-k `(index, score)` matches sorted descending by cosine similarity.
pub fn top_k_similar(query: &[f64], corpus: &[Vec<f64>], k: usize) -> Result<Vec<(usize, f64)>, String> {
    let mut scores = Vec::with_capacity(corpus.len());
    for (idx, doc) in corpus.iter().enumerate() {
        scores.push((idx, cosine_similarity(query, doc)?));
    }
    scores.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scores.truncate(k);
    Ok(scores)
}

/// Variable index inside a reverse-mode automatic differentiation [`Tape`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VarId(pub usize);

#[derive(Debug, Clone)]
enum TapeOp {
    Leaf,
    Add(usize, usize),
    Sub(usize, usize),
    Mul(usize, usize),
    Square(usize),
    Relu(usize),
}

#[derive(Debug, Clone)]
struct TapeNode {
    value: f64,
    op: TapeOp,
}

/// Scalar reverse-mode automatic differentiation computational graph.
#[derive(Debug, Default)]
pub struct Tape {
    nodes: Vec<TapeNode>,
}

impl Tape {
    pub fn new() -> Self {
        Self { nodes: Vec::new() }
    }

    pub fn value(&self, v: VarId) -> f64 {
        self.nodes[v.0].value
    }

    pub fn var(&mut self, value: f64) -> VarId {
        let id = self.nodes.len();
        self.nodes.push(TapeNode { value, op: TapeOp::Leaf });
        VarId(id)
    }

    pub fn add(&mut self, a: VarId, b: VarId) -> VarId {
        let val = self.nodes[a.0].value + self.nodes[b.0].value;
        let id = self.nodes.len();
        self.nodes.push(TapeNode { value: val, op: TapeOp::Add(a.0, b.0) });
        VarId(id)
    }

    pub fn sub(&mut self, a: VarId, b: VarId) -> VarId {
        let val = self.nodes[a.0].value - self.nodes[b.0].value;
        let id = self.nodes.len();
        self.nodes.push(TapeNode { value: val, op: TapeOp::Sub(a.0, b.0) });
        VarId(id)
    }

    pub fn mul(&mut self, a: VarId, b: VarId) -> VarId {
        let val = self.nodes[a.0].value * self.nodes[b.0].value;
        let id = self.nodes.len();
        self.nodes.push(TapeNode { value: val, op: TapeOp::Mul(a.0, b.0) });
        VarId(id)
    }

    pub fn square(&mut self, a: VarId) -> VarId {
        let v = self.nodes[a.0].value;
        let id = self.nodes.len();
        self.nodes.push(TapeNode { value: v * v, op: TapeOp::Square(a.0) });
        VarId(id)
    }

    pub fn relu(&mut self, a: VarId) -> VarId {
        let v = self.nodes[a.0].value;
        let id = self.nodes.len();
        self.nodes.push(TapeNode { value: if v > 0.0 { v } else { 0.0 }, op: TapeOp::Relu(a.0) });
        VarId(id)
    }

    /// Runs reverse-mode backpropagation from `loss` and returns gradients for all nodes.
    pub fn backward(&self, loss: VarId) -> Vec<f64> {
        let mut grads = vec![0.0; self.nodes.len()];
        grads[loss.0] = 1.0;

        for i in (0..=loss.0).rev() {
            let g = grads[i];
            if g == 0.0 {
                continue;
            }
            match self.nodes[i].op {
                TapeOp::Leaf => {}
                TapeOp::Add(a, b) => {
                    grads[a] += g;
                    grads[b] += g;
                }
                TapeOp::Sub(a, b) => {
                    grads[a] += g;
                    grads[b] -= g;
                }
                TapeOp::Mul(a, b) => {
                    let va = self.nodes[a].value;
                    let vb = self.nodes[b].value;
                    grads[a] += g * vb;
                    grads[b] += g * va;
                }
                TapeOp::Square(a) => {
                    let va = self.nodes[a].value;
                    grads[a] += g * 2.0 * va;
                }
                TapeOp::Relu(a) => {
                    if self.nodes[a].value > 0.0 {
                        grads[a] += g;
                    }
                }
            }
        }
        grads
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matmul_and_rag_cosine_search_work() {
        let a = Tensor::new(vec![2, 3], vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]).unwrap();
        let b = Tensor::new(vec![3, 2], vec![7.0, 8.0, 9.0, 10.0, 11.0, 12.0]).unwrap();
        let c = a.matmul(&b).unwrap();
        assert_eq!(c.shape, vec![2, 2]);
        assert_eq!(c.data, vec![58.0, 64.0, 139.0, 154.0]);

        let corpus = vec![vec![1.0, 0.0], vec![0.0, 1.0], vec![0.9, 0.1]];
        let top = top_k_similar(&[1.0, 0.0], &corpus, 2).unwrap();
        assert_eq!(top[0].0, 0);
        assert_eq!(top[1].0, 2);
    }

    #[test]
    fn autodiff_trains_linear_model_with_mse_and_sgd() {
        // Fit y = 3x + 2 purely with CXW's native autodiff tape!
        let dataset = [(0.0, 2.0), (1.0, 5.0), (2.0, 8.0), (3.0, 11.0)];
        let mut w = 0.0f64;
        let mut b = 0.0f64;
        let lr = 0.05f64;

        let mut initial_loss = 0.0;
        let mut final_loss = 0.0;

        for epoch in 0..200 {
            let mut tape = Tape::new();
            let wv = tape.var(w);
            let bv = tape.var(b);
            let mut total_loss = tape.var(0.0);
            for &(x, y) in &dataset {
                let xv = tape.var(x);
                let yv = tape.var(y);
                let wx = tape.mul(wv, xv);
                let pred = tape.add(wx, bv);
                let diff = tape.sub(pred, yv);
                let sq = tape.square(diff);
                total_loss = tape.add(total_loss, sq);
            }
            let scale = tape.var(1.0 / dataset.len() as f64);
            let mse = tape.mul(total_loss, scale);
            let loss_val = tape.value(mse);
            if epoch == 0 {
                initial_loss = loss_val;
            }
            final_loss = loss_val;

            let grads = tape.backward(mse);
            w -= lr * grads[wv.0];
            b -= lr * grads[bv.0];
        }

        assert!(final_loss < initial_loss * 0.001, "loss did not converge: {} -> {}", initial_loss, final_loss);
        assert!((w - 3.0).abs() < 0.05, "expected w ~ 3.0, got {}", w);
        assert!((b - 2.0).abs() < 0.05, "expected b ~ 2.0, got {}", b);
    }
}
