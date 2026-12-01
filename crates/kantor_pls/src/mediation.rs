//! What the results say about mediation, moderation and higher-order
//! constructs, read from the estimates (and the bootstrap).

use crate::bootstrap::{BootstrapResults, Estimate, LEVELS};
use crate::core;
use crate::linalg::Mat;
use crate::model::Measurement;
use crate::plan::{Derive, Plan};
use crate::results::{
    ConditionalIndirect, HigherOrderResult, HocDimension, InteractionResult, Mediation,
    MediationKind, ModeratedMediation, Results, SimpleSlope,
};
use crate::spec::Spec;

/// Significant when the percentile interval excludes zero (Hair et al.
/// 2022 judge indirect effects this way; the same rule for the direct one
/// keeps the two comparable).
fn significant(e: &Estimate) -> bool {
    match e.ci {
        [Some(lo), Some(hi)] => lo > 0.0 || hi < 0.0,
        _ => false,
    }
}

/// The type of each specific indirect effect (empty without a bootstrap).
pub(crate) fn mediation(r: &Results) -> Vec<Mediation> {
    let Some(b) = &r.bootstrap else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (k, se) in r.effects.specific_indirect.iter().enumerate() {
        let (Some(first), Some(last)) = (se.path.first(), se.path.last()) else {
            continue;
        };
        let Some(ind) = b
            .specific_indirect
            .iter()
            .find(|e| e.path.as_ref() == Some(&se.path))
            .or_else(|| b.specific_indirect.get(k))
        else {
            continue;
        };
        let direct = r.path(first, last).and_then(|_| {
            b.paths
                .iter()
                .find(|e| e.from.as_deref() == Some(first) && e.to.as_deref() == Some(last))
                .cloned()
        });
        let total = r
            .effects
            .total
            .iter()
            .find(|e| &e.from == first && &e.to == last)
            .and_then(|e| e.effect);
        let ind_sig = significant(ind);
        let dir_sig = direct.as_ref().is_some_and(significant);
        let kind = match (ind_sig, dir_sig) {
            (true, true) => {
                let a = ind.original.unwrap_or(0.0);
                let c = direct.as_ref().and_then(|d| d.original).unwrap_or(0.0);
                if a * c >= 0.0 {
                    MediationKind::ComplementaryPartial
                } else {
                    MediationKind::CompetitivePartial
                }
            }
            (true, false) => MediationKind::Full,
            (false, true) => MediationKind::DirectOnly,
            (false, false) => MediationKind::NoEffect,
        };
        let vaf = match (ind.original, total) {
            (Some(i), Some(t)) if t.abs() > 1e-12 => Some(i / t),
            _ => None,
        };
        out.push(Mediation {
            path: se.path.clone(),
            indirect: ind.clone(),
            direct,
            total,
            vaf,
            kind,
        });
    }
    out
}

/// Each interaction term's moderated paths with simple slopes.
pub(crate) fn interactions(plan: &Plan, r: &Results) -> Vec<InteractionResult> {
    let mut out = Vec::new();
    for it in &plan.interactions {
        for t in &it.targets {
            let get = |f: &str| r.path(f, t).and_then(|p| p.coefficient);
            let bxm = get(&it.name);
            let bx = get(&it.x);
            let quadratic = it.x == it.m;
            let bm = if quadratic { None } else { get(&it.m) };
            let slopes = [-1.0, 0.0, 1.0]
                .into_iter()
                .map(|lv: f64| {
                    if quadratic {
                        // The tangent of y = b_x x + b_xx x² at x = lv.
                        SimpleSlope {
                            moderator: lv,
                            slope: bx.zip(bxm).map(|(a, b)| a + 2.0 * b * lv),
                            intercept: bxm.map(|b| -b * lv * lv),
                        }
                    } else {
                        SimpleSlope {
                            moderator: lv,
                            slope: bx.zip(bxm).map(|(a, b)| a + b * lv),
                            intercept: Some(bm.unwrap_or(0.0) * lv),
                        }
                    }
                })
                .collect();
            out.push(InteractionResult {
                name: it.name.clone(),
                predictor: it.x.clone(),
                moderator: it.m.clone(),
                method: it.method,
                quadratic,
                to: t.clone(),
                coefficient: bxm,
                f2: r.path(&it.name, t).and_then(|p| p.f2),
                predictor_effect: bx,
                moderator_effect: bm,
                slopes,
            });
        }
    }
    out
}

/// Moderated mediation from the estimates (`beta` with the interaction
/// terms' paths rescaled) and the bootstrap.
pub(crate) fn moderated_mediation(
    spec: &Spec,
    beta: &Mat,
    boot: Option<&BootstrapResults>,
) -> Vec<ModeratedMediation> {
    let names = |j: usize| spec.names[j].clone();
    spec.modmed
        .iter()
        .map(|mm| {
            let path: Vec<String> = spec.chains[mm.chain].iter().map(|&j| names(j)).collect();
            let moderator = names(mm.moderator);
            let find = |level: Option<f64>| {
                boot.and_then(|b| {
                    b.moderated_mediation
                        .iter()
                        .find(|e| {
                            e.path.as_ref() == Some(&path)
                                && e.construct.as_deref() == Some(moderator.as_str())
                                && e.level == level
                        })
                        .cloned()
                })
            };
            let index = mm
                .has_index()
                .then(|| core::modmed_index(spec, beta, mm))
                .filter(|x| x.is_finite());
            ModeratedMediation {
                index_estimate: index.and(find(None)),
                index,
                conditional: LEVELS
                    .iter()
                    .map(|&lv| {
                        let e = core::conditional_indirect(spec, beta, mm, lv);
                        ConditionalIndirect {
                            level: lv,
                            effect: e.is_finite().then_some(e),
                            estimate: find(Some(lv)),
                        }
                    })
                    .collect(),
                interactions: mm.edges.iter().map(|&(_, t, _)| names(t)).collect(),
                path,
                moderator,
            }
        })
        .collect()
}

/// How each higher-order construct's dimensions relate to it.
pub(crate) fn higher_order(plan: &Plan, r: &Results) -> Vec<HigherOrderResult> {
    let boot = r.bootstrap.as_ref();
    let pair = |list: &[Estimate], f: &str, t: &str| {
        list.iter()
            .find(|e| e.from.as_deref() == Some(f) && e.to.as_deref() == Some(t))
            .cloned()
    };
    plan.hocs
        .iter()
        .map(|h| {
            let reflective = h.measurement == Measurement::Reflective;
            let dimensions = h
                .dimensions
                .iter()
                .map(|d| {
                    if h.method.two_stage() {
                        let col = plan
                            .derived
                            .iter()
                            .find(|(_, how)| matches!(how, Derive::Score(s) if s == d))
                            .map_or(d.as_str(), |(c, _)| c.as_str());
                        let o = r
                            .outer
                            .iter()
                            .find(|o| o.construct == h.name && o.indicator == col);
                        let estimate = boot.and_then(|b| {
                            let list = if reflective { &b.loadings } else { &b.weights };
                            list.iter()
                                .find(|e| {
                                    e.construct.as_deref() == Some(h.name.as_str())
                                        && e.indicator.as_deref() == Some(col)
                                })
                                .cloned()
                        });
                        HocDimension {
                            name: d.clone(),
                            loading: o.and_then(|o| o.loading),
                            weight: o.and_then(|o| o.weight),
                            vif: o.and_then(|o| o.vif),
                            estimate,
                        }
                    } else if reflective {
                        let p = r.path(&h.name, d);
                        HocDimension {
                            name: d.clone(),
                            loading: p.and_then(|p| p.coefficient),
                            weight: None,
                            vif: None,
                            estimate: boot.and_then(|b| pair(&b.paths, &h.name, d)),
                        }
                    } else {
                        let p = r.path(d, &h.name);
                        HocDimension {
                            name: d.clone(),
                            loading: r.correlations.get(d, &h.name),
                            weight: p.and_then(|p| p.coefficient),
                            vif: p.and_then(|p| p.vif),
                            estimate: boot.and_then(|b| pair(&b.paths, d, &h.name)),
                        }
                    }
                })
                .collect();
            HigherOrderResult {
                name: h.name.clone(),
                method: h.method,
                measurement: h.measurement,
                dimensions,
            }
        })
        .collect()
}
