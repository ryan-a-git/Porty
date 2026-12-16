use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Default, PartialEq, serde::Serialize)]
pub struct Repo {
    pub project: String,
    pub branch: String,
    pub checkout_label: String,
    pub root: PathBuf,
    pub repository: PathBuf,
    pub merged: bool,
}

fn git(path: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("/usr/bin/git")
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false", "-C"])
        .arg(path)
        .args(args)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub fn inspect(root: &Path) -> Repo {
    let mut repo = Repo {
        root: root.into(),
        repository: root.into(),
        ..Default::default()
    };
    if root.join(".git").exists() {
        if let Some(common) = git(
            root,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )
        .map(PathBuf::from)
            && common.ends_with(".git")
            && let Some(parent) = common.parent()
        {
            repo.repository = parent.into()
        }
        repo.branch = git(root, &["symbolic-ref", "--short", "HEAD"]).unwrap_or_default();
        if repo.branch.is_empty() {
            repo.branch = git(root, &["rev-parse", "--short", "HEAD"]).unwrap_or_default();
            let refs = git(
                root,
                &[
                    "for-each-ref",
                    "--points-at=HEAD",
                    "--format=%(refname:short)",
                    "refs/heads",
                ],
            )
            .unwrap_or_default();
            repo.checkout_label = detached_label(root, &refs);
        } else {
            repo.checkout_label = repo
                .branch
                .strip_prefix("t3/")
                .unwrap_or(&repo.branch)
                .into();
            repo.merged = merged(root, &repo.branch)
        }
    }
    repo.project = repo
        .repository
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    repo
}

fn merged(root: &Path, branch: &str) -> bool {
    let default = git(
        root,
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
    )
    .and_then(|s| s.strip_prefix("origin/").map(str::to_owned))
    .unwrap_or_else(|| {
        if git(root, &["rev-parse", "--verify", "refs/heads/main"]).is_some() {
            "main".into()
        } else {
            "master".into()
        }
    });
    if branch == default || matches!(branch, "main" | "master" | "develop" | "trunk") {
        return false;
    }
    let Some(head) = git(root, &["rev-parse", "HEAD"]) else {
        return false;
    };
    let contained = [
        format!("refs/heads/{default}"),
        format!("refs/remotes/origin/{default}"),
    ]
    .iter()
    .any(|base| {
        let Some(tip) = git(root, &["rev-parse", "--verify", base]) else {
            return false;
        };
        // A fresh branch at the default tip has no unique commits either.
        if tip == head {
            return git(
                root,
                &[
                    "reflog",
                    "show",
                    "-1",
                    "--format=%gs",
                    &format!("refs/heads/{branch}"),
                ],
            )
            .is_some_and(|action| action.starts_with("commit"));
        }
        git(root, &["merge-base", "--is-ancestor", &head, &tip]).is_some()
    });
    contained
        && git(root, &["status", "--porcelain", "--ignore-submodules=all"])
            .is_some_and(|s| s.is_empty())
}

pub fn root(path: &Path) -> PathBuf {
    path.ancestors()
        .find(|p| fs::symlink_metadata(p.join(".git")).is_ok())
        .unwrap_or(path)
        .into()
}

fn detached_label(root: &Path, refs: &str) -> String {
    let folder = root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Checkout");
    let matched = ["main", "master", "trunk"]
        .into_iter()
        .find(|name| refs.lines().any(|r| r == *name))
        .or_else(|| {
            if refs.lines().count() == 1 {
                refs.lines().next()
            } else {
                None
            }
        });
    match matched {
        Some(name) => format!(
            "{folder} · {} snapshot",
            name.strip_prefix("t3/").unwrap_or(name)
        ),
        None => format!("{folder} · Detached checkout"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_detached_worktrees_without_guessing_a_branch() {
        let path = Path::new("/tmp/oldadmin");
        assert_eq!(detached_label(path, "main"), "oldadmin · main snapshot");
        assert_eq!(
            detached_label(path, "feature-a\nfeature-b"),
            "oldadmin · Detached checkout"
        );
        assert_eq!(detached_label(path, ""), "oldadmin · Detached checkout");
    }
}
