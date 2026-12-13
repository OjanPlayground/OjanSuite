use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const SKIP: &[&str] = &[
    ".git",
    "node_modules",
    "vendor",
    "build",
    "target",
    "Pods",
    ".dart_tool",
    ".gradle",
    ".idea",
    ".venv",
    ".build",
    ".fvm",
    ".next",
    "dist",
    "DerivedData",
];
const PRIVATE_PATHS: &[&str] = &[":(exclude,glob)**/.env", ":(exclude,glob)**/.env.*"];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Checkout {
    name: String,
    pub path: PathBuf,
    pub group: PathBuf,
    branch: String,
    detached: bool,
    head: Option<String>,
    upstream: Option<String>,
    ahead: Option<u64>,
    behind: Option<u64>,
    staged: u64,
    unstaged: u64,
    untracked: u64,
    dirty: bool,
}

#[derive(Serialize)]
pub struct Scan {
    pub checkouts: Vec<Checkout>,
    pub issues: Vec<String>,
}

pub fn scan(root: &Path) -> Result<Scan, String> {
    if !root.is_dir() {
        return Err(
            "Folder sudah tidak tersedia. Pilih folder lain atau sambungkan kembali volumenya."
                .into(),
        );
    }
    let mut scan = Scan {
        checkouts: Vec::new(),
        issues: Vec::new(),
    };
    let mut pending = vec![root.to_path_buf()];
    while let Some(path) = pending.pop() {
        if fs::symlink_metadata(path.join(".git"))
            .is_ok_and(|entry| entry.is_dir() || entry.is_file())
        {
            match inspect(&path) {
                Ok(checkout) => scan.checkouts.push(checkout),
                Err(error) => scan.issues.push(format!("{}: {error}", path.display())),
            }
        }
        match fs::read_dir(&path) {
            Ok(entries) => {
                for entry in entries {
                    let directory = entry.and_then(|entry| {
                        let kind = entry.file_type()?;
                        Ok((entry, kind))
                    });
                    match directory {
                        Ok((entry, kind)) if kind.is_dir() => {
                            if !SKIP.contains(&entry.file_name().to_string_lossy().as_ref()) {
                                pending.push(entry.path());
                            }
                        }
                        Err(error) => scan.issues.push(format!("{}: {error}", path.display())),
                        _ => {}
                    }
                }
            }
            Err(error) => scan.issues.push(format!("{}: {error}", path.display())),
        }
    }
    scan.checkouts.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.group.cmp(&b.group))
            .then_with(|| a.path.cmp(&b.path))
    });
    scan.issues.sort();
    Ok(scan)
}

fn git(path: &Path) -> Command {
    let mut cmd = Command::new("/usr/bin/git");
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("LANG", "C")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .current_dir(path)
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
        ]);
    cmd
}

fn output(command: &mut Command) -> Result<Vec<u8>, String> {
    let result = command
        .output()
        .map_err(|error| format!("Git tidak dapat dijalankan: {error}"))?;
    if result.status.success() {
        return Ok(result.stdout);
    }
    Err(format!(
        "Git gagal: {}",
        String::from_utf8_lossy(&result.stderr).trim()
    ))
}

fn inspect(path: &Path) -> Result<Checkout, String> {
    let metadata =
        output(git(path).args(["rev-parse", "--path-format=absolute", "--git-common-dir"]))?;
    #[cfg(unix)]
    use std::os::unix::ffi::OsStrExt;
    let common_dir = metadata.strip_suffix(b"\n").unwrap_or(&metadata);
    let group = fs::canonicalize(Path::new(std::ffi::OsStr::from_bytes(common_dir)))
        .map_err(|error| format!("Metadata repo tidak dapat dibaca: {error}"))?;
    let name_path = if group.ends_with(".git") {
        group.parent().unwrap_or(path)
    } else {
        &group
    };
    let name = name_path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();

    // Git may start a clean filter to compare working tree content with the index.
    let filters = git(path)
        .args([
            "config",
            "--null",
            "--name-only",
            "--get-regexp",
            r"^filter\..*\.(clean|smudge|process|required)$",
        ])
        .output()
        .map_err(|error| error.to_string())?;
    if !filters.status.success() && filters.status.code() != Some(1) {
        return Err("Konfigurasi filter Git tidak dapat diperiksa.".into());
    }
    let mut status = git(path);
    status.env("GIT_WORK_TREE", path);
    let keys = filters
        .stdout
        .split(|byte| *byte == 0)
        .filter(|key| !key.is_empty());
    let mut count = 0;
    for key in keys {
        let value = if key.ends_with(b".required") {
            "false"
        } else {
            ""
        };
        status.env(
            format!("GIT_CONFIG_KEY_{count}"),
            std::ffi::OsStr::from_bytes(key),
        );
        status.env(format!("GIT_CONFIG_VALUE_{count}"), value);
        count += 1;
    }
    status.env("GIT_CONFIG_COUNT", count.to_string());
    status
        .args([
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--no-renames",
            "--untracked-files=all",
            "--ignore-submodules=all",
            "--",
        ])
        .args(PRIVATE_PATHS);
    let mut checkout = Checkout {
        name,
        path: path.to_owned(),
        group,
        branch: String::new(),
        detached: false,
        head: None,
        upstream: None,
        ahead: None,
        behind: None,
        staged: 0,
        unstaged: 0,
        untracked: 0,
        dirty: false,
    };
    for entry in output(&mut status)?.split(|byte| *byte == 0) {
        if let Some(value) = entry.strip_prefix(b"# branch.head ") {
            checkout.detached = value == b"(detached)";
            checkout.branch = if checkout.detached {
                "Detached HEAD".into()
            } else {
                String::from_utf8_lossy(value).into_owned()
            };
        } else if let Some(value) = entry.strip_prefix(b"# branch.oid ") {
            if value != b"(initial)" {
                checkout.head = Some(String::from_utf8_lossy(value).into_owned());
            }
        } else if let Some(value) = entry.strip_prefix(b"# branch.upstream ") {
            checkout.upstream = Some(String::from_utf8_lossy(value).into_owned());
        } else if let Some(value) = entry.strip_prefix(b"# branch.ab ") {
            let counts = String::from_utf8_lossy(value);
            if let Some((ahead, behind)) = counts.split_once(' ') {
                checkout.ahead = ahead.strip_prefix('+').and_then(|value| value.parse().ok());
                checkout.behind = behind
                    .strip_prefix('-')
                    .and_then(|value| value.parse().ok());
            }
        } else if let [b'1' | b'2' | b'u', b' ', staged, unstaged, ..] = entry {
            checkout.staged += u64::from(*staged != b'.');
            checkout.unstaged += u64::from(*unstaged != b'.');
        } else if entry.starts_with(b"? ") {
            checkout.untracked += 1;
        }
    }
    if checkout.branch.is_empty() {
        return Err("Git tidak melaporkan branch checkout.".into());
    }
    checkout.dirty = checkout.staged + checkout.unstaged + checkout.untracked > 0;
    Ok(checkout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn git_fixture(path: &Path, args: &[&str]) {
        let cmd = git(path)
            .args([
                "-c",
                "user.name=Ojan Test",
                "-c",
                "user.email=ojan@example.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            cmd.status.success(),
            "{}",
            String::from_utf8_lossy(&cmd.stderr)
        );
    }

    #[test]
    fn scans_grouped_worktrees_and_counts_porcelain_without_writes() {
        let fixture = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let main = fixture.path().join("main");
        let linked = main.join(".worktrees/linked");
        fs::create_dir(&main).unwrap();
        git_fixture(&main, &["init", "-b", "main"]);
        fs::write(main.join(".git/info/exclude"), "/.worktrees/\n").unwrap();
        fs::write(main.join("tracked"), "initial").unwrap();
        fs::write(main.join(".env"), "fixture initial").unwrap();
        git_fixture(&main, &["add", "tracked", ".env"]);
        git_fixture(&main, &["commit", "-m", "initial"]);
        git_fixture(&main, &["branch", "base"]);
        git_fixture(&main, &["branch", "--set-upstream-to=base"]);
        git_fixture(
            &main,
            &["worktree", "add", "--detach", linked.to_str().unwrap()],
        );
        git_fixture(
            &main,
            &[
                "commit",
                "--allow-empty",
                "-m",
                "advance upstream comparison",
            ],
        );
        fs::write(main.join("tracked"), "staged").unwrap();
        git_fixture(&main, &["add", "tracked"]);
        fs::write(main.join("tracked"), "unstaged").unwrap();
        fs::write(main.join("new"), "untracked").unwrap();
        fs::write(main.join(".env"), "fixture changed").unwrap();
        fs::write(main.join(".env.local"), "fixture").unwrap();
        git_fixture(outside.path(), &["init"]);
        symlink(outside.path(), fixture.path().join("outside")).unwrap();
        let ignored = fixture.path().join("node_modules");
        fs::create_dir(&ignored).unwrap();
        git_fixture(&ignored, &["init"]);
        fs::write(fixture.path().join(".git"), "metadata rusak").unwrap();

        let index = fs::read(main.join(".git/index")).unwrap();
        let result = scan(fixture.path()).unwrap();
        assert_eq!(result.checkouts.len(), 2);
        assert_eq!(result.issues.len(), 1);
        let regular = &result.checkouts[0];
        let worktree = &result.checkouts[1];
        assert_eq!(regular.group, worktree.group);
        assert_eq!(regular.branch, "main");
        assert_eq!((regular.ahead, regular.behind), (Some(1), Some(0)));
        assert_eq!(
            (regular.staged, regular.unstaged, regular.untracked),
            (1, 1, 1)
        );
        assert!(regular.dirty);
        assert!(worktree.detached);
        assert!(!worktree.dirty);
        assert_eq!(fs::read(main.join(".git/index")).unwrap(), index);
    }

    #[test]
    fn status_never_runs_repository_clean_filters() {
        let fixture = tempfile::tempdir().unwrap();
        let path = fixture.path();
        git_fixture(path, &["init"]);
        fs::write(path.join(".gitattributes"), "tracked filter=fixture\n").unwrap();
        fs::write(path.join("tracked"), "initial").unwrap();
        git_fixture(path, &["add", "."]);
        git_fixture(path, &["commit", "-m", "initial"]);
        git_fixture(
            path,
            &["config", "filter.fixture.clean", "touch filter-ran; cat"],
        );
        fs::write(path.join("tracked"), "changed contents").unwrap();
        assert!(inspect(path).unwrap().dirty);
        assert!(!path.join("filter-ran").exists());
    }
}
