//! `cargo xtask release [--upload] [--publish] [--notes FILE] [--native]`: a GitHub release of this tree's version,
//! `v<version>` (the root `Cargo.toml`), built on this machine and uploaded with the GitHub CLI (`gh`, logged in with
//! `gh auth login`). Each platform adds what only it can build:
//!
//! | Run on | Builds | Uploads |
//! |---|---|---|
//! | Linux | the firmware (`dist`), the `.deb`, the `.rpm` and the Windows installer | all of them, `SHA256SUMS-linux.txt` |
//! | macOS | the `.dmg`, with the firmware files the release already has (or, before there is one, its own `dist`) | the `.dmg`, `SHA256SUMS-macos.txt` |
//!
//! Without a Mac at hand, GitHub's macOS runner is the Mac: the workflow *macOS* (`.github/workflows/macos.yml`), started
//! by hand with *release* ticked on the commit of the draft release, runs `cargo xtask release --upload` there.
//!
//! Every installer carries the firmware (`package::FIRMWARE`), so no download needs a second one; on a Mac the
//! release's own files go into the `.dmg`, so that every package holds the same bytes as the release's firmware files.
//!
//! - Without `--upload`: builds into `dist/release/v<version>/` and stops (also with uncommitted changes).
//! - `--upload`: needs a clean tree whose commit is on GitHub. The first upload (from Linux) makes a **draft**
//!   release for that commit; later ones (the Mac's) add to it, if it is for the same commit. `--clobber` replaces
//!   files of the same name.
//! - `--publish`: makes the draft public once the firmware and the Linux and Windows packages are there (without a
//!   `.dmg` it says so); GitHub then makes the tag. Alone, it only publishes.
//! - `--notes FILE`: the release notes (Markdown) for a new release; else a list of the files.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};

use crate::package::{self, FIRMWARE, Options, PACKAGE, VERSION, output, run, tool};

/// The files a release needs before it is published (the `.dmg` is wanted, but not yet required: no Mac to build it).
fn required() -> Vec<String> {
    let mut files: Vec<String> = FIRMWARE.iter().map(|f| f.to_string()).collect();
    files.extend(linux_packages());
    files.push("SHA256SUMS-linux.txt".into());
    files
}

fn linux_packages() -> [String; 3] {
    [
        format!("{PACKAGE}_{VERSION}_amd64.deb"),
        format!("{PACKAGE}-{VERSION}-1.x86_64.rpm"),
        format!("OpenDynKVM-Setup-{VERSION}.exe"),
    ]
}

fn dmg() -> String {
    format!("OpenDynKVM-{VERSION}.dmg")
}

/// A release on GitHub: draft or not, the commit it is for, its files.
struct Remote {
    draft: bool,
    commit: String,
    assets: Vec<String>,
}

fn gh(root: &Path) -> Command {
    let mut cmd = Command::new("gh");
    cmd.current_dir(root);
    cmd
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    Ok(output(Command::new("git").current_dir(root).args(args))?.trim().to_string())
}

/// The release `tag` on GitHub, if there is one.
fn remote(root: &Path, tag: &str) -> Result<Option<Remote>> {
    let out = gh(root).args(["release", "view", tag, "--json", "isDraft,targetCommitish,assets"]).output()?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        ensure!(err.contains("not found"), "gh release view {tag}: {err}");
        return Ok(None);
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let draft = v["isDraft"].as_bool().unwrap_or(false);
    let target = v["targetCommitish"].as_str().unwrap_or_default().to_string();
    // A draft keeps the commit it was made for; a published release has its tag (an annotated one peels to `^{}`).
    let commit = if target.len() == 40 && target.chars().all(|c| c.is_ascii_hexdigit()) {
        target
    } else {
        let refs = git(root, &["ls-remote", "origin", &format!("refs/tags/{tag}"), &format!("refs/tags/{tag}^{{}}")])?;
        let mut lines: Vec<&str> = refs.lines().collect();
        lines.sort_by_key(|l| !l.ends_with("^{}"));
        lines.first().and_then(|l| l.split_whitespace().next()).context("the release has no tag on GitHub")?.to_string()
    };
    let assets = v["assets"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str()).map(String::from);
    Ok(Some(Remote { draft, commit, assets: assets.collect() }))
}

/// Ready to upload: `gh` logged in, nothing uncommitted, and this commit on GitHub. Returns the commit.
fn preflight(root: &Path) -> Result<String> {
    ensure!(tool("gh").is_some(), "the GitHub CLI is missing (Fedora: dnf install gh; macOS: brew install gh)");
    ensure!(gh(root).args(["auth", "status"]).output()?.status.success(), "gh is not logged in: gh auth login");
    let dirty = git(root, &["status", "--porcelain", "--untracked-files=no"])?;
    ensure!(dirty.is_empty(), "uncommitted changes: a release is built from a commit\n{dirty}");
    run(Command::new("git").current_dir(root).args(["fetch", "--quiet", "origin"]))?;
    let head = git(root, &["rev-parse", "HEAD"])?;
    let on_github = git(root, &["branch", "--remotes", "--contains", &head])?;
    ensure!(!on_github.is_empty(), "commit {} is not pushed to GitHub yet", &head[..12]);
    Ok(head)
}

fn sha256sums(dir: &Path, files: &[String], name: &str) -> Result<String> {
    let mut sums = String::new();
    for f in files {
        let hash = Sha256::digest(fs::read(dir.join(f))?);
        sums += &format!("{}  {f}\n", hash.iter().map(|b| format!("{b:02x}")).collect::<String>());
    }
    fs::write(dir.join(name), sums)?;
    Ok(name.to_string())
}

fn default_notes(path: &Path) -> Result<()> {
    let notes = format!(
        "OpenDynKVM host software {VERSION}. Every installer includes the matching firmware, which the app installs \
         on the KVM; the firmware files below are for flashing by hand.\n\n\
         | File | For |\n|---|---|\n\
         | `OpenDynKVM-Setup-{VERSION}.exe` | Windows 10 and 11 |\n\
         | `OpenDynKVM-{VERSION}.dmg` | macOS 11 and later (not signed by a developer: open it with *Open* from its \
         context menu the first time) |\n\
         | `{PACKAGE}_{VERSION}_amd64.deb` | Debian 12 and later, Ubuntu 22.04 and later |\n\
         | `{PACKAGE}-{VERSION}-1.x86_64.rpm` | Fedora, openSUSE |\n\
         | `kvm-rp2354.bin` | `odkvmctl update kvm-rp2354.bin` |\n\
         | `kvm-rp2354.uf2` | Copy onto the `RP2350` drive of a board with the partition table |\n\
         | `kvm-first.uf2` | Copy onto the `RP2350` drive of a blank board |\n\
         | `kvm-module-*.bin` | The wireless module's firmware, as the host software sends it |\n\
         | `SHA256SUMS-*.txt` | Checksums |\n"
    );
    fs::write(path, notes)?;
    Ok(())
}

fn publish(root: &Path, tag: &str) -> Result<()> {
    let r =
        remote(root, tag)?.with_context(|| format!("there is no release {tag} yet: cargo xtask release --upload"))?;
    if !r.draft {
        println!("{tag} is already published");
        return Ok(());
    }
    let missing: Vec<String> = required().into_iter().filter(|f| !r.assets.contains(f)).collect();
    ensure!(missing.is_empty(), "{tag} lacks {}: upload from Linux first", missing.join(", "));
    if !r.assets.contains(&dmg()) {
        println!("warning: {tag} has no macOS disk image; a Mac can add it later with --upload");
    }
    run(gh(root).args(["release", "edit", tag, "--draft=false", "--latest"]))?;
    println!("published {tag} (git fetch --tags fetches the tag GitHub made)");
    Ok(())
}

pub fn release(root: &Path, args: &[&str]) -> Result<()> {
    let (mut upload, mut publish_it, mut native, mut notes) = (false, false, false, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match *a {
            "--upload" => upload = true,
            "--publish" => publish_it = true,
            "--native" => native = true,
            "--notes" => notes = Some(PathBuf::from(it.next().context("--notes needs a file")?)),
            other => bail!("unknown option {other}"),
        }
    }
    let tag = format!("v{VERSION}");
    if publish_it && !upload {
        ensure!(tool("gh").is_some(), "the GitHub CLI is missing (Fedora: dnf install gh; macOS: brew install gh)");
        return publish(root, &tag);
    }
    let mac = cfg!(target_os = "macos");
    let head = if upload { Some(preflight(root)?) } else { None };
    let existing = if tool("gh").is_some() { remote(root, &tag).ok().flatten() } else { None };
    if let (Some(head), Some(r)) = (&head, &existing) {
        ensure!(
            r.commit == *head,
            "release {tag} is for commit {}, this is {}: check that commit out, or raise the version",
            &r.commit[..12.min(r.commit.len())],
            &head[..12]
        );
    }
    ensure!(!(upload && mac && existing.is_none()), "no release {tag} yet: upload from Linux first (the firmware)");

    let out = root.join("dist/release").join(&tag);
    if out.exists() {
        fs::remove_dir_all(&out)?;
    }
    fs::create_dir_all(&out)?;
    let opt = Options { out: out.clone(), native, macos: mac };

    let assets: Vec<String> = if mac {
        // The release's firmware into the .dmg; only without a release, this Mac's own.
        let have = existing.as_ref().is_some_and(|r| FIRMWARE.iter().all(|f| r.assets.iter().any(|a| a == f)));
        if have {
            let mut cmd = gh(root);
            cmd.args(["release", "download", &tag, "--dir"]).arg(&out);
            for f in FIRMWARE {
                cmd.args(["--pattern", f]);
            }
            run(&mut cmd)?;
            println!("firmware: the files of release {tag}");
        } else {
            println!("firmware: built here (release {tag} has none yet)");
            crate::dist(&out)?;
        }
        package::macos(root, &opt)?;
        let files = vec![dmg()];
        let sums = sha256sums(&out, &files, "SHA256SUMS-macos.txt")?;
        files.into_iter().chain([sums]).collect()
    } else {
        crate::dist(&out)?;
        package::package(root, &opt)?;
        for p in linux_packages() {
            ensure!(out.join(&p).exists(), "{p} was not built: a release needs rpmbuild and makensis (see above)");
        }
        let mut files: Vec<String> = fs::read_dir(&out)?
            .flatten()
            .filter(|e| e.path().is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        files.sort();
        let sums = sha256sums(&out, &files, "SHA256SUMS-linux.txt")?;
        files.into_iter().chain([sums]).collect()
    };
    let _ = fs::remove_dir_all(out.join("stage"));
    println!("\nrelease {tag} in {}:", out.display());
    for f in &assets {
        println!("  {f}");
    }
    let Some(head) = head else {
        println!("\nnot uploaded (--upload uploads them)");
        return Ok(());
    };

    let paths: Vec<PathBuf> = assets.iter().map(|f| out.join(f)).collect();
    if existing.is_none() {
        let notes = match notes {
            Some(n) => n,
            None => {
                let n = root.join("dist/release").join(format!("{tag}-notes.md"));
                default_notes(&n)?;
                n
            }
        };
        run(gh(root)
            .args(["release", "create", &tag, "--draft", "--target", &head])
            .args(["--title", &format!("OpenDynKVM {VERSION}"), "--notes-file"])
            .arg(&notes)
            .args(&paths))?;
        println!("draft release {tag} made for {}", &head[..12]);
    } else {
        run(gh(root).args(["release", "upload", &tag, "--clobber"]).args(&paths))?;
        println!("uploaded to release {tag}");
    }
    if publish_it {
        publish(root, &tag)?;
    } else {
        println!("cargo xtask release --publish makes it public");
    }
    Ok(())
}
