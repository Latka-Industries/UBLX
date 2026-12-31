//! Directory-backed Zarr store identity: one catalog row per `*.zarr` root.
//!
//! Snapshot, freshness, and resnapshot diffs all treat inners under `name.zarr/` as part of that
//! store. Collapse merges inner Nefax metadata into the store root (max `mtime_ns`, summed `size`,
//! hash cleared when more than one path merged).

use std::collections::{HashMap, HashSet, hash_map::Entry};
use std::path::{Path, PathBuf};

use crate::nefax::{NefaxDiff, NefaxPathMeta, NefaxResult};
use crate::util::{
    name_has_suffix_ignore_ascii_case, normalize_snapshot_rel_path_str,
    path_last_segment_has_suffix_ignore_ascii_case, str_contains_ignore_ascii_case,
};

/// ASCII `.zarr` suffix used by ZahirScan and UBLX store detection.
pub const ZARR_SUFFIX: &str = zahirscan::utils::zarr_paths::ZARR_EXTENSION;

/// True when `path`'s last segment ends with `.zarr` (ASCII case-insensitive).
#[must_use]
pub fn is_zarr_store_root_path(path: &str) -> bool {
    path_last_segment_has_suffix_ignore_ascii_case(path, ZARR_SUFFIX)
}

/// Relative path (slash-normalized) of the Zarr **store root** for this path, if it lies inside or on a
/// `*.zarr` store; `None` if the path does not reference `.zarr`.
#[must_use]
pub fn zarr_store_root_path_str(s: &str) -> Option<String> {
    let t = s.trim().trim_end_matches(['/', '\\']);
    if !str_contains_ignore_ascii_case(t, ZARR_SUFFIX) {
        return None;
    }
    if is_zarr_store_root_path(t) {
        return Some(t.replace('\\', "/"));
    }
    let parts: Vec<&str> = t.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    for i in 0..parts.len() {
        if name_has_suffix_ignore_ascii_case(parts[i], ZARR_SUFFIX) {
            return Some(parts[..=i].join("/"));
        }
    }
    None
}

/// True if this **relative** path (as nefaxer keys it) is a Zarr store root (`…/name.zarr` with no
/// path after the store segment). Used to still run batch zahir on a directory-backed `.zarr` store.
#[must_use]
pub fn is_zarr_store_root_rel_path(path: &Path) -> bool {
    let s = normalize_snapshot_rel_path_str(&path.to_string_lossy());
    is_zarr_store_root_path(s.trim().trim_end_matches(['/', '\\']))
}

/// Filesystem path collapsed to the Zarr store root (directory whose name ends with `.zarr`), if any
/// prefix of `path` is such a store; otherwise `None`.
#[must_use]
pub fn zarr_collapse_to_store_root_path(path: &Path) -> Option<PathBuf> {
    let mut acc = PathBuf::new();
    for c in path.components() {
        acc.push(c);
        if c.as_os_str()
            .to_str()
            .is_some_and(|s| name_has_suffix_ignore_ascii_case(s, ZARR_SUFFIX))
        {
            return Some(acc);
        }
    }
    None
}

/// [`zarr_collapse_to_store_root_path`] or `path` unchanged when not under a `.zarr` store.
#[must_use]
pub fn zarr_collapse_to_store_root_path_or_same(path: &Path) -> PathBuf {
    zarr_collapse_to_store_root_path(path).unwrap_or_else(|| path.to_path_buf())
}

/// Collapse a path → mtime map so Zarr inners merge into the store root with max `mtime_ns`.
#[must_use]
pub fn collapse_zarr_path_mtimes(map: HashMap<String, i64>) -> HashMap<String, i64> {
    let mut out = HashMap::new();
    for (path, mtime) in map {
        let key = zarr_store_root_path_str(&path).unwrap_or(path);
        out.entry(key)
            .and_modify(|stored: &mut i64| *stored = (*stored).max(mtime))
            .or_insert(mtime);
    }
    out
}

fn merge_nefax_path_meta(into: &mut NefaxPathMeta, add: &NefaxPathMeta) {
    into.mtime_ns = into.mtime_ns.max(add.mtime_ns);
    into.size = into.size.saturating_add(add.size);
    into.hash = None;
}

fn collapsed_nefax_key(path: PathBuf) -> PathBuf {
    let s = normalize_snapshot_rel_path_str(&path.to_string_lossy());
    if let Some(root) = zarr_store_root_path_str(&s) {
        PathBuf::from(root)
    } else {
        path
    }
}

/// Collapse Nefax entries so only one row per Zarr store root is kept (inners under `name.zarr/` are
/// merged into the root’s [`NefaxPathMeta`]: max `mtime_ns`, sum `size`, `hash` cleared if merged).
#[must_use]
pub fn nefax_collapse_zarr_inners(nefax: NefaxResult) -> NefaxResult {
    let mut out: NefaxResult = HashMap::new();
    for (path, meta) in nefax {
        let key = collapsed_nefax_key(path);
        match out.entry(key) {
            Entry::Vacant(e) => {
                e.insert(meta);
            }
            Entry::Occupied(mut e) => {
                merge_nefax_path_meta(e.get_mut(), &meta);
            }
        }
    }
    out
}

/// Map added/modified/removed paths the same way as [`nefax_collapse_zarr_inners`], deduplicating
/// so `delta_log` row counts match the collapsed snapshot.
#[must_use]
pub fn nefax_diff_collapse_zarr_inners(diff: NefaxDiff) -> NefaxDiff {
    NefaxDiff {
        added: dedupe_collapse_path_list(diff.added),
        removed: dedupe_collapse_path_list(diff.removed),
        modified: dedupe_collapse_path_list(diff.modified),
    }
}

fn dedupe_collapse_path_list(list: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut out = Vec::new();
    for p in list {
        let p = collapsed_nefax_key(p);
        if seen.insert(p.clone()) {
            out.push(p);
        }
    }
    out
}

fn path_is_zarr_identity(path: &Path) -> bool {
    zarr_store_root_path_str(&normalize_snapshot_rel_path_str(&path.to_string_lossy())).is_some()
}

fn nefax_meta_changed(current: &NefaxPathMeta, prior: &NefaxPathMeta) -> bool {
    current.mtime_ns != prior.mtime_ns || current.size != prior.size || current.hash != prior.hash
}

fn zarr_store_roots(nefax: &NefaxResult) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = nefax
        .keys()
        .filter(|p| is_zarr_store_root_rel_path(p))
        .cloned()
        .collect();
    roots.sort();
    roots
}

/// Rebuild the Zarr portion of a Nefaxer diff from collapsed store identity.
///
/// Nefaxer compares the live uncollapsed walk to the prior **collapsed** snapshot, so inners look
/// new and the store root looks modified. After [`nefax_collapse_zarr_inners`], call this so an
/// unchanged store is a no-op and a real inner change is one modification of the store root.
#[must_use]
pub fn nefax_diff_reconcile_zarr_stores(
    mut diff: NefaxDiff,
    current: &NefaxResult,
    prior: Option<&NefaxResult>,
) -> NefaxDiff {
    diff.added.retain(|p| !path_is_zarr_identity(p));
    diff.modified.retain(|p| !path_is_zarr_identity(p));
    diff.removed.retain(|p| !path_is_zarr_identity(p));

    let empty_prior = NefaxResult::new();
    let prior = prior.unwrap_or(&empty_prior);

    for root in zarr_store_roots(current) {
        match prior.get(&root) {
            None => diff.added.push(root),
            Some(old) => {
                if current
                    .get(&root)
                    .is_some_and(|now| nefax_meta_changed(now, old))
                {
                    diff.modified.push(root);
                }
            }
        }
    }
    for root in zarr_store_roots(prior) {
        if !current.contains_key(&root) {
            diff.removed.push(root);
        }
    }
    diff
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nefax::NefaxPathMeta;

    fn meta(mtime_ns: i64, size: u64) -> NefaxPathMeta {
        NefaxPathMeta {
            mtime_ns,
            size,
            hash: None,
        }
    }

    #[test]
    fn store_root_path_collapses_inners() {
        assert_eq!(
            zarr_store_root_path_str("sparse/generated/grid.zarr/c/0"),
            Some("sparse/generated/grid.zarr".to_string())
        );
        assert_eq!(
            zarr_store_root_path_str("store.Zarr"),
            Some("store.Zarr".to_string())
        );
        assert_eq!(zarr_store_root_path_str("keep.txt"), None);
    }

    #[test]
    fn collapse_mtimes_keeps_store_max() {
        let mut map = HashMap::new();
        map.insert("grid.zarr".to_string(), 10);
        map.insert("grid.zarr/c".to_string(), 30);
        map.insert("grid.zarr/c/0".to_string(), 20);
        map.insert("keep.txt".to_string(), 5);
        let collapsed = collapse_zarr_path_mtimes(map);
        assert_eq!(collapsed.len(), 2);
        assert_eq!(collapsed.get("grid.zarr"), Some(&30));
        assert_eq!(collapsed.get("keep.txt"), Some(&5));
    }

    #[test]
    fn collapse_nefax_merges_inners_into_store() {
        let mut nefax = NefaxResult::new();
        nefax.insert(PathBuf::from("grid.zarr"), meta(10, 0));
        nefax.insert(PathBuf::from("grid.zarr/c/0"), meta(40, 7));
        nefax.insert(PathBuf::from("keep.txt"), meta(1, 3));
        let collapsed = nefax_collapse_zarr_inners(nefax);
        assert_eq!(collapsed.len(), 2);
        let store = collapsed.get(&PathBuf::from("grid.zarr")).unwrap();
        assert_eq!(store.mtime_ns, 40);
        assert_eq!(store.size, 7);
        assert!(store.hash.is_none());
    }

    #[test]
    fn reconcile_unchanged_store_is_noop() {
        let mut current = NefaxResult::new();
        current.insert(PathBuf::from("grid.zarr"), meta(40, 7));
        current.insert(PathBuf::from("keep.txt"), meta(1, 3));
        let prior = current.clone();
        let raw = NefaxDiff {
            added: vec![PathBuf::from("grid.zarr/c/0")],
            modified: vec![PathBuf::from("grid.zarr")],
            removed: vec![],
        };
        let diff = nefax_diff_reconcile_zarr_stores(raw, &current, Some(&prior));
        assert!(diff.added.is_empty(), "{:?}", diff.added);
        assert!(diff.modified.is_empty(), "{:?}", diff.modified);
        assert!(diff.removed.is_empty(), "{:?}", diff.removed);
    }

    #[test]
    fn reconcile_inner_change_marks_store_modified() {
        let mut prior = NefaxResult::new();
        prior.insert(PathBuf::from("grid.zarr"), meta(40, 7));
        let mut current = NefaxResult::new();
        current.insert(PathBuf::from("grid.zarr"), meta(50, 8));
        let raw = NefaxDiff {
            added: vec![PathBuf::from("grid.zarr/c/0")],
            modified: vec![PathBuf::from("grid.zarr")],
            removed: vec![],
        };
        let diff = nefax_diff_reconcile_zarr_stores(raw, &current, Some(&prior));
        assert!(diff.added.is_empty(), "{:?}", diff.added);
        assert_eq!(diff.modified, vec![PathBuf::from("grid.zarr")]);
        assert!(diff.removed.is_empty());
    }

    #[test]
    fn reconcile_first_snapshot_adds_store_once() {
        let mut current = NefaxResult::new();
        current.insert(PathBuf::from("grid.zarr"), meta(40, 7));
        let raw = NefaxDiff {
            added: vec![PathBuf::from("grid.zarr"), PathBuf::from("grid.zarr/c/0")],
            modified: vec![],
            removed: vec![],
        };
        let diff = nefax_diff_reconcile_zarr_stores(raw, &current, None);
        assert_eq!(diff.added, vec![PathBuf::from("grid.zarr")]);
        assert!(diff.modified.is_empty());
    }
}
