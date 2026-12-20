//! File collection (vulture `utils.get_modules`).

use std::path::{Path, PathBuf};

use condor_core::paths::resolve;

/// The modules to scan, in vulture's order, or the error vulture exits with
/// (status 1) before scanning anything.
pub fn get_modules(paths: &[String], cwd: &Path) -> Result<Vec<PathBuf>, String> {
    let mut modules = Vec::new();
    for p in paths {
        let path = resolve(Path::new(p), cwd);
        if path.is_file() {
            if path.extension().is_some_and(|e| e == "pyc") {
                return Err(format!(
                    "Error: *.pyc files are not supported: {}",
                    path.display()
                ));
            }
            modules.push(path);
        } else if path.is_dir() {
            rglob_py(&path, &mut modules);
        } else {
            return Err(format!("Error: {} could not be found.", path.display()));
        }
    }
    Ok(modules)
}

/// The `*.py` files under `dir`, in sorted order. Hidden directories are
/// included and symlinked directories are not followed, as in vulture; paths
/// ignored by the git repository's `.gitignore` files and
/// `.git/info/exclude`, and by `.ignore` files, are skipped, unless git tracks
/// them: as for git, ignoring applies to untracked files only. As in ripgrep,
/// `.gitignore` files apply only inside a git repository, so ignore files in
/// directories above the repository have no effect.
fn rglob_py(dir: &Path, out: &mut Vec<PathBuf>) {
    let walker = ignore::WalkBuilder::new(dir)
        .hidden(false)
        .parents(true)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(false)
        .ignore(true)
        .require_git(true)
        .follow_links(false)
        .build_parallel();
    let found = std::sync::Mutex::new(Vec::new());
    walker.run(|| {
        let found = &found;
        let mut local = Vec::new();
        Box::new(move |entry| {
            if let Ok(entry) = entry {
                let path = entry.path();
                if entry.depth() > 0
                    && entry.file_name().as_encoded_bytes().ends_with(b".py")
                    && !entry.file_type().is_some_and(|t| t.is_dir())
                    && path.is_file()
                {
                    local.push(path.to_path_buf());
                }
            }
            if !local.is_empty() {
                found.lock().unwrap().append(&mut local);
            }
            ignore::WalkState::Continue
        })
    });
    // Component-wise order is the order of a walk visiting each directory's
    // entries sorted by name.
    let mut found = found.into_inner().unwrap();
    found.extend(tracked_py(dir));
    found.sort();
    found.dedup();
    out.extend(found);
}

/// The `*.py` files under `dir` that git tracks and that exist, or none when
/// `dir` is not in a git repository or git cannot be run.
fn tracked_py(dir: &Path) -> Vec<PathBuf> {
    let Ok(out) = std::process::Command::new("git")
        .args(["ls-files", "-z", "--", "*.py"])
        .current_dir(dir)
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    out.stdout
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .filter_map(|p| std::str::from_utf8(p).ok())
        // git separates with `/`; joined part by part, the path is the walk's on every platform
        .map(|p| p.split('/').fold(dir.to_path_buf(), |d, part| d.join(part)))
        .filter(|p| p.is_file())
        .collect()
}
