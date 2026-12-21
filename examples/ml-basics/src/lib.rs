//! What ML libraries do underneath, in plain Rust: feature scaling, gradient descent, evaluation
//! and a non-parametric classifier. For real work use `linfa`, `candle`, `burn` or `ort`
//! (see `docs/28-ai-ml`); this crate exists to make the mechanics visible and testable.

/// Errors for invalid training data.
#[derive(Debug, PartialEq, Eq)]
pub enum MlError {
    /// No samples, or rows of different lengths, or targets not matching rows.
    Shape,
    /// A value is NaN or infinite.
    NotFinite,
}

// ANCHOR: scaler
/// Standardizes each feature to mean 0, standard deviation 1. Gradient descent converges far
/// faster when features have similar scales. Fit on training data only, then apply the same
/// transform to test data (otherwise test information leaks into training).
#[derive(Debug, Clone)]
pub struct Scaler {
    mean: Vec<f64>,
    std: Vec<f64>,
}

impl Scaler {
    /// Learns per-feature mean and standard deviation.
    #[must_use]
    pub fn fit(x: &[Vec<f64>]) -> Self {
        let n = x.len().max(1) as f64;
        let d = x.first().map_or(0, Vec::len);
        let mean: Vec<f64> = (0..d)
            .map(|j| x.iter().map(|r| r[j]).sum::<f64>() / n)
            .collect();
        let std = (0..d)
            .map(|j| {
                let var = x.iter().map(|r| (r[j] - mean[j]).powi(2)).sum::<f64>() / n;
                if var > 0.0 { var.sqrt() } else { 1.0 } // constant feature: leave unscaled
            })
            .collect();
        Self { mean, std }
    }

    /// Applies the learned transform.
    #[must_use]
    pub fn transform(&self, row: &[f64]) -> Vec<f64> {
        row.iter()
            .zip(&self.mean)
            .zip(&self.std)
            .map(|((v, m), s)| (v - m) / s)
            .collect()
    }
}
// ANCHOR_END: scaler

// ANCHOR: regression
/// Linear model `y = w·x + b`, trained by batch gradient descent on mean squared error.
#[derive(Debug, Clone)]
pub struct LinearRegression {
    /// Weights, one per (scaled) feature.
    pub weights: Vec<f64>,
    /// Intercept.
    pub bias: f64,
    scaler: Scaler,
}

impl LinearRegression {
    /// Fits the model with `epochs` full passes and learning rate `lr`.
    ///
    /// # Errors
    /// [`MlError`] for empty, ragged or non-finite data.
    pub fn fit(x: &[Vec<f64>], y: &[f64], lr: f64, epochs: usize) -> Result<Self, MlError> {
        validate(x)?;
        if y.len() != x.len() {
            return Err(MlError::Shape);
        }
        if !y.iter().all(|v| v.is_finite()) {
            return Err(MlError::NotFinite);
        }
        let scaler = Scaler::fit(x);
        let xs: Vec<Vec<f64>> = x.iter().map(|r| scaler.transform(r)).collect();
        let (n, d) = (xs.len() as f64, xs[0].len());
        let (mut w, mut b) = (vec![0.0; d], 0.0);
        for _ in 0..epochs {
            // Gradient of MSE: d/dw = 2/n Σ (pred - y) x ; d/db = 2/n Σ (pred - y)
            let mut gw = vec![0.0; d];
            let mut gb = 0.0;
            for (row, target) in xs.iter().zip(y) {
                let err = dot(&w, row) + b - target;
                for (g, xi) in gw.iter_mut().zip(row) {
                    *g += err * xi;
                }
                gb += err;
            }
            for (wi, g) in w.iter_mut().zip(&gw) {
                *wi -= lr * 2.0 * g / n;
            }
            b -= lr * 2.0 * gb / n;
        }
        Ok(Self {
            weights: w,
            bias: b,
            scaler,
        })
    }

    /// Predicts one sample (raw, unscaled features).
    #[must_use]
    pub fn predict(&self, row: &[f64]) -> f64 {
        dot(&self.weights, &self.scaler.transform(row)) + self.bias
    }
}
// ANCHOR_END: regression

/// Mean squared error.
#[must_use]
pub fn mse(pred: &[f64], y: &[f64]) -> f64 {
    pred.iter()
        .zip(y)
        .map(|(p, t)| (p - t).powi(2))
        .sum::<f64>()
        / y.len().max(1) as f64
}

// ANCHOR: knn
/// k-nearest-neighbour classification: majority label among the `k` closest training points
/// (squared Euclidean distance; ties broken by the smaller label for determinism).
///
/// # Errors
/// [`MlError`] for empty, ragged or non-finite data, or `k` = 0.
pub fn knn_classify(
    train: &[Vec<f64>],
    labels: &[u32],
    query: &[f64],
    k: usize,
) -> Result<u32, MlError> {
    validate(train)?;
    if labels.len() != train.len() || k == 0 || query.len() != train[0].len() {
        return Err(MlError::Shape);
    }
    let mut dists: Vec<(f64, u32)> = train
        .iter()
        .zip(labels)
        .map(|(r, &l)| (r.iter().zip(query).map(|(a, b)| (a - b).powi(2)).sum(), l))
        .collect();
    let k = k.min(dists.len());
    // Partial selection: O(n) average instead of a full sort.
    dists.select_nth_unstable_by(k - 1, |a, b| a.0.total_cmp(&b.0));
    let mut votes = std::collections::BTreeMap::new();
    for &(_, l) in &dists[..k] {
        *votes.entry(l).or_insert(0u32) += 1;
    }
    let best = votes.values().copied().max().unwrap_or(0);
    votes
        .into_iter()
        .find(|&(_, c)| c == best)
        .map(|(l, _)| l)
        .ok_or(MlError::Shape)
}
// ANCHOR_END: knn

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn validate(x: &[Vec<f64>]) -> Result<(), MlError> {
    let d = x.first().map(Vec::len).ok_or(MlError::Shape)?;
    if d == 0 || x.iter().any(|r| r.len() != d) {
        return Err(MlError::Shape);
    }
    if x.iter().flatten().any(|v| !v.is_finite()) {
        return Err(MlError::NotFinite);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regression_recovers_a_known_linear_function() {
        // y = 3·x1 − 2·x2 + 5, with features on very different scales (x2 in thousands).
        let x: Vec<Vec<f64>> = (0..50)
            .map(|i| vec![f64::from(i), f64::from((i * 37) % 23) * 1000.0])
            .collect();
        let y: Vec<f64> = x.iter().map(|r| 3.0 * r[0] - 2.0 * r[1] + 5.0).collect();
        let m = LinearRegression::fit(&x, &y, 0.1, 2000).expect("fit");
        let pred: Vec<f64> = x.iter().map(|r| m.predict(r)).collect();
        assert!(mse(&pred, &y) < 1e-6, "mse {}", mse(&pred, &y));
        assert!(
            (m.predict(&[100.0, 500.0]) - (300.0 - 1000.0 + 5.0)).abs() < 1e-3,
            "generalizes on the line"
        );
    }

    #[test]
    fn knn_separates_clusters_and_rejects_bad_input() {
        let train = vec![
            vec![0.0, 0.0],
            vec![0.5, 0.2],
            vec![0.1, 0.6],
            vec![5.0, 5.0],
            vec![5.5, 4.8],
            vec![4.9, 5.3],
        ];
        let labels = [0, 0, 0, 1, 1, 1];
        assert_eq!(knn_classify(&train, &labels, &[0.3, 0.3], 3), Ok(0));
        assert_eq!(knn_classify(&train, &labels, &[4.0, 4.5], 3), Ok(1));
        assert_eq!(
            knn_classify(&train, &labels, &[2.5, 2.5], 6),
            Ok(0),
            "3–3 tie → smaller label"
        );
        assert_eq!(
            knn_classify(&train, &labels, &[0.0], 3),
            Err(MlError::Shape)
        );
        assert_eq!(
            knn_classify(&train, &labels, &[0.0, 0.0], 0),
            Err(MlError::Shape)
        );
        assert_eq!(
            knn_classify(&[vec![f64::NAN]], &[0], &[0.0], 1),
            Err(MlError::NotFinite)
        );
        assert_eq!(
            LinearRegression::fit(&[], &[], 0.1, 1).map(|_| ()),
            Err(MlError::Shape)
        );
    }
}
