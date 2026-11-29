//! Thinning and size caps (ADR 0010 §2).
//!
//! Named and imported versions are kept until the user deletes them. The
//! automatic ones are thinned: every one from the last 24 hours, the newest
//! of each day for 30 days, the newest of each week after that. Then, if a
//! document's history is over [`Policy::per_document`], or all histories are
//! over [`Policy::total`], the oldest automatic versions go first. A
//! document's newest version is always kept.

use std::collections::HashSet;

use anyhow::Result;

use crate::store::{Kind, Store, Version};

const DAY: u64 = 86_400;

/// Size caps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    pub per_document: u64,
    pub total: u64,
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            per_document: 500 * 1024 * 1024,
            total: 5 * 1024 * 1024 * 1024,
        }
    }
}

/// The automatic versions thinning drops at `now` (IDs).
pub fn thin(versions: &[Version], now: u64) -> Vec<String> {
    let newest = versions.iter().max_by_key(|v| v.time).map(|v| v.id.clone());
    let mut auto: Vec<&Version> = versions.iter().filter(|v| v.kind == Kind::Auto).collect();
    // Newest first, so the first one seen in each bucket is kept.
    auto.sort_by_key(|v| std::cmp::Reverse(v.time));
    let mut buckets = HashSet::new();
    let mut drop = Vec::new();
    for v in auto {
        let age = now.saturating_sub(v.time);
        if age < DAY {
            continue;
        }
        let bucket = if age < 30 * DAY {
            ('d', v.time / DAY)
        } else {
            // Weeks counted from a Monday (1970-01-05).
            ('w', (v.time + 3 * DAY) / (7 * DAY))
        };
        // The newest version fills its bucket but is never dropped.
        if !buckets.insert(bucket) && Some(&v.id) != newest.as_ref() {
            drop.push(v.id.clone());
        }
    }
    drop
}

/// What [`enforce`] removed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    pub thinned: usize,
    pub over_cap: usize,
    pub freed: u64,
}

/// Thin `lineage`'s history and keep it under the per-document cap.
pub fn enforce_document(store: &Store, lineage: &str, policy: &Policy, now: u64) -> Result<Report> {
    let mut report = Report::default();
    let Some(m) = store.manifest(lineage)? else {
        return Ok(report);
    };
    let thinned = thin(&m.versions, now);
    report.thinned = thinned.len();
    store.delete(lineage, &thinned)?;
    let Some(m) = store.manifest(lineage)? else {
        return Ok(report);
    };
    let mut versions = m.versions.clone();
    let newest = m.newest().map(|v| v.id.clone());
    let mut dropped = Vec::new();
    while store.size_of(lineage, &versions) > policy.per_document {
        let Some(i) = oldest_auto(&versions, newest.as_deref()) else {
            break;
        };
        dropped.push(versions.remove(i).id);
    }
    report.over_cap = dropped.len();
    store.delete(lineage, &dropped)?;
    Ok(report)
}

/// Keep all histories under the total cap (oldest automatic versions of
/// any document first), then collect garbage.
pub fn enforce_total(store: &Store, policy: &Policy) -> Result<Report> {
    let mut report = Report {
        freed: store.collect_garbage()?,
        ..Report::default()
    };
    let mut size = store.blobs_size();
    if size <= policy.total {
        return Ok(report);
    }
    let mut candidates: Vec<(u64, String, String)> = Vec::new();
    for lineage in store.lineages()? {
        if let Some(m) = store.manifest(&lineage)? {
            let newest = m.newest().map(|v| v.id.clone());
            for v in &m.versions {
                if v.kind == Kind::Auto && Some(&v.id) != newest.as_ref() {
                    candidates.push((v.time, lineage.clone(), v.id.clone()));
                }
            }
        }
    }
    candidates.sort();
    for (_, lineage, version) in candidates {
        if size <= policy.total {
            break;
        }
        let before = store
            .manifest(&lineage)?
            .map(|m| store.size_of(&lineage, &m.versions))
            .unwrap_or(0);
        store.delete(&lineage, std::slice::from_ref(&version))?;
        let after = store
            .manifest(&lineage)?
            .map(|m| store.size_of(&lineage, &m.versions))
            .unwrap_or(0);
        size = size.saturating_sub(before.saturating_sub(after));
        report.over_cap += 1;
    }
    // The deleted versions' blobs go now (all but ones written in the last
    // five minutes, which a version being added may still need).
    report.freed += store.collect_garbage_now()?;
    Ok(report)
}

fn oldest_auto(versions: &[Version], newest: Option<&str>) -> Option<usize> {
    versions
        .iter()
        .enumerate()
        .filter(|(_, v)| v.kind == Kind::Auto && Some(v.id.as_str()) != newest)
        .min_by_key(|(_, v)| v.time)
        .map(|(i, _)| i)
}
