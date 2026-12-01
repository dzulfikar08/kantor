//! Exploratory factor analysis as SPSS FACTOR: KMO and Bartlett's test
//! (with each variable's measure of sampling adequacy from the anti-image
//! correlations), communalities, Total Variance Explained, the scree
//! plot's eigenvalues, principal components or principal axis factoring,
//! and varimax, promax or direct oblimin rotation (Kaiser normalization).
//!
//! The algorithms are SPSS's published ones (SPSS Statistics Algorithms,
//! FACTOR): principal axis factoring starts from squared multiple
//! correlations and stops when no communality changes by more than the
//! convergence criterion (.001, 25 iterations); varimax rotates pairs of
//! factors (Kaiser, 1958), then reflects factors with negative sums and
//! orders them by their sums of squared loadings; promax (κ = 4) fits the
//! row-normalized varimax loadings raised to κ (Hendrickson & White,
//! 1964). Direct oblimin (δ = 0) minimizes the same criterion SPSS's
//! pairwise algorithm does, here by gradient projection (Jennrich, 2002).
//! Rotations iterate to full convergence (SPSS stops after 25 cycles or a
//! change below 10⁻⁵; the printed digits agree).

use serde::{Deserialize, Serialize};

use crate::data::{Context, Table};
use crate::dist::chi2_upper;
use crate::linalg::{determinant, invert, sym_eigen};
use crate::messages::{Error, Note, codes};
use crate::util::{complete_rows, pick, read_numeric};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Extraction {
    /// Principal components.
    #[default]
    #[serde(alias = "pca")]
    Pc,
    /// Principal axis factoring.
    #[serde(alias = "pa")]
    Paf,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rotation {
    None,
    #[default]
    Varimax,
    Promax,
    Oblimin,
}

/// Options of [`factor`].
#[derive(Clone, Copy, Debug)]
pub struct FactorOptions {
    pub extraction: Extraction,
    pub rotation: Rotation,
    /// A fixed number of factors; `None`: eigenvalues over 1.
    pub factors: Option<usize>,
    pub iterations: usize,
    pub convergence: f64,
    pub kappa: f64,
    pub delta: f64,
}

impl Default for FactorOptions {
    fn default() -> Self {
        Self {
            extraction: Extraction::Pc,
            rotation: Rotation::Varimax,
            factors: None,
            iterations: 25,
            convergence: 0.001,
            kappa: 4.0,
            delta: 0.0,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct FactorResult {
    pub variables: Vec<String>,
    /// Cases used (listwise).
    pub n: usize,
    pub extraction: Extraction,
    pub rotation: Rotation,
    /// Kaiser-Meyer-Olkin measure of sampling adequacy.
    pub kmo: f64,
    /// Each variable's measure of sampling adequacy (the anti-image
    /// correlation matrix's diagonal).
    pub msa: Vec<f64>,
    pub bartlett: Bartlett,
    pub determinant: f64,
    pub communalities: Vec<Communality>,
    /// Initial eigenvalues of the correlation matrix (all of them; the
    /// scree plot).
    pub initial: Vec<VarianceRow>,
    /// Extraction sums of squared loadings.
    pub extracted: Vec<VarianceRow>,
    /// Rotation sums of squared loadings (oblique: of the structure
    /// matrix, without percentages, as SPSS).
    pub rotated_ss: Vec<VarianceRow>,
    pub factors: usize,
    /// Extraction iterations (principal axis factoring).
    pub iterations: usize,
    /// Unrotated loadings (Component Matrix / Factor Matrix), one row per
    /// variable.
    pub loadings: Vec<Vec<f64>>,
    /// Rotated loadings (orthogonal) or the pattern matrix (oblique).
    pub rotated: Option<Vec<Vec<f64>>>,
    /// The structure matrix (oblique).
    pub structure: Option<Vec<Vec<f64>>>,
    /// The factors' correlations (oblique).
    pub factor_correlations: Option<Vec<Vec<f64>>>,
    /// The variables' order "sorted by size": grouped by the factor they
    /// load highest on, largest loadings first.
    pub sorted: Vec<usize>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Bartlett {
    pub chi_square: f64,
    pub df: usize,
    pub sig: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Communality {
    pub variable: String,
    pub initial: f64,
    pub extraction: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct VarianceRow {
    pub total: f64,
    pub percent: f64,
    pub cumulative: f64,
}

fn variance_rows(totals: &[f64], p: usize, percent: bool) -> Vec<VarianceRow> {
    let mut cum = 0.0;
    totals
        .iter()
        .map(|&t| {
            let pc = 100.0 * t / p as f64;
            cum += pc;
            VarianceRow {
                total: t,
                percent: if percent { pc } else { f64::NAN },
                cumulative: if percent { cum } else { f64::NAN },
            }
        })
        .collect()
}

/// A p × m matrix as rows.
type M = Vec<Vec<f64>>;

fn col_ss(l: &M, j: usize) -> f64 {
    l.iter().map(|r| r[j] * r[j]).sum()
}

fn col_sum(l: &M, j: usize) -> f64 {
    l.iter().map(|r| r[j]).sum()
}

/// Loadings from eigenvalues and vectors: Ω Γ^½ (first `m`).
fn loadings_of(vals: &[f64], vecs: &[Vec<f64>], p: usize, m: usize) -> M {
    (0..p)
        .map(|i| {
            (0..m)
                .map(|j| vecs[j][i] * vals[j].max(0.0).sqrt())
                .collect()
        })
        .collect()
}

fn reflect_positive(l: &mut M) -> Vec<f64> {
    let m = l.first().map_or(0, Vec::len);
    let signs: Vec<f64> = (0..m)
        .map(|j| if col_sum(l, j) < 0.0 { -1.0 } else { 1.0 })
        .collect();
    for r in l.iter_mut() {
        for j in 0..m {
            r[j] *= signs[j];
        }
    }
    signs
}

fn row_norms(l: &M) -> Vec<f64> {
    l.iter()
        .map(|r| r.iter().map(|v| v * v).sum::<f64>().sqrt())
        .collect()
}

/// Varimax by Kaiser's pairwise rotations on Kaiser-normalized loadings,
/// reflected and ordered as SPSS.
fn varimax(l: &M) -> M {
    let p = l.len();
    let m = l.first().map_or(0, Vec::len);
    let h = row_norms(l);
    let mut b: M = l
        .iter()
        .zip(&h)
        .map(|(r, &hi)| {
            r.iter()
                .map(|v| if hi > 0.0 { v / hi } else { 0.0 })
                .collect()
        })
        .collect();
    let n = p as f64;
    // Rotate until a whole cycle turns no pair by more than 10⁻¹³ rad
    // (SPSS stops when the criterion changes by 10⁻⁵ or less; the extra
    // cycles only change digits beyond those printed).
    for _ in 0..5000 {
        let mut turned = 0f64;
        for j in 0..m {
            for k in j + 1..m {
                let (mut a_, mut b_, mut c_, mut d_) = (0.0, 0.0, 0.0, 0.0);
                for r in &b {
                    let u = r[j] * r[j] - r[k] * r[k];
                    let v = 2.0 * r[j] * r[k];
                    a_ += u;
                    b_ += v;
                    c_ += u * u - v * v;
                    d_ += 2.0 * u * v;
                }
                let x = d_ - 2.0 * a_ * b_ / n;
                let y = c_ - (a_ * a_ - b_ * b_) / n;
                let phi = x.atan2(y) / 4.0;
                turned = turned.max(phi.abs());
                if phi.sin().abs() <= 1e-15 {
                    continue;
                }
                let (s, c) = phi.sin_cos();
                for r in b.iter_mut() {
                    let (bj, bk) = (r[j], r[k]);
                    r[j] = bj * c + bk * s;
                    r[k] = -bj * s + bk * c;
                }
            }
        }
        if turned < 1e-13 {
            break;
        }
    }
    let mut out: M = b
        .iter()
        .zip(&h)
        .map(|(r, &hi)| r.iter().map(|v| v * hi).collect())
        .collect();
    reflect_positive(&mut out);
    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &c| col_ss(&out, c).total_cmp(&col_ss(&out, a)));
    out.iter()
        .map(|r| order.iter().map(|&j| r[j]).collect())
        .collect()
}

fn mat_mul(a: &[f64], b: &[f64], n: usize) -> Vec<f64> {
    let mut o = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..n {
            o[i * n + j] = (0..n).map(|k| a[i * n + k] * b[k * n + j]).sum();
        }
    }
    o
}

fn transpose(a: &[f64], n: usize) -> Vec<f64> {
    let mut o = vec![0.0; n * n];
    for i in 0..n {
        for j in 0..n {
            o[j * n + i] = a[i * n + j];
        }
    }
    o
}

/// `l` (p × m) times `t` (m × m, row-major).
fn times(l: &M, t: &[f64], m: usize) -> M {
    l.iter()
        .map(|r| {
            (0..m)
                .map(|j| (0..m).map(|k| r[k] * t[k * m + j]).sum())
                .collect()
        })
        .collect()
}

/// Promax from the varimax loadings `v` (SPSS's algorithm): the pattern
/// and the factor correlations.
fn promax(v: &M, kappa: f64) -> Option<(M, Vec<f64>)> {
    let m = v.first().map_or(0, Vec::len);
    let h = row_norms(v);
    // P = |λ/h|^(κ+1) / (λ/h).
    let target: M = v
        .iter()
        .zip(&h)
        .map(|(r, &hi)| {
            r.iter()
                .map(|&x| {
                    let y = if hi > 0.0 { x / hi } else { 0.0 };
                    if y == 0.0 {
                        0.0
                    } else {
                        y.abs().powf(kappa + 1.0) / y
                    }
                })
                .collect()
        })
        .collect();
    // L = (V'V)⁻¹ V'P.
    let mut vtv = vec![0.0; m * m];
    let mut vtp = vec![0.0; m * m];
    for i in 0..m {
        for j in 0..m {
            vtv[i * m + j] = v.iter().map(|r| r[i] * r[j]).sum();
            vtp[i * m + j] = v.iter().zip(&target).map(|(r, t)| r[i] * t[j]).sum();
        }
    }
    let l = mat_mul(&invert(&vtv, m)?, &vtp, m);
    // Q = L D, D = diag(L'L)^(−½).
    let mut q = l.clone();
    for j in 0..m {
        let d = (0..m)
            .map(|i| l[i * m + j] * l[i * m + j])
            .sum::<f64>()
            .sqrt();
        for i in 0..m {
            q[i * m + j] /= d;
        }
    }
    let qtq_inv = invert(&mat_mul(&transpose(&q, m), &q, m), m)?;
    // C = diag((Q'Q)⁻¹)^(−½); pattern = V Q C⁻¹; Φ = C (Q'Q)⁻¹ C.
    let c: Vec<f64> = (0..m).map(|i| 1.0 / qtq_inv[i * m + i].sqrt()).collect();
    let mut qc = q.clone();
    for i in 0..m {
        for j in 0..m {
            qc[i * m + j] /= c[j];
        }
    }
    let pattern = times(v, &qc, m);
    let mut phi = vec![0.0; m * m];
    for i in 0..m {
        for j in 0..m {
            phi[i * m + j] = c[i] * qtq_inv[i * m + j] * c[j];
        }
    }
    Some((pattern, phi))
}

/// Direct oblimin (δ) by Jennrich's (2002) gradient projection on the
/// Kaiser-normalized loadings: the pattern and the factor correlations.
fn oblimin(l: &M, delta: f64) -> Option<(M, Vec<f64>)> {
    let p = l.len();
    let m = l.first().map_or(0, Vec::len);
    let h = row_norms(l);
    let a: M = l
        .iter()
        .zip(&h)
        .map(|(r, &hi)| {
            r.iter()
                .map(|v| if hi > 0.0 { v / hi } else { 0.0 })
                .collect()
        })
        .collect();
    let pn = p as f64;
    // Q(L) = ¼ Σ L² ∘ (I − δ/p 11') L² N, N = 11' − I; ∂Q/∂L = L ∘ X.
    let crit = |lm: &M| -> (f64, M) {
        let l2: M = lm
            .iter()
            .map(|r| r.iter().map(|v| v * v).collect())
            .collect();
        let col: Vec<f64> = (0..m).map(|j| l2.iter().map(|r| r[j]).sum()).collect();
        let mut f = 0.0;
        let mut g = vec![vec![0.0; m]; p];
        for i in 0..p {
            let row: f64 = l2[i].iter().sum();
            for j in 0..m {
                // (L² N)_ij = Σ_{k≠j} L²_ik; centred by columns for δ.
                let ln = row - l2[i][j];
                let cn: f64 = (0..m).filter(|&k| k != j).map(|k| col[k]).sum();
                let x = ln - delta / pn * cn;
                f += l2[i][j] * x / 4.0;
                g[i][j] = lm[i][j] * x;
            }
        }
        (f, g)
    };
    let pattern_of = |t: &[f64]| -> Option<M> {
        let tinv_t = transpose(&invert(t, m)?, m);
        Some(times(&a, &tinv_t, m))
    };
    // ∂f/∂T = −(L' G T⁻¹)'.
    let grad_t = |lm: &M, gq: &M, t: &[f64]| -> Option<Vec<f64>> {
        let mut ltg = vec![0.0; m * m];
        for i in 0..m {
            for j in 0..m {
                ltg[i * m + j] = lm.iter().zip(gq).map(|(r, g)| r[i] * g[j]).sum();
            }
        }
        let prod = mat_mul(&ltg, &invert(t, m)?, m);
        Some(transpose(&prod, m).iter().map(|v| -v).collect())
    };
    let mut t = vec![0.0; m * m];
    for i in 0..m {
        t[i * m + i] = 1.0;
    }
    let mut lm = pattern_of(&t)?;
    let (mut f, gq) = crit(&lm);
    let mut g = grad_t(&lm, &gq, &t)?;
    let mut al = 1.0;
    for _ in 0..100_000 {
        // Project the gradient: Gp = G − T diag(1'(T ∘ G)).
        let mut gp = g.clone();
        for j in 0..m {
            let d: f64 = (0..m).map(|i| t[i * m + j] * g[i * m + j]).sum();
            for i in 0..m {
                gp[i * m + j] -= t[i * m + j] * d;
            }
        }
        let s = gp.iter().map(|v| v * v).sum::<f64>().sqrt();
        if s < 1e-11 {
            break;
        }
        al *= 2.0;
        let mut accepted = None;
        for _ in 0..=10 {
            let mut x: Vec<f64> = t.iter().zip(&gp).map(|(a, b)| a - al * b).collect();
            for j in 0..m {
                let nrm = (0..m)
                    .map(|i| x[i * m + j] * x[i * m + j])
                    .sum::<f64>()
                    .sqrt();
                for i in 0..m {
                    x[i * m + j] /= nrm;
                }
            }
            let ln = pattern_of(&x)?;
            let (ft, gqt) = crit(&ln);
            let better = f - ft > 0.5 * s * s * al;
            accepted = Some((x, ln, ft, gqt));
            if better {
                break;
            }
            al /= 2.0;
        }
        let (x, ln, ft, gqt) = accepted?;
        g = grad_t(&ln, &gqt, &x)?;
        t = x;
        lm = ln;
        f = ft;
    }
    let pattern: M = lm
        .iter()
        .zip(&h)
        .map(|(r, &hi)| r.iter().map(|v| v * hi).collect())
        .collect();
    let phi = mat_mul(&transpose(&t, m), &t, m);
    Some((pattern, phi))
}

/// Reflect oblique factors with negative sums (pattern columns and the
/// correlations with them).
fn reflect_oblique(pattern: &mut M, phi: &mut [f64], m: usize) {
    let signs = reflect_positive(pattern);
    for i in 0..m {
        for j in 0..m {
            phi[i * m + j] *= signs[i] * signs[j];
        }
    }
}

/// The order "sorted by size".
fn sort_order(l: &M) -> Vec<usize> {
    let m = l.first().map_or(0, Vec::len);
    let best = |r: &Vec<f64>| -> usize {
        (0..m)
            .max_by(|&a, &b| r[a].abs().total_cmp(&r[b].abs()))
            .unwrap_or(0)
    };
    let mut idx: Vec<usize> = (0..l.len()).collect();
    idx.sort_by(|&a, &b| {
        let (fa, fb) = (best(&l[a]), best(&l[b]));
        fa.cmp(&fb)
            .then(l[b][fb].abs().total_cmp(&l[a][fa].abs()))
            .then(a.cmp(&b))
    });
    idx
}

pub fn factor(
    ctx: &Context,
    table: &Table,
    variables: &[String],
    opts: FactorOptions,
) -> Result<FactorResult, Error> {
    if variables.len() < 3 {
        return Err(Error::new(
            codes::INVALID_SPEC,
            &["factor analysis needs at least three variables"],
        ));
    }
    let mut notes = Vec::new();
    let cols = read_numeric(ctx, table, variables, &mut notes)?;
    let refs: Vec<&[f64]> = cols.iter().map(|c| c.values.as_slice()).collect();
    let rows = complete_rows(&refs);
    let p = cols.len();
    let n = rows.len();
    if n < p + 1 {
        return Err(Error::new(
            codes::TOO_FEW_CASES,
            &["factor", &n.to_string(), &(p + 1).to_string()],
        ));
    }
    let data: Vec<Vec<f64>> = cols.iter().map(|c| pick(&c.values, &rows)).collect();
    let names: Vec<String> = cols.iter().map(|c| c.name.clone()).collect();
    for (c, name) in data.iter().zip(&names) {
        if crate::util::variance(c) <= 0.0 {
            return Err(Error::new(codes::CONSTANT, &[name]));
        }
    }
    let (rm, _) = crate::linalg::correlations(&data);
    let r = rm.a.clone();
    let det = determinant(&r, p);
    let inv = invert(&r, p).filter(|_| det > 0.0);
    if inv.is_none() {
        notes.push(Note::new(codes::NOT_POSITIVE_DEFINITE, &[]));
    }
    // KMO and the anti-image correlations.
    let (kmo, msa) = match &inv {
        Some(inv) => {
            let a = |i: usize, j: usize| -inv[i * p + j] / (inv[i * p + i] * inv[j * p + j]).sqrt();
            let (mut sr, mut sa) = (0.0, 0.0);
            let mut msa = Vec::with_capacity(p);
            for i in 0..p {
                let (mut ri, mut ai) = (0.0, 0.0);
                for j in 0..p {
                    if i != j {
                        ri += r[i * p + j] * r[i * p + j];
                        ai += a(i, j) * a(i, j);
                    }
                }
                sr += ri;
                sa += ai;
                msa.push(ri / (ri + ai));
            }
            (sr / (sr + sa), msa)
        }
        None => (f64::NAN, vec![f64::NAN; p]),
    };
    let chi = -((n as f64) - 1.0 - (2.0 * p as f64 + 5.0) / 6.0) * det.ln();
    let df = p * (p - 1) / 2;
    let bartlett = Bartlett {
        chi_square: chi,
        df,
        sig: chi2_upper(chi, df as f64),
    };
    let (vals, vecs) = sym_eigen(&r, p);
    let m = match opts.factors {
        Some(k) if k >= 1 => k.min(p),
        _ => vals.iter().filter(|&&v| v > 1.0).count().max(1),
    };
    let mut iterations = 0;
    let (initial_comm, mut loadings) = match opts.extraction {
        Extraction::Pc => (vec![1.0; p], loadings_of(&vals, &vecs, p, m)),
        Extraction::Paf => {
            let smc: Vec<f64> = match &inv {
                Some(inv) => (0..p).map(|i| 1.0 - 1.0 / inv[i * p + i]).collect(),
                None => (0..p)
                    .map(|i| {
                        (0..p)
                            .filter(|&j| j != i)
                            .map(|j| r[i * p + j].abs())
                            .fold(0.0, f64::max)
                    })
                    .collect(),
            };
            let mut h = smc.clone();
            let mut l = Vec::new();
            let mut converged = false;
            let max_it = opts.iterations.max(1);
            for it in 1..=max_it {
                iterations = it;
                let mut rr = r.clone();
                for i in 0..p {
                    rr[i * p + i] = h[i];
                }
                let (v, w) = sym_eigen(&rr, p);
                l = loadings_of(&v, &w, p, m);
                let hn: Vec<f64> = l
                    .iter()
                    .map(|row| row.iter().map(|x| x * x).sum())
                    .collect();
                let change = hn
                    .iter()
                    .zip(&h)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f64::max);
                h = hn;
                if change < opts.convergence {
                    converged = true;
                    break;
                }
            }
            if !converged {
                notes.push(Note::new(
                    codes::EXTRACTION_ITERATIONS,
                    &[&max_it.to_string()],
                ));
            }
            if h.iter().any(|&x| x > 1.0) {
                notes.push(Note::new(codes::HEYWOOD, &[]));
            }
            (smc, l)
        }
    };
    reflect_positive(&mut loadings);
    let communalities: Vec<Communality> = names
        .iter()
        .zip(&loadings)
        .zip(&initial_comm)
        .map(|((name, row), &init)| Communality {
            variable: name.clone(),
            initial: init,
            extraction: row.iter().map(|x| x * x).sum(),
        })
        .collect();
    let ss: Vec<f64> = (0..m).map(|j| col_ss(&loadings, j)).collect();
    let mut rotated = None;
    let mut structure = None;
    let mut factor_correlations = None;
    let mut rotated_ss = Vec::new();
    if m >= 2 {
        match opts.rotation {
            Rotation::None => {}
            Rotation::Varimax => {
                let v = varimax(&loadings);
                let s: Vec<f64> = (0..m).map(|j| col_ss(&v, j)).collect();
                rotated_ss = variance_rows(&s, p, true);
                rotated = Some(v);
            }
            Rotation::Promax | Rotation::Oblimin => {
                let res = if opts.rotation == Rotation::Promax {
                    promax(&varimax(&loadings), opts.kappa.max(1.0))
                } else {
                    oblimin(&loadings, opts.delta)
                };
                if let Some((mut pat, mut phi)) = res {
                    reflect_oblique(&mut pat, &mut phi, m);
                    let st = times(&pat, &phi, m);
                    let s: Vec<f64> = (0..m).map(|j| col_ss(&st, j)).collect();
                    rotated_ss = variance_rows(&s, p, false);
                    factor_correlations =
                        Some((0..m).map(|i| phi[i * m..(i + 1) * m].to_vec()).collect());
                    structure = Some(st);
                    rotated = Some(pat);
                } else {
                    notes.push(Note::new(codes::NOT_CONVERGED, &["rotation"]));
                }
            }
        }
    } else if opts.rotation != Rotation::None {
        notes.push(Note::new(codes::ONE_FACTOR, &[]));
    }
    let sorted = sort_order(rotated.as_ref().unwrap_or(&loadings));
    Ok(FactorResult {
        variables: names,
        n,
        extraction: opts.extraction,
        rotation: if rotated.is_some() {
            opts.rotation
        } else {
            Rotation::None
        },
        kmo,
        msa,
        bartlett,
        determinant: det,
        communalities,
        initial: variance_rows(&vals, p, true),
        extracted: variance_rows(&ss, p, true),
        rotated_ss,
        factors: m,
        iterations,
        loadings,
        rotated,
        structure,
        factor_correlations,
        sorted,
        notes,
    })
}
