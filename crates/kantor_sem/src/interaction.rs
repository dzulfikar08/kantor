//! Latent interactions by product indicators, double-mean-centred (Lin,
//! Wen, Marsh & Lin 2010): each indicator of the predictor X and of the
//! moderator M centred, multiplied, the product centred again. With as
//! many indicators on both sides the products are matched pairs (x₁m₁,
//! x₂m₂, …; Marsh, Wen & Hau 2004); otherwise every pair, with the errors
//! of products that share an indicator correlated. The interaction term
//! is then an ordinary construct measured by its products, covarying with
//! the other exogenous constructs, and the model is estimated as any
//! other (ML, MLR, FIML…).

use kantor_pls::{Construct, Covariance, Data, Model, SemOptions};

use crate::Error;

/// A product indicator's column name.
pub fn product_name(x: &str, m: &str) -> String {
    format!("{x}×{m}")
}

/// The model's interaction terms as constructs measured by product
/// indicators, and the data with the products added; `None` when the
/// model has no interaction term.
pub fn expand(
    data: &Data,
    model: &Model,
    opts: &SemOptions,
) -> Result<Option<(Data, Model)>, Error> {
    if model.constructs.iter().all(|c| c.interaction.is_none()) {
        return Ok(None);
    }
    if opts.effective_estimator() == kantor_pls::SemEstimator::Wlsmv {
        return Err(Error::Unsupported(
            "interaction terms with ordinal indicators (WLSMV) aren't supported: products of ordinal answers aren't ordinal".into(),
        ));
    }
    let missing = |v: f64| !v.is_finite() || opts.missing_value == Some(v);
    let mut out = model.clone();
    let mut extra: Vec<(String, Vec<f64>)> = Vec::new();
    let n = data.rows();
    let centred = |name: &str| -> Result<Vec<f64>, Error> {
        let col = data.column(name).ok_or_else(|| {
            Error::Model(format!("the indicator {name} is not a column of the data"))
        })?;
        let v: Vec<f64> = (0..n)
            .map(|r| {
                let x = data.get(r, col);
                if missing(x) { f64::NAN } else { x }
            })
            .collect();
        Ok(centre(v))
    };
    for (k, c) in model.constructs.iter().enumerate() {
        let Some(it) = &c.interaction else {
            continue;
        };
        let [xn, mn] = &it.of;
        let find = |name: &str| -> Result<&Construct, Error> {
            model
                .constructs
                .iter()
                .find(|o| o.name == *name)
                .filter(|o| !o.indicators.is_empty() && o.interaction.is_none())
                .ok_or_else(|| {
                    Error::Model(format!(
                        "{}: {name} isn't a construct measured by indicators (an interaction term multiplies two such constructs)",
                        c.name
                    ))
                })
        };
        let (x, m) = (find(xn)?, find(mn)?);
        if !c.indicators.is_empty() {
            return Err(Error::Model(format!(
                "{} is an interaction term: its indicators are made from {xn}'s and {mn}'s",
                c.name
            )));
        }
        let pairs: Vec<(&String, &String)> = if x.indicators.len() == m.indicators.len() {
            x.indicators.iter().zip(&m.indicators).collect()
        } else {
            x.indicators
                .iter()
                .flat_map(|a| m.indicators.iter().map(move |b| (a, b)))
                .collect()
        };
        let mut names = Vec::with_capacity(pairs.len());
        for (a, b) in &pairs {
            let (ca, cb) = (centred(a)?, centred(b)?);
            let prod: Vec<f64> = ca.iter().zip(&cb).map(|(u, v)| u * v).collect();
            let name = product_name(a, b);
            if data.column(&name).is_some() || extra.iter().any(|(e, _)| *e == name) {
                return Err(Error::Model(format!(
                    "the product indicator {name} would repeat a column name"
                )));
            }
            extra.push((name.clone(), centre(prod)));
            names.push(name);
        }
        // All pairs: products sharing an indicator have correlated errors.
        if x.indicators.len() != m.indicators.len() {
            for (i, (a1, b1)) in pairs.iter().enumerate() {
                for (j, (a2, b2)) in pairs.iter().enumerate().skip(i + 1) {
                    if a1 == a2 || b1 == b2 {
                        out.covariances.push(Covariance::new(&names[i], &names[j]));
                    }
                }
            }
        }
        let oc = &mut out.constructs[k];
        oc.indicators = names;
        oc.interaction = None;
    }
    let mut cols: Vec<(String, Vec<f64>)> = data
        .names()
        .iter()
        .enumerate()
        .map(|(c, name)| (name.clone(), data.column_values(c)))
        .collect();
    cols.extend(extra);
    let mut d = Data::from_columns(cols).map_err(|e| Error::Data(e.to_string()))?;
    for c in 0..data.cols() {
        if let Some(l) = data.levels(c) {
            d.set_levels(c, l.to_vec());
        }
    }
    Ok(Some((d, out)))
}

/// `v` minus its mean over the values present (NaN stays NaN).
fn centre(v: Vec<f64>) -> Vec<f64> {
    let (s, k) = v
        .iter()
        .filter(|x| x.is_finite())
        .fold((0.0, 0usize), |(s, k), x| (s + x, k + 1));
    let mean = if k > 0 { s / k as f64 } else { 0.0 };
    v.into_iter().map(|x| x - mean).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kantor_pls::{InteractionMethod, Path};

    #[test]
    fn matched_pairs_and_all_pairs() {
        let col = |k: f64| {
            (0..30)
                .map(|r| ((r * 7 + k as usize) % 5) as f64 + 1.0)
                .collect()
        };
        let data = Data::from_columns(vec![
            ("x1".into(), col(1.0)),
            ("x2".into(), col(2.0)),
            ("m1".into(), col(3.0)),
            ("m2".into(), col(4.0)),
            ("m3".into(), col(5.0)),
            ("y1".into(), col(6.0)),
        ])
        .unwrap();
        let mut model = Model {
            constructs: vec![
                Construct::reflective("X", &["x1", "x2"]),
                Construct::reflective("M", &["m1", "m2"]),
                Construct::interaction("XM", "X", "M", InteractionMethod::ProductIndicator),
                Construct::reflective("Y", &["y1"]),
            ],
            paths: vec![
                Path::new("X", "Y"),
                Path::new("M", "Y"),
                Path::new("XM", "Y"),
            ],
            ..Default::default()
        };
        let opts = SemOptions::default();
        let (d, m) = expand(&data, &model, &opts).unwrap().unwrap();
        assert_eq!(m.constructs[2].indicators, ["x1×m1", "x2×m2"]);
        assert!(m.covariances.is_empty());
        // Double-mean-centred: the products have mean 0.
        let c = d.column("x1×m1").unwrap();
        let mean: f64 = d.column_values(c).iter().sum::<f64>() / 30.0;
        assert!(mean.abs() < 1e-12);
        // Unequal counts: every pair, shared indicators' errors correlated.
        model.constructs[1] = Construct::reflective("M", &["m1", "m2", "m3"]);
        let (_, m) = expand(&data, &model, &opts).unwrap().unwrap();
        assert_eq!(m.constructs[2].indicators.len(), 6);
        // x1×m1 shares with x1×m2, x1×m3, x2×m1: 3 per product, 9 pairs.
        assert_eq!(m.covariances.len(), 9);
    }
}
