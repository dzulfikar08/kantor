//! Distribution functions for p values and intervals, written from the
//! published methods (no dependency): erfc by W. J. Cody's rational
//! approximations (1969), the normal quantile by P. J. Acklam's algorithm
//! polished with a Halley step (both shared with `kantor_pls`), Student's
//! t and F through the regularized incomplete beta function (continued
//! fraction, modified Lentz), chi-square through the regularized incomplete
//! gamma function (series and continued fraction), the studentized range
//! (Tukey) by double Gauss–Legendre quadrature of its integral
//! representation (as Copenhaver & Holland, 1988), the Kolmogorov limiting
//! distribution, and the Lilliefors approximation of Dallal & Wilkinson
//! (1986). Quantiles are found by bracketing and the Illinois method.

use std::f64::consts::{FRAC_1_SQRT_2, PI};

/// erfc(x) for x ≥ 0 by Cody's rational approximations.
fn erfc_pos(x: f64) -> f64 {
    if x < 0.5 {
        return 1.0 - erf_small(x);
    }
    if x < 4.0 {
        const P: [f64; 9] = [
            5.641_884_969_886_701e-1,
            8.883_149_794_388_376,
            6.611_919_063_714_163e1,
            2.986_351_381_974_001e2,
            8.819_522_212_417_69e2,
            1.712_047_612_634_070_7e3,
            2.051_078_377_826_071_6e3,
            1.230_339_354_797_997_2e3,
            2.153_115_354_744_038_3e-8,
        ];
        const Q: [f64; 8] = [
            1.574_492_611_070_983_5e1,
            1.176_939_508_913_125e2,
            5.371_811_018_620_099e2,
            1.621_389_574_566_690_3e3,
            3.290_799_235_733_459_7e3,
            4.362_619_090_143_247e3,
            3.439_367_674_143_721_6e3,
            1.230_339_354_803_749_5e3,
        ];
        let mut num = P[8] * x;
        let mut den = x;
        for i in 0..7 {
            num = (num + P[i]) * x;
            den = (den + Q[i]) * x;
        }
        let r = (num + P[7]) / (den + Q[7]);
        return (-x * x).exp() * r;
    }
    const P: [f64; 6] = [
        3.053_266_349_612_323_4e-1,
        3.603_448_999_498_044_4e-1,
        1.257_817_261_112_292_6e-1,
        1.608_378_514_874_227_5e-2,
        6.587_491_615_298_378e-4,
        1.631_538_713_730_096_6e-2,
    ];
    const Q: [f64; 5] = [
        2.568_520_192_289_822,
        1.872_952_849_923_460_4,
        5.279_051_029_514_284e-1,
        6.051_834_131_244_132e-2,
        2.335_204_976_268_691_8e-3,
    ];
    let z = 1.0 / (x * x);
    let mut num = P[5] * z;
    let mut den = z;
    for i in 0..4 {
        num = (num + P[i]) * z;
        den = (den + Q[i]) * z;
    }
    let r = z * (num + P[4]) / (den + Q[4]);
    let r = (1.0 / PI.sqrt() - r) / x;
    (-x * x).exp() * r
}

/// erf(x) for |x| < 0.5.
fn erf_small(x: f64) -> f64 {
    const A: [f64; 5] = [
        3.161_123_743_870_565_6,
        1.138_641_541_510_501_6e2,
        3.774_852_376_853_02e2,
        3.209_377_589_138_469_5e3,
        1.857_777_061_846_031_5e-1,
    ];
    const B: [f64; 4] = [
        2.360_129_095_234_412e1,
        2.440_246_379_344_441_7e2,
        1.282_616_526_077_372_3e3,
        2.844_236_833_439_171e3,
    ];
    let z = x * x;
    let mut num = A[4] * z;
    let mut den = z;
    for i in 0..3 {
        num = (num + A[i]) * z;
        den = (den + B[i]) * z;
    }
    x * (num + A[3]) / (den + B[3])
}

fn erfc(x: f64) -> f64 {
    if x >= 0.0 {
        erfc_pos(x)
    } else {
        2.0 - erfc_pos(-x)
    }
}

/// Φ(x), the standard normal distribution function.
pub fn normal_cdf(x: f64) -> f64 {
    0.5 * erfc(-x * FRAC_1_SQRT_2)
}

/// Φ⁻¹(p); ±∞ at 0 and 1, NaN outside.
pub fn normal_quantile(p: f64) -> f64 {
    if !(0.0..=1.0).contains(&p) || p.is_nan() {
        return f64::NAN;
    }
    if p == 0.0 {
        return f64::NEG_INFINITY;
    }
    if p == 1.0 {
        return f64::INFINITY;
    }
    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838,
        -2.549_732_539_343_734,
        4.374_664_141_464_968,
        2.938_163_982_698_783,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996,
        3.754_408_661_907_416,
    ];
    let lo = 0.024_25;
    let x = if p < lo {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= 1.0 - lo {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };
    // One Halley step brings it to full double precision.
    let e = normal_cdf(x) - p;
    let u = e * (2.0 * PI).sqrt() * (x * x / 2.0).exp();
    x - u / (1.0 + x * u / 2.0)
}

/// ln Γ(x) for x > 0 (Lanczos, g = 7, n = 9).
pub(crate) fn ln_gamma(x: f64) -> f64 {
    const G: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        return (PI / (PI * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut a = G[0];
    let t = x + 7.5;
    for (i, g) in G.iter().enumerate().skip(1) {
        a += g / (x + i as f64);
    }
    0.5 * (2.0 * PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
}

/// The continued fraction of the incomplete beta function (modified Lentz).
fn beta_cf(a: f64, b: f64, x: f64) -> f64 {
    const TINY: f64 = 1e-300;
    let mut c = 1.0;
    let mut d = 1.0 - (a + b) * x / (a + 1.0);
    if d.abs() < TINY {
        d = TINY;
    }
    d = 1.0 / d;
    let mut h = d;
    for m in 1..=500 {
        let m = f64::from(m);
        let m2 = 2.0 * m;
        let aa = m * (b - m) * x / ((a + m2 - 1.0) * (a + m2));
        d = 1.0 + aa * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        h *= d * c;
        let aa = -(a + m) * (a + b + m) * x / ((a + m2) * (a + m2 + 1.0));
        d = 1.0 + aa * d;
        if d.abs() < TINY {
            d = TINY;
        }
        c = 1.0 + aa / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-15 {
            break;
        }
    }
    h
}

/// The regularized incomplete beta function I_x(a, b).
pub(crate) fn beta_inc(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let ln_front = ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln();
    if x < (a + 1.0) / (a + b + 2.0) {
        ln_front.exp() * beta_cf(a, b, x) / a
    } else {
        1.0 - ln_front.exp() * beta_cf(b, a, 1.0 - x) / b
    }
}

/// 1 − Φ(x), accurate in the far upper tail.
pub fn normal_upper(x: f64) -> f64 {
    0.5 * erfc(x * FRAC_1_SQRT_2)
}

/// Two-sided normal p value of `z`.
pub fn normal_two_tailed(z: f64) -> f64 {
    if z.is_nan() {
        return f64::NAN;
    }
    (2.0 * normal_upper(z.abs())).min(1.0)
}

/// The normal density.
fn normal_pdf(x: f64) -> f64 {
    (-0.5 * x * x).exp() / (2.0 * PI).sqrt()
}

/// Student's t distribution function P(T ≤ t).
pub fn t_cdf(t: f64, df: f64) -> f64 {
    if t.is_nan() || df.is_nan() || df <= 0.0 {
        return f64::NAN;
    }
    if t.is_infinite() {
        return if t > 0.0 { 1.0 } else { 0.0 };
    }
    let tail = 0.5 * beta_inc(df / 2.0, 0.5, df / (df + t * t));
    if t > 0.0 { 1.0 - tail } else { tail }
}

/// Two-tailed p value of `t` with `df` degrees of freedom:
/// P(|T| ≥ |t|) = I_{df/(df+t²)}(df/2, 1/2).
pub fn t_two_tailed(t: f64, df: f64) -> f64 {
    if t.is_nan() || df.is_nan() || df <= 0.0 {
        return f64::NAN;
    }
    if t.is_infinite() {
        return 0.0;
    }
    beta_inc(df / 2.0, 0.5, df / (df + t * t)).clamp(0.0, 1.0)
}

/// The t quantile: P(T ≤ x) = p.
pub fn t_quantile(p: f64, df: f64) -> f64 {
    if !(p > 0.0 && p < 1.0) || df.is_nan() || df <= 0.0 {
        return f64::NAN;
    }
    if p == 0.5 {
        return 0.0;
    }
    if p < 0.5 {
        return -t_quantile(1.0 - p, df);
    }
    // P(T > x) = (1 - p), solved on the upper tail for accuracy.
    let q = 1.0 - p;
    let upper = |x: f64| 0.5 * beta_inc(df / 2.0, 0.5, df / (df + x * x));
    invert_decreasing(upper, q, 0.0, normal_quantile(p).max(1.0) * 2.0)
}

/// P(F ≥ f) for the F distribution with `d1`, `d2` degrees of freedom.
pub fn f_upper(f: f64, d1: f64, d2: f64) -> f64 {
    if f.is_nan() || d1.is_nan() || d2.is_nan() || d1 <= 0.0 || d2 <= 0.0 {
        return f64::NAN;
    }
    if f <= 0.0 {
        return 1.0;
    }
    if f.is_infinite() {
        return 0.0;
    }
    beta_inc(d2 / 2.0, d1 / 2.0, d2 / (d2 + d1 * f)).clamp(0.0, 1.0)
}

/// The regularized lower incomplete gamma function P(a, x).
fn gamma_p(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x < a + 1.0 {
        gamma_series(a, x)
    } else {
        1.0 - gamma_cf(a, x)
    }
}

/// The regularized upper incomplete gamma function Q(a, x) = 1 − P(a, x).
fn gamma_q(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 1.0;
    }
    if x < a + 1.0 {
        1.0 - gamma_series(a, x)
    } else {
        gamma_cf(a, x)
    }
}

/// P(a, x) by its series (x < a + 1).
fn gamma_series(a: f64, x: f64) -> f64 {
    let mut ap = a;
    let mut del = 1.0 / a;
    let mut sum = del;
    for _ in 0..10_000 {
        ap += 1.0;
        del *= x / ap;
        sum += del;
        if del.abs() < sum.abs() * 1e-16 {
            break;
        }
    }
    (sum.ln() - x + a * x.ln() - ln_gamma(a)).exp()
}

/// Q(a, x) by its continued fraction (x ≥ a + 1; modified Lentz).
fn gamma_cf(a: f64, x: f64) -> f64 {
    const TINY: f64 = 1e-300;
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / TINY;
    let mut d = 1.0 / b;
    let mut h = d;
    for i in 1..10_000 {
        let an = -f64::from(i) * (f64::from(i) - a);
        b += 2.0;
        d = an * d + b;
        if d.abs() < TINY {
            d = TINY;
        }
        c = b + an / c;
        if c.abs() < TINY {
            c = TINY;
        }
        d = 1.0 / d;
        let del = d * c;
        h *= del;
        if (del - 1.0).abs() < 1e-16 {
            break;
        }
    }
    (-x + a * x.ln() - ln_gamma(a)).exp() * h
}

/// P(χ² ≥ x) with `df` degrees of freedom.
pub fn chi2_upper(x: f64, df: f64) -> f64 {
    if x.is_nan() || df.is_nan() || df <= 0.0 {
        return f64::NAN;
    }
    if x <= 0.0 {
        return 1.0;
    }
    gamma_q(df / 2.0, x / 2.0).clamp(0.0, 1.0)
}

/// P(χ² ≤ x) with `df` degrees of freedom.
pub fn chi2_cdf(x: f64, df: f64) -> f64 {
    if x.is_nan() || df.is_nan() || df <= 0.0 {
        return f64::NAN;
    }
    gamma_p(df / 2.0, x / 2.0).clamp(0.0, 1.0)
}

/// Solve `f(x) = target` for a decreasing `f` on x ≥ `lo`, starting with
/// the bracket [lo, hi] (hi is doubled until it brackets): the Illinois
/// variant of regula falsi, finished to double precision.
fn invert_decreasing(f: impl Fn(f64) -> f64, target: f64, lo: f64, hi: f64) -> f64 {
    let g = |x: f64| f(x) - target;
    let (mut a, mut b) = (lo, hi.max(lo + 1.0));
    let mut fa = g(a);
    let mut fb = g(b);
    let mut grow = 0;
    while fb > 0.0 && grow < 200 {
        a = b;
        fa = fb;
        b *= 2.0;
        fb = g(b);
        grow += 1;
    }
    if fa < 0.0 {
        return lo;
    }
    let mut side = 0i8;
    for _ in 0..200 {
        if (b - a).abs() <= 1e-15 * b.abs().max(1e-300) {
            break;
        }
        let c = if (fa - fb).abs() > 0.0 {
            (a * fb - b * fa) / (fb - fa)
        } else {
            0.5 * (a + b)
        };
        let c = if c > a.min(b) && c < a.max(b) {
            c
        } else {
            0.5 * (a + b)
        };
        let fc = g(c);
        if fc == 0.0 {
            return c;
        }
        if (fc > 0.0) == (fa > 0.0) {
            a = c;
            fa = fc;
            if side == -1 {
                fb /= 2.0;
            }
            side = -1;
        } else {
            b = c;
            fb = fc;
            if side == 1 {
                fa /= 2.0;
            }
            side = 1;
        }
    }
    0.5 * (a + b)
}

/// 16-point Gauss–Legendre nodes (positive half) and weights on [−1, 1].
const GL_X: [f64; 8] = [
    0.095_012_509_837_637_44,
    0.281_603_550_779_258_9,
    0.458_016_777_657_227_4,
    0.617_876_244_402_643_8,
    0.755_404_408_355_003,
    0.865_631_202_387_831_8,
    0.944_575_023_073_232_6,
    0.989_400_934_991_649_9,
];
const GL_W: [f64; 8] = [
    0.189_450_610_455_068_5,
    0.182_603_415_044_923_6,
    0.169_156_519_395_002_5,
    0.149_595_988_816_576_7,
    0.124_628_971_255_533_9,
    0.095_158_511_682_492_78,
    0.062_253_523_938_647_89,
    0.027_152_459_411_754_09,
];

/// ∫ f over [a, b] split into `parts` pieces, 16-point Gauss–Legendre each.
pub(crate) fn integrate(f: &mut impl FnMut(f64) -> f64, a: f64, b: f64, parts: usize) -> f64 {
    let h = (b - a) / parts as f64;
    let mut total = 0.0;
    for i in 0..parts {
        let lo = a + h * i as f64;
        let mid = lo + h / 2.0;
        let half = h / 2.0;
        let mut s = 0.0;
        for j in 0..8 {
            s += GL_W[j] * (f(mid - half * GL_X[j]) + f(mid + half * GL_X[j]));
        }
        total += s * half;
    }
    total
}

/// P(range of `k` independent standard normals ≤ w)
/// = k ∫ φ(z) [Φ(z) − Φ(z − w)]^(k−1) dz.
fn normal_range_cdf(w: f64, k: f64) -> f64 {
    if w <= 0.0 {
        return 0.0;
    }
    if w > 40.0 {
        return 1.0;
    }
    // φ(z) is below 1e-17 outside ±8.8; the integrand also needs z − w > −8.8
    // to matter, so z runs over [-8.8, 8.8].
    let mut f = |z: f64| {
        let d = normal_cdf(z) - normal_cdf(z - w);
        if d <= 0.0 {
            0.0
        } else {
            normal_pdf(z) * d.powf(k - 1.0)
        }
    };
    (k * integrate(&mut f, -8.8, 8.8, 24)).clamp(0.0, 1.0)
}

/// P(Q ≤ q) for the studentized range of `k` means with `df` error degrees
/// of freedom: ∫ f_s(s) P_range(q s; k) ds, where s = √(χ²_df / df).
pub fn ptukey(q: f64, k: f64, df: f64) -> f64 {
    if q.is_nan() || k < 2.0 || df.is_nan() || df < 1.0 {
        return f64::NAN;
    }
    if q <= 0.0 {
        return 0.0;
    }
    if df > 50_000.0 {
        return normal_range_cdf(q, k);
    }
    // s's density: 2 (df/2)^(df/2) / Γ(df/2) s^(df−1) exp(−df s²/2); its
    // range from the Wilson–Hilferty approximation 8.5 SDs out.
    let ln_c = std::f64::consts::LN_2 + (df / 2.0) * (df / 2.0).ln() - ln_gamma(df / 2.0);
    let v = 2.0 / (9.0 * df);
    let wh = |z: f64| {
        let c = 1.0 - v + z * v.sqrt();
        if c <= 0.0 { 0.0 } else { c.powf(1.5) }
    };
    let lo = wh(-8.5);
    let hi = wh(8.5) * 1.05 + 0.05;
    let mut f = |s: f64| {
        if s <= 0.0 {
            return 0.0;
        }
        let ln_d = ln_c + (df - 1.0) * s.ln() - df * s * s / 2.0;
        if ln_d < -42.0 {
            return 0.0;
        }
        ln_d.exp() * normal_range_cdf(q * s, k)
    };
    integrate(&mut f, lo, hi, 24).clamp(0.0, 1.0)
}

/// The studentized range quantile: P(Q ≤ x) = p.
pub fn qtukey(p: f64, k: f64, df: f64) -> f64 {
    if !(p > 0.0 && p < 1.0) || k < 2.0 || df < 1.0 {
        return f64::NAN;
    }
    invert_decreasing(|x| 1.0 - ptukey(x, k, df), 1.0 - p, 0.0, 4.0)
}

/// P(K > z) for the Kolmogorov distribution (the limit of √n·D):
/// 2 Σ (−1)^(k−1) exp(−2k²z²), or for small z through the theta-function
/// form 1 − √(2π)/z Σ exp(−(2k−1)²π²/(8z²)).
pub fn kolmogorov_upper(z: f64) -> f64 {
    if z.is_nan() {
        return f64::NAN;
    }
    if z <= 0.0 {
        return 1.0;
    }
    if z < 1.0 {
        let mut s = 0.0;
        for k in 1..=8 {
            let m = f64::from(2 * k - 1);
            s += (-m * m * PI * PI / (8.0 * z * z)).exp();
        }
        (1.0 - (2.0 * PI).sqrt() / z * s).clamp(0.0, 1.0)
    } else {
        let mut s = 0.0;
        for k in 1..=20 {
            let kf = f64::from(k);
            let term = (-2.0 * kf * kf * z * z).exp();
            s += if k % 2 == 1 { term } else { -term };
        }
        (2.0 * s).clamp(0.0, 1.0)
    }
}

/// The Lilliefors p value of the K-S statistic `d` (mean and SD estimated)
/// from `n` cases by Dallal & Wilkinson's (1986) approximation, as
/// nortest::lillie.test (n over 100 scaled as there). Reliable below 0.1.
pub fn lilliefors_dallal_wilkinson(d: f64, n: usize) -> f64 {
    let (kd, nd) = if n <= 100 {
        (d, n as f64)
    } else {
        (d * (n as f64 / 100.0).powf(0.49), 100.0)
    };
    let p = (-7.01256 * kd * kd * (nd + 2.78019) + 2.99587 * kd * (nd + 2.78019).sqrt() - 0.122119
        + 0.974598 / nd.sqrt()
        + 1.67997 / nd)
        .exp();
    p.clamp(0.0, 1.0)
}

/// ln C(n, k).
pub(crate) fn ln_choose(n: f64, k: f64) -> f64 {
    ln_gamma(n + 1.0) - ln_gamma(k + 1.0) - ln_gamma(n - k + 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * b.abs().max(1e-300) || (a - b).abs() < 1e-300
    }

    #[test]
    fn known_values() {
        assert!((normal_cdf(1.959_963_984_540_054) - 0.975).abs() < 1e-14);
        assert!((normal_cdf(-1.0) - 0.158_655_253_931_457_05).abs() < 1e-15);
        for p in [1e-10, 0.001, 0.025, 0.3, 0.5, 0.9, 0.999] {
            assert!((normal_cdf(normal_quantile(p)) - p).abs() < 1e-14 * p.max(1e-3));
        }
        // R: pt(2, 10) etc.
        assert!((t_two_tailed(2.0, 10.0) - 0.073_388_034_770_740_7).abs() < 1e-12);
        assert!(close(t_quantile(0.975, 10.0), 2.228_138_851_986_274, 1e-12));
        assert!(close(t_quantile(0.975, 1.0), 12.706_204_736_174_7, 1e-11));
        assert!(close(
            t_quantile(0.975, 198.0),
            1.972_017_477_836_313,
            1e-12
        ));
        // R: pf(3.5, 2, 27, lower.tail = FALSE)
        assert!(close(
            f_upper(3.5, 2.0, 27.0),
            0.044_508_753_946_400_27,
            1e-10
        ));
        // R: pchisq(3.84, 1, lower.tail = FALSE), pchisq(30, 10, lower.tail = FALSE)
        assert!(close(
            chi2_upper(3.84, 1.0),
            0.050_043_521_248_705_19,
            1e-10
        ));
        assert!(close(
            chi2_upper(30.0, 10.0),
            0.000_856_641_210_775_300_5,
            1e-9
        ));
        assert!(close(chi2_cdf(2.0, 3.0), 0.427_593_295_529_120_2, 1e-10));
    }

    #[test]
    fn studentized_range() {
        // R: ptukey(3.5, 3, 20), qtukey(0.95, k, df) (R's qtukey stops at 1e-4)
        assert!((ptukey(3.5, 3.0, 20.0) - 0.944_108_150_917_940_7).abs() < 1e-7);
        assert!((qtukey(0.95, 3.0, 20.0) - 3.577_935).abs() < 2e-5);
        assert!((qtukey(0.95, 4.0, 1000.0) - 3.639_275_240_520_281).abs() < 2e-5);
        assert!((qtukey(0.95, 2.0, 5.0) - 3.635_351).abs() < 2e-5);
    }

    #[test]
    fn kolmogorov() {
        // The limiting series summed to 100 terms in R.
        assert!((kolmogorov_upper(1.0) - 0.269_999_671_677_354_6).abs() < 1e-12);
        assert!((kolmogorov_upper(0.5) - 0.963_945_243_664_875_1).abs() < 1e-12);
        assert!(kolmogorov_upper(0.1) > 0.999_999);
    }
}
