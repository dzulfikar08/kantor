//! Maximum likelihood: the fit function, its gradient, expected and
//! observed information and casewise scores, Fisher scoring with step
//! halving, and starting values.
//!
//! Complete data: F = Σ_g w_g [ln|Σ_g| + tr(S_g Σ_g⁻¹) − ln|S_g| − p +
//! (x̄_g − μ_g)ᵀ Σ_g⁻¹ (x̄_g − μ_g)], w_g = n_g / n, chi² = n F, the mean
//! term only with a mean structure. With the Wishart likelihood (AMOS,
//! LISREL) S_g divides by N_g − 1 and n_g = N_g − 1; with the normal one
//! by N_g and n_g = N_g.
//!
//! Incomplete data (FIML): each group's cases are grouped by the
//! indicators they answered (a block per pattern, weight N_pattern / N_g),
//! F_g = Σ_blocks w [ln|Σ_oo| + tr(Σ_oo⁻¹ S_b) + d_bᵀ Σ_oo⁻¹ d_b] − F_g(H1)
//! with S_b the pattern's covariance matrix (divisor N_pattern) and d_b
//! its mean minus μ_o: −2/N_g times the casewise log-likelihood, less the
//! saturated model's, so chi² = n F again.

use crate::linalg::Mat;
use crate::spec::{Implied, Kind, Mats, Spec};

/// The cases of one answer pattern (FIML).
#[derive(Clone, Debug)]
pub struct Block {
    /// The indicators answered.
    pub obs: Vec<usize>,
    /// N_pattern / N_g.
    pub w: f64,
    /// Covariance matrix of the answered indicators (divisor N_pattern).
    pub s: Mat,
    pub mean: Vec<f64>,
}

/// One group's sample moments.
#[derive(Clone, Debug)]
pub struct Sample {
    /// The covariance matrix: S (complete data, with the likelihood's
    /// divisor) or the saturated model's estimate (FIML).
    pub s: Mat,
    /// The means: x̄ or the saturated model's.
    pub mean: Vec<f64>,
    /// What F_g subtracts so that the saturated model has F = 0: ln|S| + p
    /// (complete data) or the saturated model's F (FIML).
    pub constant: f64,
    /// n_g: the multiplier of F_g in chi².
    pub n: f64,
    /// N_g: the group's cases.
    pub nobs: f64,
    /// The answer patterns (FIML); empty for complete data.
    pub blocks: Vec<Block>,
}

impl Sample {
    pub fn with_mean(s: Mat, mean: Vec<f64>, n: f64, nobs: f64) -> Option<Sample> {
        let (_, s_logdet) = s.spd_inverse()?;
        let p = s.rows as f64;
        Some(Sample {
            s,
            mean,
            constant: s_logdet + p,
            n,
            nobs,
            blocks: Vec::new(),
        })
    }
}

pub fn total_n(samples: &[Sample]) -> f64 {
    samples.iter().map(|s| s.n).sum()
}

/// One block's state at the implied moments.
pub struct BlockState {
    pub obs: Vec<usize>,
    pub w: f64,
    /// Σ_oo⁻¹.
    pub inv: Mat,
    /// Σ_oo⁻¹ (Σ_oo − S_b − d dᵀ) Σ_oo⁻¹.
    pub r: Mat,
    /// Σ_oo⁻¹ d, d = the block's mean − μ_o (0 without a mean structure).
    pub md: Vec<f64>,
}

/// One group's state.
pub struct GroupState {
    pub blocks: Vec<BlockState>,
    pub f: f64,
}

fn group_state(sample: &Sample, imp: &Implied, means: bool) -> Option<GroupState> {
    let full: Vec<usize> = (0..imp.sigma.rows).collect();
    let complete = [Block {
        obs: full,
        w: 1.0,
        s: sample.s.clone(),
        mean: sample.mean.clone(),
    }];
    let blocks: &[Block] = if sample.blocks.is_empty() {
        &complete
    } else {
        &sample.blocks
    };
    let mut f = -sample.constant;
    let mut out = Vec::with_capacity(blocks.len());
    for b in blocks {
        let po = b.obs.len();
        let sig = imp.sigma.select(&b.obs, &b.obs);
        let (inv, logdet) = sig.spd_inverse()?;
        let d: Vec<f64> = if means {
            b.obs
                .iter()
                .enumerate()
                .map(|(x, &i)| b.mean[x] - imp.mu[i])
                .collect()
        } else {
            vec![0.0; po]
        };
        let md = inv.mul_vec(&d);
        let mut tr = 0.0;
        for i in 0..po {
            for j in 0..po {
                tr += b.s[(i, j)] * inv[(j, i)];
            }
        }
        let quad: f64 = d.iter().zip(&md).map(|(a, b)| a * b).sum();
        f += b.w * (logdet + tr + quad);
        let diff = Mat::from_fn(po, po, |i, j| sig[(i, j)] - b.s[(i, j)] - d[i] * d[j]);
        let r = inv.mul(&diff).mul(&inv);
        out.push(BlockState {
            obs: b.obs.clone(),
            w: b.w,
            inv,
            r,
            md,
        });
    }
    f.is_finite().then_some(GroupState { blocks: out, f })
}

/// F at `theta`; `None` when a Σ isn't positive definite or I − B is
/// singular.
pub fn objective(spec: &Spec, samples: &[Sample], theta: &[f64]) -> Option<f64> {
    State::new(spec, samples, theta).map(|s| s.f)
}

/// Per group: the implied moments and the blocks' states.
pub struct State {
    pub mats: Vec<Mats>,
    pub implied: Vec<Implied>,
    pub groups: Vec<GroupState>,
    pub f: f64,
}

impl State {
    pub fn new(spec: &Spec, samples: &[Sample], theta: &[f64]) -> Option<State> {
        let n = total_n(samples);
        let mats = spec.mats(theta);
        let mut implied = Vec::new();
        let mut groups = Vec::new();
        let mut f = 0.0;
        for (m, s) in mats.iter().zip(samples) {
            let imp = Implied::of(m)?;
            let gs = group_state(s, &imp, spec.means)?;
            f += s.n / n * gs.f;
            groups.push(gs);
            implied.push(imp);
        }
        f.is_finite().then_some(State {
            mats,
            implied,
            groups,
            f,
        })
    }

    /// Σ⁻¹ of group `g` (complete data).
    pub fn inv(&self, g: usize) -> &Mat {
        &self.groups[g].blocks[0].inv
    }
}

/// A parameter's derivative pieces in one block of one group it appears
/// in.
struct Piece {
    g: usize,
    b: usize,
    /// dΣ_oo = u vᵀ + v uᵀ (restricted to the block).
    u: Vec<f64>,
    v: Vec<f64>,
    mu: Vec<f64>,
    mv: Vec<f64>,
    /// dμ_o and Σ_oo⁻¹ dμ_o.
    dm: Option<(Vec<f64>, Vec<f64>)>,
}

fn restrict(v: &[f64], obs: &[usize]) -> Vec<f64> {
    obs.iter().map(|&i| v[i]).collect()
}

fn pieces_of(st: &State, slots: &[(usize, Kind)]) -> Vec<Piece> {
    let mut out = Vec::new();
    for &(g, kind) in slots {
        let (u, v) = st.implied[g].pieces(kind);
        let dm = st.implied[g].mean_piece(kind);
        let sig = Implied::moves_sigma(kind);
        for (b, bs) in st.groups[g].blocks.iter().enumerate() {
            let (uo, vo) = if sig {
                (restrict(&u, &bs.obs), restrict(&v, &bs.obs))
            } else {
                (vec![0.0; bs.obs.len()], vec![0.0; bs.obs.len()])
            };
            let (mu, mv) = if sig {
                (bs.inv.mul_vec(&uo), bs.inv.mul_vec(&vo))
            } else {
                (uo.clone(), vo.clone())
            };
            let dm = dm.as_ref().map(|d| {
                let dmo = restrict(d, &bs.obs);
                let m = bs.inv.mul_vec(&dmo);
                (dmo, m)
            });
            out.push(Piece {
                g,
                b,
                u: uo,
                v: vo,
                mu,
                mv,
                dm,
            });
        }
    }
    out
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// E[∂²F/∂θ_k∂θ_l] between two parameters (weighted by group and
/// block).
fn info_pair(a: &[Piece], b: &[Piece], w: &[f64], st: &State) -> f64 {
    let mut s = 0.0;
    for pa in a {
        for pb in b {
            if pa.g != pb.g || pa.b != pb.b {
                continue;
            }
            let wb = w[pa.g] * st.groups[pa.g].blocks[pa.b].w;
            // tr(M (u vᵀ + v uᵀ) M (c dᵀ + d cᵀ)) = 2[(uᵀMd)(vᵀMc) + (uᵀMc)(vᵀMd)].
            let mut x = 2.0
                * (dot(&pa.mu, &pb.v) * dot(&pa.mv, &pb.u)
                    + dot(&pa.mu, &pb.u) * dot(&pa.mv, &pb.v));
            if let (Some((_, ma)), Some((db, _))) = (&pa.dm, &pb.dm) {
                x += 2.0 * dot(ma, db);
            }
            s += wb * x;
        }
    }
    s
}

/// ∂F/∂θ.
fn grad_of(a: &[Piece], st: &State, w: &[f64]) -> f64 {
    a.iter()
        .map(|p| {
            let bs = &st.groups[p.g].blocks[p.b];
            let mut x = 2.0 * dot(&p.u, &bs.r.mul_vec(&p.v));
            if let Some((dm, _)) = &p.dm {
                x -= 2.0 * dot(dm, &bs.md);
            }
            w[p.g] * bs.w * x
        })
        .sum()
}

fn weights(samples: &[Sample]) -> Vec<f64> {
    let n = total_n(samples);
    samples.iter().map(|s| s.n / n).collect()
}

fn param_pieces(spec: &Spec, st: &State) -> Vec<Vec<Piece>> {
    spec.params
        .iter()
        .map(|p| {
            let slots: Vec<(usize, Kind)> = p.slots.iter().map(|s| (s.group, s.kind)).collect();
            pieces_of(st, &slots)
        })
        .collect()
}

/// The free parameters' expected information E[∂²F] and gradient.
pub fn info_grad(spec: &Spec, samples: &[Sample], st: &State) -> (Mat, Vec<f64>) {
    let w = weights(samples);
    let ps = param_pieces(spec, st);
    let q = ps.len();
    let mut h = Mat::zeros(q, q);
    for k in 0..q {
        for l in 0..=k {
            let v = info_pair(&ps[k], &ps[l], &w, st);
            h[(k, l)] = v;
            h[(l, k)] = v;
        }
    }
    let g = ps.iter().map(|p| grad_of(p, st, &w)).collect();
    (h, g)
}

/// ∂F/∂θ at `theta`.
pub fn gradient(spec: &Spec, samples: &[Sample], theta: &[f64]) -> Option<Vec<f64>> {
    let st = State::new(spec, samples, theta)?;
    let w = weights(samples);
    let ps = param_pieces(spec, &st);
    Some(ps.iter().map(|p| grad_of(p, &st, &w)).collect())
}

/// The observed information ∂²F/∂θ∂θᵀ: the analytic gradient
/// differentiated numerically (Richardson's four points, h = 10⁻⁶, as
/// lavaan's `observed.information = "hessian"`).
pub fn observed_hessian(spec: &Spec, samples: &[Sample], theta: &[f64]) -> Option<Mat> {
    let q = theta.len();
    let h = 1e-6;
    let mut hess = Mat::zeros(q, q);
    for j in 0..q {
        let at = |d: f64| {
            let mut x = theta.to_vec();
            x[j] += d;
            gradient(spec, samples, &x)
        };
        let (l2, l1, r1, r2) = (at(-2.0 * h)?, at(-h)?, at(h)?, at(2.0 * h)?);
        for i in 0..q {
            hess[(i, j)] = (l2[i] - 8.0 * l1[i] + 8.0 * r1[i] - r2[i]) / (12.0 * h);
        }
    }
    for i in 0..q {
        for j in 0..i {
            let v = 0.5 * (hess[(i, j)] + hess[(j, i)]);
            hess[(i, j)] = v;
            hess[(j, i)] = v;
        }
    }
    Some(hess)
}

/// One case: the indicators answered and the answers.
#[derive(Clone, Debug)]
pub struct Case {
    pub obs: Vec<usize>,
    pub x: Vec<f64>,
}

/// A cell's dΣ pieces, dμ and whether it moves Σ.
type CellPieces = (Vec<f64>, Vec<f64>, Option<Vec<f64>>, bool);

/// Casewise scores ∂ log L_i / ∂θ of the cases of group `g` (one group:
/// robust statistics), n × q row-major. Without a mean structure the
/// means are the sample's.
pub fn scores(
    spec: &Spec,
    samples: &[Sample],
    theta: &[f64],
    g: usize,
    cases: &[Case],
) -> Option<Vec<Vec<f64>>> {
    let mats = spec.mats(theta);
    let imp = Implied::of(&mats[g])?;
    let mu: Vec<f64> = if spec.means {
        imp.mu.clone()
    } else {
        samples[g].mean.clone()
    };
    let slots: Vec<Vec<Kind>> = spec
        .params
        .iter()
        .map(|p| {
            p.slots
                .iter()
                .filter(|s| s.group == g)
                .map(|s| s.kind)
                .collect()
        })
        .collect();
    let full: Vec<CellPieces> = slots
        .iter()
        .flatten()
        .map(|&k| {
            let (u, v) = imp.pieces(k);
            (u, v, imp.mean_piece(k), Implied::moves_sigma(k))
        })
        .collect();
    // Σ_oo⁻¹ per pattern.
    let mut cache: std::collections::HashMap<Vec<usize>, Mat> = std::collections::HashMap::new();
    let mut out = Vec::with_capacity(cases.len());
    for c in cases {
        if !cache.contains_key(&c.obs) {
            let (inv, _) = imp.sigma.select(&c.obs, &c.obs).spd_inverse()?;
            cache.insert(c.obs.clone(), inv);
        }
        let inv = &cache[&c.obs];
        let r: Vec<f64> = c.obs.iter().zip(&c.x).map(|(&i, &x)| x - mu[i]).collect();
        let mr = inv.mul_vec(&r);
        let mut row = vec![0.0; slots.len()];
        let mut at = 0;
        for (k, ks) in slots.iter().enumerate() {
            for _ in ks {
                let (u, v, dm, sig) = &full[at];
                at += 1;
                if *sig {
                    let uo = restrict(u, &c.obs);
                    let vo = restrict(v, &c.obs);
                    let muo = inv.mul_vec(&uo);
                    row[k] += -dot(&muo, &vo) + dot(&uo, &mr) * dot(&vo, &mr);
                }
                if let Some(d) = dm {
                    row[k] += dot(&restrict(d, &c.obs), &mr);
                }
            }
        }
        out.push(row);
    }
    Some(out)
}

/// For cells not in the model (modification indices): the gradient, the
/// information with themselves and with every free parameter.
pub fn extra_info(
    spec: &Spec,
    samples: &[Sample],
    st: &State,
    extra: &[(usize, Kind)],
) -> Vec<(f64, f64, Vec<f64>)> {
    let w = weights(samples);
    let ps = param_pieces(spec, st);
    extra
        .iter()
        .map(|&e| {
            let pe = pieces_of(st, &[e]);
            let g = grad_of(&pe, st, &w);
            let hee = info_pair(&pe, &pe, &w, st);
            let hef = ps.iter().map(|p| info_pair(&pe, p, &w, st)).collect();
            (g, hee, hef)
        })
        .collect()
}

/// How the estimation ended.
#[derive(Clone, Debug)]
pub struct Fitted {
    pub theta: Vec<f64>,
    pub f: f64,
    pub iterations: usize,
    pub converged: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FitError {
    /// The start isn't admissible (Σ not positive definite).
    BadStart,
    /// The information matrix is singular: parameter k can't be told
    /// apart from the others.
    NotIdentified(usize),
}

/// Solve the symmetric system `h x = b`; `Err(k)` names the first
/// parameter whose column depends on the earlier ones.
pub fn solve_info(h: &Mat, b: &[f64]) -> Result<Vec<f64>, usize> {
    let q = h.rows;
    if q == 0 {
        return Ok(Vec::new());
    }
    // Scale to unit diagonal so the singularity test is relative.
    let d: Vec<f64> = (0..q).map(|i| h[(i, i)].max(0.0).sqrt()).collect();
    if let Some(k) = d.iter().position(|&x| x <= 0.0 || !x.is_finite()) {
        return Err(k);
    }
    let hs = Mat::from_fn(q, q, |i, j| h[(i, j)] / (d[i] * d[j]));
    match hs.cholesky() {
        Some(l) => {
            if (0..q).any(|i| l[(i, i)] < 1e-7) {
                return Err((0..q).find(|&i| l[(i, i)] < 1e-7).unwrap_or(0));
            }
            let bs: Vec<f64> = b.iter().zip(&d).map(|(x, s)| x / s).collect();
            let mut y = vec![0.0; q];
            for i in 0..q {
                let mut s = bs[i];
                for k in 0..i {
                    s -= l[(i, k)] * y[k];
                }
                y[i] = s / l[(i, i)];
            }
            let mut x = vec![0.0; q];
            for i in (0..q).rev() {
                let mut s = y[i];
                for k in i + 1..q {
                    s -= l[(k, i)] * x[k];
                }
                x[i] = s / l[(i, i)];
            }
            Ok(x.iter().zip(&d).map(|(x, s)| x / s).collect())
        }
        None => {
            // Find the first dependent column (Gram–Schmidt on the scaled
            // matrix's leading blocks).
            for k in 1..=q {
                let idx: Vec<usize> = (0..k).collect();
                if hs.select(&idx, &idx).cholesky().is_none() {
                    return Err(k - 1);
                }
            }
            Err(q - 1)
        }
    }
}

/// Fisher scoring from `start` until the gradient vanishes.
pub fn fit(
    spec: &Spec,
    samples: &[Sample],
    start: Vec<f64>,
    max_iter: usize,
) -> Result<Fitted, FitError> {
    let mut theta = start;
    let mut st = State::new(spec, samples, &theta).ok_or(FitError::BadStart)?;
    let mut iterations = 0;
    let mut converged = false;
    while iterations < max_iter {
        let (h, g) = info_grad(spec, samples, &st);
        let gmax = g.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        if gmax < 1e-10 {
            converged = true;
            break;
        }
        let neg: Vec<f64> = g.iter().map(|x| -x).collect();
        let delta = solve_info(&h, &neg).map_err(FitError::NotIdentified)?;
        iterations += 1;
        let mut step = 1.0;
        let mut moved = false;
        for _ in 0..40 {
            let trial: Vec<f64> = theta
                .iter()
                .zip(&delta)
                .map(|(t, d)| t + step * d)
                .collect();
            if let Some(next) = State::new(spec, samples, &trial)
                && next.f <= st.f + 1e-13 * st.f.abs().max(1.0)
            {
                let change = delta.iter().zip(&theta).fold(0.0f64, |m, (d, t)| {
                    m.max((step * d).abs() / (1.0 + t.abs()))
                });
                theta = trial;
                st = next;
                moved = true;
                if change < 1e-12 {
                    converged = true;
                }
                break;
            }
            step *= 0.5;
        }
        if converged {
            break;
        }
        if !moved {
            // No step lowers F any more: at the optimum within rounding
            // when the gradient is small.
            converged = gmax < 1e-6;
            break;
        }
    }
    if !converged && iterations >= max_iter {
        let (_, g) = info_grad(spec, samples, &st);
        converged = g.iter().all(|x| x.abs() < 1e-6);
    }
    Ok(Fitted {
        theta,
        f: st.f,
        iterations,
        converged,
    })
}

/// Starting values from the sample covariances: loadings from triads of
/// covariances in each block, the constructs' covariances from the
/// between-block covariances, paths by regression on those, error
/// variances as what the loadings leave, intercepts as the means.
pub fn start(spec: &Spec, samples: &[Sample]) -> Vec<f64> {
    let out = start_values(spec, samples);
    if State::new(spec, samples, &out).is_none() {
        return simple_start(spec, samples);
    }
    out
}

/// [`start`] without the admissibility check (least squares estimators).
pub fn start_values(spec: &Spec, samples: &[Sample]) -> Vec<f64> {
    let per_group: Vec<Mats> = samples.iter().map(|s| start_group(spec, s)).collect();
    let mut out = Vec::with_capacity(spec.q());
    for p in &spec.params {
        let v: f64 = p
            .slots
            .iter()
            .map(|s| per_group[s.group].get(s.kind))
            .sum::<f64>()
            / p.slots.len() as f64;
        out.push(v);
    }
    out
}

/// lavaan's "simple" start: loadings 1, error variances half the
/// indicator's variance, construct variances 0.05, paths 0, intercepts the
/// means.
fn simple_start(spec: &Spec, samples: &[Sample]) -> Vec<f64> {
    spec.params
        .iter()
        .map(|p| {
            let s = p.slots[0];
            let sm = &samples[s.group];
            match s.kind {
                Kind::Load(..) => 1.0,
                Kind::Beta(..) => 0.0,
                Kind::Psi(a, b) if a == b => 0.05,
                Kind::Psi(..) => 0.0,
                Kind::Theta(a, b) if a == b => 0.5 * sm.s[(a, a)],
                Kind::Theta(..) => 0.0,
                Kind::Nu(i) => sm.mean.get(i).copied().unwrap_or(0.0),
                Kind::Alpha(_) => 0.0,
            }
        })
        .collect()
}

fn start_group(spec: &Spec, sample: &Sample) -> Mats {
    let s = &sample.s;
    let m = spec.m();
    let mut mats = spec.base.clone();
    if sample.mean.len() == spec.p() {
        mats.nu = sample.mean.clone();
    }
    // Loadings for a construct of variance 1.
    let mut raw = vec![vec![]; m];
    for (k, block) in spec.blocks.iter().enumerate() {
        let b = block.len();
        let mut l = vec![0.0; b];
        for (x, &i) in block.iter().enumerate() {
            let sii = s[(i, i)].max(1e-12);
            let mut acc = 0.0;
            let mut count = 0;
            for (y, &j) in block.iter().enumerate() {
                for (z, &kk) in block.iter().enumerate() {
                    if y == x || z == x || z <= y {
                        continue;
                    }
                    let sjk = s[(j, kk)];
                    if sjk.abs() > 1e-12 {
                        acc += (s[(i, j)] * s[(i, kk)] / sjk).abs();
                        count += 1;
                    }
                }
            }
            let l2 = if count > 0 {
                acc / count as f64
            } else if b == 2 {
                s[(block[0], block[1])].abs()
            } else {
                sii
            };
            let l2 = l2.clamp(0.05 * sii, 0.95 * sii);
            let sign = if x == 0 || s[(i, block[0])] >= 0.0 {
                1.0
            } else {
                -1.0
            };
            l[x] = sign * l2.sqrt();
        }
        if b == 1 {
            l[0] = s[(block[0], block[0])].max(1e-12).sqrt();
        }
        raw[k] = l;
    }
    // The constructs' correlations from the between-block covariances.
    let mut corr = Mat::identity(m);
    for k in 0..m {
        for c in 0..k {
            let mut acc = 0.0;
            let mut count = 0;
            for (x, &i) in spec.blocks[k].iter().enumerate() {
                for (y, &j) in spec.blocks[c].iter().enumerate() {
                    if i == j {
                        continue;
                    }
                    acc += s[(i, j)] / (raw[k][x] * raw[c][y]);
                    count += 1;
                }
            }
            let r = if count > 0 { acc / count as f64 } else { 0.0 };
            let r = r.clamp(-0.9, 0.9);
            corr[(k, c)] = r;
            corr[(c, k)] = r;
        }
    }
    // Second-order constructs: each dimension's standardized loading from
    // the dimensions' correlations (as triads do for indicators), the
    // construct's correlations with the others through them.
    let mut hoc_lambda: Vec<Vec<f64>> = vec![Vec::new(); m];
    for h in 0..m {
        let ds = &spec.dims[h];
        if ds.is_empty() {
            continue;
        }
        let lam: Vec<f64> = ds
            .iter()
            .map(|&d| {
                let others: Vec<f64> = ds
                    .iter()
                    .filter(|&&e| e != d)
                    .map(|&e| corr[(d, e)].abs())
                    .collect();
                let mean = others.iter().sum::<f64>() / others.len().max(1) as f64;
                mean.sqrt().clamp(0.3, 0.95)
            })
            .collect();
        for c in 0..m {
            if c == h {
                continue;
            }
            let r = match ds.iter().position(|&d| d == c) {
                Some(x) => lam[x],
                None => {
                    let v: f64 = ds
                        .iter()
                        .zip(&lam)
                        .map(|(&d, l)| corr[(d, c)] / l)
                        .sum::<f64>()
                        / ds.len() as f64;
                    v.clamp(-0.9, 0.9)
                }
            };
            corr[(h, c)] = r;
            corr[(c, h)] = r;
        }
        hoc_lambda[h] = lam;
    }
    if corr.cholesky().is_none() {
        corr = Mat::identity(m);
    }
    // Each construct's scale: the marker's loading, or 1 with unit
    // variance; a second-order construct's: its marker dimension's
    // share.
    let mut scale: Vec<f64> = (0..m)
        .map(|k| {
            let marker = spec.blocks[k].first().copied();
            match marker {
                Some(i) if spec.base.lam[(i, k)] == 1.0 => raw[k][0],
                _ => 1.0,
            }
        })
        .collect();
    for h in 0..m {
        if let (Some(&d0), Some(&l0)) = (spec.dims[h].first(), hoc_lambda[h].first())
            && spec.base.beta[(d0, h)] == 1.0
        {
            scale[h] = l0 * scale[d0];
        }
    }
    for (k, block) in spec.blocks.iter().enumerate() {
        for (x, &i) in block.iter().enumerate() {
            if spec.is_free(0, Kind::Load(i, k)) {
                mats.lam[(i, k)] = raw[k][x] / scale[k];
            }
        }
    }
    // Covariances of the constructs on their scales.
    let cov = Mat::from_fn(m, m, |k, c| corr[(k, c)] * scale[k] * scale[c]);
    // Paths by regression of each endogenous construct on its predictors.
    for t in 0..m {
        let preds: Vec<usize> = (0..m)
            .filter(|&f| spec.is_free(0, Kind::Beta(t, f)) || spec.base.beta[(t, f)] != 0.0)
            .collect();
        if preds.is_empty() {
            continue;
        }
        let cpp = cov.select(&preds, &preds);
        let cpt = Mat::from_fn(preds.len(), 1, |r, _| cov[(preds[r], t)]);
        let b = cpp.solve(&cpt);
        let mut explained = 0.0;
        for (r, &f) in preds.iter().enumerate() {
            let beta = b.as_ref().map_or(0.0, |b| b[(r, 0)]);
            if spec.is_free(0, Kind::Beta(t, f)) {
                mats.beta[(t, f)] = beta;
            }
            explained += beta * cpt[(r, 0)];
        }
        let resid = (cov[(t, t)] - explained).max(0.1 * cov[(t, t)]);
        mats.psi[(t, t)] = resid;
    }
    for k in 0..m {
        if !spec.endo[k] && spec.is_free(0, Kind::psi(k, k)) {
            mats.psi[(k, k)] = cov[(k, k)];
        }
        for c in 0..k {
            if spec.is_free(0, Kind::psi(k, c)) {
                let v = if spec.endo[k] || spec.endo[c] {
                    0.0
                } else {
                    cov[(k, c)]
                };
                mats.set(Kind::psi(k, c), v);
            }
        }
    }
    // Error variances: what the construct leaves.
    for i in 0..spec.p() {
        if spec.single.contains(&i) {
            continue;
        }
        let mut common = 0.0;
        for k in 0..m {
            let l = mats.lam[(i, k)];
            common += l * l * cov[(k, k)];
        }
        let sii = s[(i, i)];
        mats.theta[(i, i)] = (sii - common).max(0.1 * sii);
    }
    mats
}
