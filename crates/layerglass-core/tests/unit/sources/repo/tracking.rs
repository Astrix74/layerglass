#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use super::*;
#[path = "../../../fixtures/git.rs"]
mod git;
use gix_index::hash::Kind;

struct Fixture {
    _scope: crate::ReadScope,
    _dir: tempfile::TempDir,
    roots: Roots,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let roots = Roots {
            home: base.join("home"),
            system: base.join("system"),
            user_name: None,
            added: Vec::new(),
        };
        std::fs::create_dir_all(&roots.home).unwrap();
        std::fs::create_dir_all(&roots.system).unwrap();
        let scope = crate::ReadScope::new(Some(vec![crate::MountedVolume {
            path: b"/".to_vec(),
            flags: crate::LOCAL_VOLUME_FLAG,
        }]));
        Self {
            _scope: scope,
            _dir: dir,
            roots,
        }
    }
    fn path(&self, path: &str) -> PathBuf {
        self.roots.home.join(path)
    }
    fn home(&self, path: &str, text: &str) -> PathBuf {
        self.bytes(path, text.as_bytes())
    }
    fn bytes(&self, path: &str, bytes: &[u8]) -> PathBuf {
        let path = self.path(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

#[test]
fn ordinary_index_versions_and_hash_algorithms_identify_tracked_files() {
    for version in [2, 3, 4] {
        for hash in [Kind::Sha1, Kind::Sha256] {
            let fx = Fixture::new();
            fx.home(
                "repo/.git/config",
                if hash == Kind::Sha256 {
                    "[extensions]\nobjectFormat = sha256\n"
                } else {
                    ""
                },
            );
            fx.bytes(
                "repo/.git/index",
                &git::index(&["a", "b"], version, hash, &[]),
            );
            let mut cache = TrackingCache::default();
            assert_eq!(cache.check(&fx.roots, &fx.path("repo/a")).0, Ok(true));
            assert_eq!(cache.check(&fx.roots, &fx.path("repo/c")).0, Ok(false));
        }
    }
}

#[test]
fn worktrees_and_submodules_follow_their_git_file_and_common_configuration() {
    let fx = Fixture::new();
    fx.home("repo/.git", "gitdir: ../metadata/worktrees/repo\n");
    fx.home("metadata/worktrees/repo/commondir", "../..\n");
    fx.home(
        "metadata/config",
        "[extensions]\nobjectFormat = sha256\n[core]\nignorecase = true\n",
    );
    fx.bytes(
        "metadata/worktrees/repo/index",
        &git::index(&["CONFIG"], 2, Kind::Sha256, &[]),
    );
    let mut cache = TrackingCache::default();
    let (tracked, watch) = cache.check(&fx.roots, &fx.path("repo/config"));
    assert_eq!(tracked, Ok(true));
    assert!(watch.contains(&fx.path("repo/.git")));
    assert!(watch.contains(&fx.path("metadata/config")));
    assert!(watch.contains(&fx.path("metadata/worktrees/repo/index")));
}

#[test]
fn split_indexes_apply_deletions_replacements_and_new_paths_in_memory() {
    let fx = Fixture::new();
    fx.home("repo/.git/config", "");
    let shared = git::index(&["gone", "keep", "replace"], 2, Kind::Sha1, &[]);
    let checksum = gix_index::hash::ObjectId::from_bytes_or_panic(
        &shared[shared.len() - Kind::Sha1.len_in_bytes()..],
    );
    let shared_path = format!("repo/.git/sharedindex.{checksum}");
    fx.bytes(&shared_path, &shared);
    fx.bytes(
        "repo/.git/index",
        &git::index(
            &["", "added"],
            2,
            Kind::Sha1,
            &git::split(checksum, 3, 1, 4),
        ),
    );
    let mut cache = TrackingCache::default();
    for name in ["keep", "replace", "added"] {
        assert_eq!(
            cache.check(&fx.roots, &fx.path(&format!("repo/{name}"))).0,
            Ok(true),
            "{name}"
        );
    }
    let (tracked, watch) = cache.check(&fx.roots, &fx.path("repo/gone"));
    assert_eq!(tracked, Ok(false));
    assert!(watch.contains(&fx.path(&shared_path)));
}

#[test]
fn corrupt_checksums_and_missing_shared_indexes_remain_unknown() {
    let fx = Fixture::new();
    fx.home("repo/.git/config", "");
    let mut bytes = git::index(&["a"], 2, Kind::Sha1, &[]);
    bytes[30] ^= 1;
    fx.bytes("repo/.git/index", &bytes);
    assert_eq!(
        TrackingCache::default()
            .check(&fx.roots, &fx.path("repo/a"))
            .0,
        Err(LocalTrustIssue::Invalid)
    );
    let reference = git::checksum(b"missing", Kind::Sha1);
    fx.bytes(
        "repo/.git/index",
        &git::index(&[], 2, Kind::Sha1, &git::split(reference, 1, 0, 0)),
    );
    assert_eq!(
        TrackingCache::default()
            .check(&fx.roots, &fx.path("repo/a"))
            .0,
        Err(LocalTrustIssue::Unreadable)
    );
}

#[test]
fn one_scan_reuses_its_index_and_the_next_scan_reads_the_changed_file() {
    let fx = Fixture::new();
    fx.home("repo/.git/config", "");
    fx.bytes("repo/.git/index", &git::index(&["a"], 2, Kind::Sha1, &[]));
    let mut cache = TrackingCache::default();
    assert_eq!(cache.check(&fx.roots, &fx.path("repo/a")).0, Ok(true));
    fx.bytes("repo/.git/index", &git::index(&[], 2, Kind::Sha1, &[]));
    assert_eq!(cache.check(&fx.roots, &fx.path("repo/a")).0, Ok(true));
    assert_eq!(
        TrackingCache::default()
            .check(&fx.roots, &fx.path("repo/a"))
            .0,
        Ok(false)
    );
}

#[test]
fn missing_indexes_mean_empty_but_unreadable_or_oversized_metadata_does_not() {
    let fx = Fixture::new();
    fx.home("repo/.git/config", "");
    assert_eq!(
        TrackingCache::default()
            .check(&fx.roots, &fx.path("repo/a"))
            .0,
        Ok(false)
    );
    let path = fx.bytes("repo/.git/index", b"");
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(metadata::INDEX_BYTES as u64 + 1)
        .unwrap();
    assert_eq!(
        TrackingCache::default()
            .check(&fx.roots, &fx.path("repo/a"))
            .0,
        Err(LocalTrustIssue::TooLarge)
    );
}

#[test]
fn sparse_directories_leave_unlisted_descendants_unknown() {
    let fx = Fixture::new();
    fx.home("repo/.git/config", "");
    fx.home("repo/dir/a", "file");
    let mut bytes = git::index(&["dir/"], 2, Kind::Sha1, &[]);
    bytes[36..40].copy_from_slice(&0o040000u32.to_be_bytes());
    let end = bytes.len() - Kind::Sha1.len_in_bytes();
    let sum = git::checksum(&bytes[..end], Kind::Sha1);
    bytes[end..].copy_from_slice(sum.as_bytes());
    fx.bytes("repo/.git/index", &bytes);
    assert_eq!(
        TrackingCache::default()
            .check(&fx.roots, &fx.path("repo/dir/a"))
            .0,
        Err(LocalTrustIssue::SparseIndex)
    );
}

#[test]
fn git_directory_pointers_cannot_escape_the_declared_temporary_roots() {
    let fx = Fixture::new();
    fx.home("../outside/config", "");
    fx.home("repo/.git", "gitdir: ../../outside\n");
    assert_eq!(
        TrackingCache::default()
            .check(&fx.roots, &fx.path("repo/a"))
            .0,
        Err(LocalTrustIssue::Unreadable)
    );
}
