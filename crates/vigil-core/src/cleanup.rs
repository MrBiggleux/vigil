//! Safe clean-up of well-known disposable files.
//!
//! Rules that keep this safe:
//! - Only fixed, well-known locations are touched; never a user-chosen path.
//! - A target folder itself is never deleted, only what is inside it.
//! - Files in use (locked) or protected are skipped and counted, never forced.
//! - Links and junctions are never followed.
//! - Temporary files younger than a day are kept, since a running installer
//!   or app may still need them.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupTarget {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Extra advice, e.g. what to close to free more.
    pub note: Option<String>,
    pub paths: Vec<String>,
    #[serde(skip)]
    exclude: Vec<PathBuf>,
    #[serde(skip)]
    min_age: Duration,
    pub min_age_hours: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupEstimate {
    pub id: String,
    pub files: u64,
    pub bytes: u64,
    /// Files skipped because they are too recent.
    pub recent_files: u64,
    pub recent_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupResult {
    pub id: String,
    pub deleted_files: u64,
    pub freed_bytes: u64,
    pub removed_dirs: u64,
    /// Still open by a program.
    pub in_use: u64,
    /// Needs administrator rights.
    pub denied: u64,
    pub failed: u64,
}

/// The targets that exist on this machine.
pub fn targets() -> Vec<CleanupTarget> {
    let day = Duration::from_secs(24 * 3600);
    let mut list = Vec::new();

    let user_temp = std::env::temp_dir();
    let user_aspnet = user_temp.join("Temporary ASP.NET Files");
    list.push(target(
        "user-temp",
        crate::tr!("Your temporary files", "Vos fichiers temporaires"),
        crate::tr!(
            "Leftovers from installers, updates and apps, in your personal Temp folder. Apps are \
             supposed to delete them but often forget.",
            "Restes de programmes d'installation, de mises à jour et d'applications, dans votre \
             dossier Temp personnel. Les applications sont censées les supprimer, mais l'oublient \
             souvent."
        ),
        Some(crate::tr!(
            "Files modified in the last 24 hours are kept, in case an app is still using them.",
            "Les fichiers modifiés au cours des dernières 24 heures sont conservés, au cas où une \
             application les utiliserait encore."
        )),
        vec![user_temp.clone()],
        vec![user_aspnet.clone()],
        day,
    ));

    #[cfg(windows)]
    {
        let windir = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        list.push(target(
            "windows-temp",
            crate::tr!("Windows temporary files", "Fichiers temporaires de Windows"),
            crate::tr!(
                "Temporary files created by Windows itself and by services.",
                "Fichiers temporaires créés par Windows lui-même et par les services."
            ),
            Some(crate::tr!(
                "Most of these need administrator rights; run Vigil as administrator to include them.",
                "La plupart exigent les droits d'administrateur\u{202f}; lancez Vigil en tant \
                 qu'administrateur pour les inclure."
            )),
            vec![windir.join("Temp")],
            vec![],
            day,
        ));

        let mut aspnet = vec![user_aspnet];
        for framework in ["Framework", "Framework64"] {
            for version in ["v4.0.30319", "v2.0.50727"] {
                aspnet.push(
                    windir
                        .join("Microsoft.NET")
                        .join(framework)
                        .join(version)
                        .join("Temporary ASP.NET Files"),
                );
            }
        }
        list.push(target(
            "aspnet-temp",
            crate::tr!("Temporary ASP.NET Files", "Fichiers temporaires ASP.NET"),
            crate::tr!(
                "Compiled copies of ASP.NET web sites. They are rebuilt automatically the next time a \
                 site starts, which takes a few extra seconds.",
                "Copies compilées de sites web ASP.NET. Elles sont recréées automatiquement au \
                 prochain démarrage du site, ce qui prend quelques secondes de plus."
            ),
            Some(crate::tr!(
                "Files used by a running site (IIS, IIS Express, Visual Studio debugging) are locked \
                 and skipped. Stop them first to free more.",
                "Les fichiers utilisés par un site en cours d'exécution (IIS, IIS Express, débogage \
                 Visual Studio) sont verrouillés et ignorés. Arrêtez-les d'abord pour libérer plus \
                 d'espace."
            )),
            aspnet,
            vec![],
            Duration::ZERO,
        ));
    }

    list.retain(|t| !t.paths.is_empty());
    list
}

fn target(
    id: &str,
    name: &str,
    description: &str,
    note: Option<&str>,
    paths: Vec<PathBuf>,
    exclude: Vec<PathBuf>,
    min_age: Duration,
) -> CleanupTarget {
    CleanupTarget {
        id: id.into(),
        name: name.into(),
        description: description.into(),
        note: note.map(Into::into),
        paths: paths
            .iter()
            .filter(|p| p.is_dir() && is_safe_root(p))
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
        exclude,
        min_age,
        min_age_hours: min_age.as_secs() / 3600,
    }
}

/// Refuses roots that would be catastrophic if a bug slipped in.
fn is_safe_root(path: &Path) -> bool {
    use std::path::Component;
    let named = path
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    let last = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    const PROTECTED: &[&str] = &[
        "windows",
        "users",
        "program files",
        "program files (x86)",
        "programdata",
        "system32",
        "home",
    ];
    path.is_absolute()
        && named >= 1
        && home.as_deref() != Some(path)
        && !(named == 1 && PROTECTED.contains(&last.as_str()))
        && last != "system32"
}

/// Measures what a clean-up would free, without touching anything.
pub fn estimate(target: &CleanupTarget) -> CleanupEstimate {
    let mut est = CleanupEstimate {
        id: target.id.clone(),
        ..Default::default()
    };
    let now = SystemTime::now();
    for root in &target.paths {
        visit_files(Path::new(root), &target.exclude, &mut |_, meta| {
            if is_old_enough(meta, target.min_age, now) {
                est.files += 1;
                est.bytes += meta.len();
            } else {
                est.recent_files += 1;
                est.recent_bytes += meta.len();
            }
        });
    }
    est
}

/// Deletes what `estimate` counted. `on_progress` receives the running total.
pub fn clean(target: &CleanupTarget, mut on_progress: impl FnMut(&CleanupResult)) -> CleanupResult {
    let mut result = CleanupResult {
        id: target.id.clone(),
        ..Default::default()
    };
    let now = SystemTime::now();
    for root in &target.paths {
        let root = Path::new(root);
        if !is_safe_root(root) {
            continue;
        }
        let mut counter = 0u32;
        visit_files(root, &target.exclude, &mut |path, meta| {
            if !is_old_enough(meta, target.min_age, now) {
                return;
            }
            match delete_file(path, meta) {
                Ok(()) => {
                    result.deleted_files += 1;
                    result.freed_bytes += meta.len();
                }
                Err(Failure::InUse) => result.in_use += 1,
                Err(Failure::Denied) => result.denied += 1,
                Err(Failure::Other) => result.failed += 1,
            }
            counter += 1;
            if counter.is_multiple_of(200) {
                on_progress(&result);
            }
        });
        result.removed_dirs += remove_empty_dirs(root, &target.exclude, true);
    }
    on_progress(&result);
    result
}

fn is_old_enough(meta: &fs::Metadata, min_age: Duration, now: SystemTime) -> bool {
    if min_age.is_zero() {
        return true;
    }
    meta.modified()
        .ok()
        .and_then(|m| now.duration_since(m).ok())
        .is_some_and(|age| age >= min_age)
}

/// Depth-first walk over regular files; links and excluded folders are skipped.
fn visit_files(dir: &Path, exclude: &[PathBuf], f: &mut impl FnMut(&Path, &fs::Metadata)) {
    if exclude.iter().any(|e| e == dir) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            visit_files(&path, exclude, f);
        } else if let Ok(meta) = entry.metadata() {
            f(&path, &meta);
        }
    }
}

/// Removes empty sub-folders, bottom-up. The root itself is kept.
fn remove_empty_dirs(dir: &Path, exclude: &[PathBuf], is_root: bool) -> u64 {
    if exclude.iter().any(|e| e == dir) {
        return 0;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        if entry
            .file_type()
            .is_ok_and(|k| k.is_dir() && !k.is_symlink())
        {
            removed += remove_empty_dirs(&entry.path(), exclude, false);
        }
    }
    // remove_dir only succeeds on empty folders, which is exactly what we want.
    if !is_root && fs::remove_dir(dir).is_ok() {
        removed += 1;
    }
    removed
}

enum Failure {
    InUse,
    Denied,
    Other,
}

fn delete_file(path: &Path, meta: &fs::Metadata) -> Result<(), Failure> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if is_in_use(&e) => Err(Failure::InUse),
        Err(e) if e.kind() == ErrorKind::PermissionDenied && meta.permissions().readonly() => {
            // Read-only temp files are common; clear the flag and retry once.
            let mut perms = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            fs::set_permissions(path, perms).map_err(|_| Failure::Denied)?;
            fs::remove_file(path).map_err(|e| {
                if is_in_use(&e) {
                    Failure::InUse
                } else {
                    Failure::Denied
                }
            })
        }
        Err(e) if e.kind() == ErrorKind::PermissionDenied => Err(Failure::Denied),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()), // already gone
        Err(_) => Err(Failure::Other),
    }
}

fn is_in_use(e: &std::io::Error) -> bool {
    // ERROR_SHARING_VIOLATION (32) / ERROR_LOCK_VIOLATION (33) on Windows.
    cfg!(windows) && matches!(e.raw_os_error(), Some(32) | Some(33))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("vigil-cleanup-{}-{name}", std::process::id()))
            .join("target");
        let _ = fs::remove_dir_all(dir.parent().unwrap());
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn file(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::File::create(path)
            .unwrap()
            .write_all(&vec![1u8; bytes])
            .unwrap();
    }

    fn test_target(root: &Path, exclude: Vec<PathBuf>, min_age: Duration) -> CleanupTarget {
        CleanupTarget {
            id: "t".into(),
            name: "t".into(),
            description: String::new(),
            note: None,
            paths: vec![root.to_string_lossy().into_owned()],
            exclude,
            min_age,
            min_age_hours: 0,
        }
    }

    #[test]
    fn cleans_contents_but_keeps_root_and_excluded_folders() {
        let root = scratch("basic");
        file(&root.join("a.tmp"), 10);
        file(&root.join("sub/deep/b.tmp"), 20);
        file(&root.join("keep/c.tmp"), 30);
        let t = test_target(&root, vec![root.join("keep")], Duration::ZERO);

        let est = estimate(&t);
        assert_eq!((est.files, est.bytes), (2, 30));

        let res = clean(&t, |_| {});
        assert_eq!((res.deleted_files, res.freed_bytes), (2, 30));
        assert_eq!(res.removed_dirs, 2); // sub/deep and sub
        assert!(root.is_dir(), "the target folder itself must survive");
        assert!(root.join("keep/c.tmp").exists());
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    #[test]
    fn recent_files_are_kept() {
        let root = scratch("recent");
        file(&root.join("fresh.tmp"), 10);
        let t = test_target(&root, vec![], Duration::from_secs(3600));
        let est = estimate(&t);
        assert_eq!((est.files, est.recent_files), (0, 1));
        assert_eq!(clean(&t, |_| {}).deleted_files, 0);
        assert!(root.join("fresh.tmp").exists());
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    #[test]
    fn refuses_dangerous_roots() {
        assert!(!is_safe_root(Path::new("/")));
        assert!(!is_safe_root(Path::new("relative/path/here")));
        assert!(!is_safe_root(Path::new("/home")));
        // An absolute path needs a drive on Windows: each system its own.
        #[cfg(not(windows))]
        assert!(is_safe_root(Path::new("/tmp")));
        #[cfg(windows)]
        {
            assert!(is_safe_root(Path::new(r"C:\Windows\Temp")));
            assert!(!is_safe_root(Path::new(r"C:\")));
            assert!(!is_safe_root(Path::new(r"C:\Windows")));
            assert!(!is_safe_root(Path::new(r"C:\Windows\System32")));
        }
        // The profile folder is refused (the one `is_safe_root` reads).
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            assert!(!is_safe_root(Path::new(&home)));
        }
    }

    #[test]
    fn user_temp_is_always_offered() {
        assert!(targets().iter().any(|t| t.id == "user-temp"));
    }
}
