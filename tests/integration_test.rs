//! AAA integration tests for sigmaos-debc.
//!
//! Fixtures build real .deb files with `dpkg-deb --build` and exercise the
//! .changes discovery, filtering, and error paths. Tests requiring a source
//! tree run serially under a shared cwd lock because `run` changes directory.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

static CWD_LOCK: Mutex<()> = Mutex::new(());

fn have_dpkg_deb() -> bool {
    Command::new("dpkg-deb").arg("--version").output().is_ok()
}

fn have_dpkg_arch() -> bool {
    Command::new("dpkg-architecture")
        .arg("-qDEB_HOST_ARCH")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

struct Fixture {
    root: PathBuf,
    pkgdir: PathBuf,
    changes: PathBuf,
}

/// Builds: root/{pkgdir}/debian/changelog, root/*.changes, root/*.deb x2
static FIXTURE_SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn make_fixture() -> Fixture {
    let n = FIXTURE_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("debc-test-{}-{}", std::process::id(), n));
    let _ = fs::remove_dir_all(&root);
    let pkgdir = root.join("testpkg-1.0");
    fs::create_dir_all(pkgdir.join("debian")).unwrap();
    fs::write(
        pkgdir.join("debian/changelog"),
        "testpkg (1.0-1) unstable; urgency=medium\n\n  * Initial release.\n\n -- A U Thor <a@b.c>  Mon, 01 Jan 2024 00:00:00 +0000\n",
    )
    .unwrap();

    for pkg in ["testpkg", "testpkg-data"] {
        let b = root.join(format!("build-{}", pkg));
        fs::create_dir_all(b.join("DEBIAN")).unwrap();
        fs::create_dir_all(b.join("usr/bin")).unwrap();
        fs::write(
            b.join("DEBIAN/control"),
            format!(
                "Package: {}\nVersion: 1.0-1\nArchitecture: amd64\nMaintainer: A U Thor <a@b.c>\nDescription: test {}\n",
                pkg, pkg
            ),
        )
        .unwrap();
        fs::write(b.join("usr/bin").join(pkg), "x\n").unwrap();
        let st = Command::new("dpkg-deb")
            .args(["--build", "-Zgzip"])
            .arg(&b)
            .arg(root.join(format!("{}_1.0-1_amd64.deb", pkg)))
            .status()
            .unwrap();
        assert!(st.success());
    }

    let changes = root.join("testpkg_1.0-1_amd64.changes");
    fs::write(
        &changes,
        "Format: 1.8\nSource: testpkg\nVersion: 1.0-1\nFiles:\n aaa 1 main debs testpkg_1.0-1_amd64.deb\n bbb 2 main debs testpkg-data_1.0-1_amd64.deb\n",
    )
    .unwrap();

    Fixture {
        root,
        pkgdir,
        changes,
    }
}

fn with_cwd<T>(dir: &Path, f: impl FnOnce() -> T) -> T {
    let _g = CWD_LOCK.lock().unwrap();
    let old = std::env::current_dir().unwrap();
    std::env::set_current_dir(dir).unwrap();
    let r = f();
    std::env::set_current_dir(old).unwrap();
    r
}

/// Captures stdout+stderr of debc::run by spawning the library in-process is
/// not possible; instead we test via the compiled binary when available,
/// falling back to direct logic checks.
fn debc_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_debc"))
}

fn run_debc(dir: &Path, args: &[&str]) -> (i32, String, String) {
    with_cwd(dir, || {
        let out = Command::new(debc_bin()).args(args).output().unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    })
}

#[test]
fn discovers_changes_from_source_tree() {
    if !have_dpkg_deb() || !have_dpkg_arch() {
        return;
    }
    let fx = make_fixture();
    // arrange: changes file at root (= ".." from pkgdir), debs alongside
    let (rc, out, err) = run_debc(&fx.pkgdir, &[]);
    assert_eq!(rc, 0, "stderr: {}", err);
    assert!(out.contains("testpkg_1.0-1_amd64.deb"), "out: {}", out);
    assert!(out.contains("testpkg-data_1.0-1_amd64.deb"), "out: {}", out);
    let _ = fs::remove_dir_all(&fx.root);
}

#[test]
fn list_changes_prints_path() {
    if !have_dpkg_deb() || !have_dpkg_arch() {
        return;
    }
    let fx = make_fixture();
    let (rc, out, _) = run_debc(&fx.pkgdir, &["--list-changes"]);
    assert_eq!(rc, 0);
    assert_eq!(out.trim(), "../testpkg_1.0-1_amd64.changes");
    let _ = fs::remove_dir_all(&fx.root);
}

#[test]
fn list_debs_prints_absolute_paths() {
    if !have_dpkg_deb() || !have_dpkg_arch() {
        return;
    }
    let fx = make_fixture();
    let (rc, out, _) = run_debc(&fx.pkgdir, &["--list-debs"]);
    assert_eq!(rc, 0);
    assert!(out.contains(&format!("{}/testpkg_1.0-1_amd64.deb", fx.root.display())));
    let _ = fs::remove_dir_all(&fx.root);
}

#[test]
fn explicit_changes_file_and_package_filter() {
    if !have_dpkg_deb() || !have_dpkg_arch() {
        return;
    }
    let fx = make_fixture();
    let ch = fx.changes.to_str().unwrap().to_string();
    let (rc, out, err) = run_debc(&fx.root, &[&ch, "testpkg-data"]);
    assert_eq!(rc, 0, "stderr: {}", err);
    assert!(out.contains("testpkg-data_1.0-1_amd64.deb"));
    assert!(!out.contains("\ntestpkg_1.0-1_amd64.deb\n"));
    let _ = fs::remove_dir_all(&fx.root);
}

#[test]
fn unknown_package_warns_on_stderr() {
    if !have_dpkg_deb() || !have_dpkg_arch() {
        return;
    }
    let fx = make_fixture();
    let ch = fx.changes.to_str().unwrap().to_string();
    let (rc, out, err) = run_debc(&fx.root, &[&ch, "testpkg", "nosuchpkg"]);
    assert_eq!(rc, 0, "err: {}", err);
    assert!(out.contains("testpkg_1.0-1_amd64.deb"));
    assert!(err.contains("package nosuchpkg not found"), "err: {}", err);
    let _ = fs::remove_dir_all(&fx.root);
}

#[test]
fn missing_changes_file_exits_with_errno() {
    if !have_dpkg_arch() {
        return;
    }
    let fx = make_fixture();
    let (rc, _, err) = run_debc(&fx.root, &["missing.changes"]);
    assert_eq!(rc, 2, "err: {}", err);
    assert!(err.contains("can't read missing.changes!"));
    let _ = fs::remove_dir_all(&fx.root);
}

#[test]
fn unknown_option_is_usage_error() {
    if !have_dpkg_arch() {
        return;
    }
    let (rc, _, err) = run_debc(Path::new("/tmp"), &["--bogus"]);
    assert_eq!(rc, 255);
    assert!(err.contains("Unknown option: bogus"));
}

#[test]
fn help_exits_zero() {
    let (rc, out, _) = run_debc(Path::new("/tmp"), &["--help"]);
    assert_eq!(rc, 0);
    assert!(out.contains("Usage: debc"));
}
