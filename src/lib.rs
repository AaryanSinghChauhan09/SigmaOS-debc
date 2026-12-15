//! `debc`-compatible tool: display the contents of the `.deb`/`.udeb`
//! file(s) listed in a `.changes` file (or the `.changes` file discovered
//! from the source tree), mirroring the reference devscripts tool.
//!
//! Fidelity target: byte-identical observable behaviour vs `debc` from
//! Debian `devscripts`.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

const PROG: &str = "debc";
const USAGE_HEAD: &str =
    "Usage: debc [options] [.changes file] [package ...]\nRun debc --help for more details\n";

const VERSION_BODY: &str = "This code is copyright 1999-2003, Julian Gilbey <jdg@debian.org>,\nall rights reserved.\nBased on original code by Christoph Lameter and James R. Van Zandt.\nThis program comes with ABSOLUTELY NO WARRANTY.\nYou are free to redistribute this code under the terms of\nthe GNU General Public License, version 2 or later.\n";

fn usage_c(conf_msg: &str) -> String {
    format!(
        "Usage: debc [options] [.changes file] [package ...]\n  Display the contents of the .deb or .udeb file(s) just created, as listed\n  in the generated .changes file or the .changes file specified.\n  If packages are listed, only display those specified packages\n  from the .changes file.  Options:\n    --no-conf or      Don't read devscripts config files;\n      --noconf          must be the first option given\n    -a<arch>          Search for changes file made for Debian build <arch>\n    -t<target>        Search for changes file made for GNU <target> arch\n    --debs-dir DIR    Look for the changes and debs files in DIR instead of\n                      the parent of the current package directory\n    --list-changes    only list the .changes file\n    --list-debs       only list the .deb files; don't display their contents\n    --multi           Search for multiarch .changes file made by dpkg-cross\n    --check-dirname-level N\n                      How much to check directory names:\n                      N=0   never\n                      N=1   only if program changes directory (default)\n                      N=2   always\n    --check-dirname-regex REGEX\n                      What constitutes a matching directory name; REGEX is\n                      a Perl regular expression; the string `PACKAGE' will\n                      be replaced by the package name; see manpage for details\n                      (default: 'PACKAGE(-.+)?')\n    --help            Show this message\n    --version         Show version and copyright information\n\nDefault settings modified by devscripts configuration files:\n{}\n",
        conf_msg
    )
}

#[derive(Default)]
struct Opts {
    help: bool,
    version: bool,
    a: Option<String>,
    t: Option<String>,
    debs_dir: Option<String>,
    multi: bool,
    upgrade: bool,
    level: Option<String>,
    regex: Option<String>,
    with_depends: bool,
    tool: Option<String>,
    noconf: bool,
    list_changes: bool,
    list_debs: bool,
    operands: Vec<String>,
}

struct LongOpt {
    name: &'static str,
    has_arg: bool,
    set: fn(&mut Opts, Option<String>),
}

fn long_opts() -> Vec<LongOpt> {
    vec![
        LongOpt {
            name: "help",
            has_arg: false,
            set: |o, _| o.help = true,
        },
        LongOpt {
            name: "version",
            has_arg: false,
            set: |o, _| o.version = true,
        },
        LongOpt {
            name: "a",
            has_arg: true,
            set: |o, v| o.a = v,
        },
        LongOpt {
            name: "t",
            has_arg: true,
            set: |o, v| o.t = v,
        },
        LongOpt {
            name: "debs-dir",
            has_arg: true,
            set: |o, v| o.debs_dir = v,
        },
        LongOpt {
            name: "multi",
            has_arg: false,
            set: |o, _| o.multi = true,
        },
        LongOpt {
            name: "upgrade",
            has_arg: false,
            set: |o, _| o.upgrade = true,
        },
        LongOpt {
            name: "check-dirname-level",
            has_arg: true,
            set: |o, v| o.level = v,
        },
        LongOpt {
            name: "check-dirname-regex",
            has_arg: true,
            set: |o, v| o.regex = v,
        },
        LongOpt {
            name: "with-depends",
            has_arg: false,
            set: |o, _| o.with_depends = true,
        },
        LongOpt {
            name: "tool",
            has_arg: true,
            set: |o, v| o.tool = v,
        },
        LongOpt {
            name: "noconf",
            has_arg: false,
            set: |o, _| o.noconf = true,
        },
        LongOpt {
            name: "no-conf",
            has_arg: false,
            set: |o, _| o.noconf = true,
        },
        LongOpt {
            name: "list-changes",
            has_arg: false,
            set: |o, _| o.list_changes = true,
        },
        LongOpt {
            name: "list-debs",
            has_arg: false,
            set: |o, _| o.list_debs = true,
        },
    ]
}

fn die(prog: &str, msg: &str) -> ! {
    die_code(prog, msg, 255)
}

/// Perl `die` exits with `$!` (errno), else `$? >> 8` (last child exit
/// status), else 255 — callers pass the appropriate code.
fn die_code(prog: &str, msg: &str, code: i32) -> ! {
    let _ = writeln!(io::stderr(), "{}: {}", prog, msg);
    std::process::exit(code);
}

fn errno_of(e: &io::Error) -> i32 {
    e.raw_os_error().unwrap_or(1)
}

fn usage_die() -> ! {
    eprint!("{}", USAGE_HEAD);
    std::process::exit(255);
}

fn get_err(msg: &str) -> ! {
    eprintln!("{}", msg);
    usage_die();
}

/// Getopt::Long `permute` emulation: options may appear anywhere; operands
/// keep their relative order.
fn parse_args(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts::default();
    let longs = long_opts();
    let mut i = 0;
    let mut no_more_opts = false;
    while i < args.len() {
        let arg = &args[i];
        if no_more_opts || arg == "-" || !arg.starts_with('-') {
            o.operands.push(arg.clone());
            i += 1;
            continue;
        }
        if arg == "--" {
            no_more_opts = true;
            i += 1;
            continue;
        }
        if let Some(long) = arg.strip_prefix("--") {
            let (name, inline_val) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (long, None),
            };
            let chosen = if let Some(exact) = longs.iter().find(|l| l.name == name) {
                Some(exact)
            } else {
                let matches: Vec<&LongOpt> =
                    longs.iter().filter(|l| l.name.starts_with(name)).collect();
                if matches.len() == 1 {
                    Some(matches[0])
                } else if matches.is_empty() {
                    None
                } else {
                    return Err(format!(
                        "Option {} is ambiguous ({})",
                        name,
                        matches
                            .iter()
                            .map(|m| m.name)
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
            };
            let opt = match chosen {
                Some(op) => op,
                None => return Err(format!("Unknown option: {}", name)),
            };
            let val = if opt.has_arg {
                match inline_val {
                    Some(v) => Some(v),
                    None => {
                        i += 1;
                        if i >= args.len() {
                            return Err(format!("Option {} requires an argument", opt.name));
                        }
                        Some(args[i].clone())
                    }
                }
            } else {
                if inline_val.is_some() {
                    return Err(format!("Option {} does not take an argument", opt.name));
                }
                None
            };
            (opt.set)(&mut o, val);
            i += 1;
            continue;
        }
        // short option cluster (bundling)
        let cluster = &arg[1..];
        let mut chars = cluster.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                'a' | 't' => {
                    let rest: String = chars.collect();
                    let val = if !rest.is_empty() {
                        rest.strip_prefix('=').unwrap_or(&rest).to_string()
                    } else {
                        i += 1;
                        if i >= args.len() {
                            return Err(format!("Option {} requires an argument", c));
                        }
                        args[i].clone()
                    };
                    if c == 'a' {
                        o.a = Some(val);
                    } else {
                        o.t = Some(val);
                    }
                    break;
                }
                'm' => o.multi = true,
                'u' => o.upgrade = true,
                _ => return Err(format!("Unknown option: {}", c)),
            }
        }
        i += 1;
    }
    Ok(o)
}

const CONF_VARS: [(&str, &str); 3] = [
    ("DEBRELEASE_DEBS_DIR", ".."),
    ("DEVSCRIPTS_CHECK_DIRNAME_LEVEL", "1"),
    ("DEVSCRIPTS_CHECK_DIRNAME_REGEX", "PACKAGE(-.+)?"),
];

/// Read /etc/devscripts.conf then ~/.devscripts for the three known vars;
/// returns (values, modified_conf_msg).
fn read_config() -> (HashMap<String, String>, String) {
    let mut vars: HashMap<String, String> = CONF_VARS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let mut files = vec![PathBuf::from("/etc/devscripts.conf")];
    if let Ok(home) = env::var("HOME") {
        files.push(PathBuf::from(home).join(".devscripts"));
    }
    for f in files {
        let Ok(text) = fs::read_to_string(&f) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some(eq) = line.find('=') else { continue };
            let name = line[..eq].trim().trim_start_matches("export ").trim();
            if !vars.contains_key(name) {
                continue;
            }
            let mut val = line[eq + 1..].trim().to_string();
            if val.len() >= 2
                && ((val.starts_with('"') && val.ends_with('"'))
                    || (val.starts_with('\'') && val.ends_with('\'')))
            {
                val = val[1..val.len() - 1].to_string();
            }
            vars.insert(name.to_string(), val);
        }
    }
    let mut changed: Vec<String> = CONF_VARS
        .iter()
        .filter(|(k, d)| vars.get(*k).map(|v| v.as_str()) != Some(*d))
        .map(|(k, _)| format!("  {}={}\n", k, vars.get(*k).unwrap()))
        .collect();
    changed.sort();
    let msg = if changed.is_empty() {
        "  (none)".to_string()
    } else {
        changed.concat()
    };
    (vars, msg)
}

/// Parse the first changelog entry header: `name (version) dist; urgency=…`.
/// Returns Err("name") when the package name is missing, Err("version")
/// when the version is missing.
fn parse_changelog(path: &Path) -> Result<(String, String), &'static str> {
    let text = fs::read_to_string(path).map_err(|_| "name")?;
    for line in text.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            // continuation of a previous entry: stop at first header only
            break;
        }
        let Some(open) = line.find('(') else {
            return Err("name");
        };
        let name = line[..open].trim().to_string();
        if name.is_empty() {
            return Err("name");
        }
        let Some(close_rel) = line[open + 1..].find(')') else {
            return Err("version");
        };
        let close = open + 1 + close_rel;
        let raw_version = line[open + 1..close].trim().to_string();
        if raw_version.is_empty() {
            return Err("version");
        }
        // strip epoch `\d+:`
        let version = match raw_version.split_once(':') {
            Some((e, rest)) if !e.is_empty() && e.chars().all(|c| c.is_ascii_digit()) => {
                rest.to_string()
            }
            _ => raw_version,
        };
        return Ok((name, version));
    }
    Err("name")
}

fn strip_os_err(e: &io::Error) -> String {
    let s = e.to_string();
    match s.rfind(" (os error") {
        Some(idx) => s[..idx].to_string(),
        None => s,
    }
}

fn cwd() -> PathBuf {
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn basename(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn basename_str(s: &str) -> String {
    basename(Path::new(s))
}

/// Perl dirname() for a plain path string.
fn dirname_str(p: &str) -> String {
    match p.rfind('/') {
        Some(0) => "/".to_string(),
        Some(i) => p[..i].to_string(),
        None => ".".to_string(),
    }
}

/// Faithful port of the debs-dir normalization:
/// `s%/+%/%` collapses only the FIRST run of slashes (a single slash is a
/// no-op); `s%(.)/$%$1%` strips one trailing slash when preceded by a char.
fn normalize_dir(d: &str) -> String {
    let b = d.as_bytes();
    let mut out = String::with_capacity(d.len());
    let mut i = 0;
    let mut first_run_done = false;
    while i < b.len() {
        if b[i] == b'/' && !first_run_done {
            while i < b.len() && b[i] == b'/' {
                i += 1;
            }
            out.push('/');
            first_run_done = true;
        } else {
            // copy one UTF-8 char
            let ch_len = utf8_len(b[i]);
            out.push_str(&d[i..i + ch_len]);
            i += ch_len;
        }
    }
    if out.len() >= 2 && out.ends_with('/') {
        out.pop();
    }
    out
}

fn utf8_len(b: u8) -> usize {
    if b < 0x80 {
        1
    } else if b < 0xE0 {
        2
    } else if b < 0xF0 {
        3
    } else {
        4
    }
}

/// Extract .deb/.udeb filenames from the `Files:` field of a .changes
/// file. Dpkg::Control exposes only the first paragraph's fields, so
/// scanning stops at the first blank line — equivalent to
/// `split /\n/, $ctrl->{Files}` + `/ (\S*\.u?deb)$/`.
/// Returns None when the field is absent entirely (undef → split warning).
fn changes_debs(path: &Path) -> io::Result<Option<Vec<String>>> {
    let text = fs::read_to_string(path)?;
    let mut in_files = false;
    let mut seen_files = false;
    let mut out = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            break; // end of first paragraph
        }
        if !line.starts_with(' ') && !line.starts_with('\t') {
            in_files = line.starts_with("Files:");
            if in_files {
                seen_files = true;
            }
            continue;
        }
        if !in_files {
            continue;
        }
        let Some(last) = line.split_whitespace().last() else {
            continue;
        };
        // \S*\.u?deb$ — the last whitespace-separated token ends in .deb/.udeb
        if last.ends_with(".deb") || last.ends_with(".udeb") {
            out.push(last.to_string());
        }
    }
    Ok(if seen_files { Some(out) } else { None })
}

/// `Package:` field of a .deb via `dpkg-deb -f` (open '-|', parse control).
/// Returns (package, child_exit_code_or_-1_if_spawn_failed).
fn deb_package(deb: &str) -> (Option<String>, i32) {
    let out = match Command::new("dpkg-deb").args(["-f", deb]).output() {
        Ok(o) => o,
        Err(_) => return (None, -1),
    };
    let code = out.status.code().unwrap_or(1);
    if !out.status.success() {
        return (None, code);
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("Package:") {
            return (Some(v.trim().to_string()), code);
        }
    }
    (None, code)
}

/// Runs `dpkg-architecture [-aA] [-tT] -qDEB_HOST_ARCH` like the reference
/// tool's backticks: stdout captured, stderr inherited. Err carries the
/// child's exit status (used by `die` via `$? >> 8`).
fn target_arch(a: Option<&str>, t: Option<&str>) -> Result<String, i32> {
    let mut cmd = Command::new("dpkg-architecture");
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::inherit());
    if let Some(a) = a {
        cmd.arg(format!("-a{}", a));
    }
    if let Some(t) = t {
        cmd.arg(format!("-t{}", t));
    }
    cmd.arg("-qDEB_HOST_ARCH");
    let out = match cmd.output() {
        Ok(o) => o,
        Err(_) => return Err(1),
    };
    let code = out.status.code().unwrap_or(1);
    if !out.status.success() {
        return Err(code);
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        Err(code)
    } else {
        Ok(s)
    }
}

fn devscripts_version() -> String {
    if let Ok(o) = Command::new("dpkg-query")
        .args(["-W", "-f=${Version}", "devscripts"])
        .output()
    {
        if o.status.success() {
            let v = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !v.is_empty() {
                return v;
            }
        }
    }
    "2.23.7ubuntu0.2".to_string()
}

/// Minimal glob for `prefix*mid*suffix` patterns (the --multi changes glob).
fn glob_match_simple(pat: &str, name: &str) -> bool {
    let parts: Vec<&str> = pat.split('*').collect();
    if parts.len() == 2 {
        let (pre, suf) = (parts[0], parts[1]);
        return name.starts_with(pre) && name.ends_with(suf) && name.len() >= pre.len() + suf.len();
    }
    if parts.len() == 3 {
        let (pre, mid, suf) = (parts[0], parts[1], parts[2]);
        if !name.starts_with(pre) || !name.ends_with(suf) {
            return false;
        }
        let inner = &name[pre.len()..name.len() - suf.len()];
        return inner.contains(mid);
    }
    pat == name
}

pub fn run(args: &[String]) -> i32 {
    let prog = env::args()
        .next()
        .and_then(|a| {
            Path::new(&a)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .map(|s| s.strip_suffix(".pl").unwrap_or(&s).to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| PROG.to_string());

    // --no-conf/--noconf only acceptable as the first command-line option.
    let mut argv: Vec<String> = args.to_vec();
    let (conf_msg, config_vars, config_loaded) =
        if !argv.is_empty() && (argv[0] == "--no-conf" || argv[0] == "--noconf") {
            argv.remove(0);
            (
                "  (no configuration files read)".to_string(),
                HashMap::new(),
                false,
            )
        } else {
            let (vars, msg) = read_config();
            (msg, vars, true)
        };

    let opts = match parse_args(&argv) {
        Ok(o) => o,
        Err(e) => get_err(&e),
    };
    if opts.help {
        print!("{}", usage_c(&conf_msg));
        return 0;
    }
    if opts.version {
        println!(
            "This is {}, from the Debian devscripts package, version {}",
            prog,
            devscripts_version()
        );
        print!("{}", VERSION_BODY);
        return 0;
    }
    if opts.noconf {
        die(
            &prog,
            "--no-conf is only acceptable as the first command-line option!",
        );
    }

    // Under --no-conf these stay undefined (Perl undef), reproducing the
    // reference tool's uninitialized-value behaviour in discovery mode.
    let mut check_level: Option<u8> = if config_loaded {
        Some(
            config_vars
                .get("DEVSCRIPTS_CHECK_DIRNAME_LEVEL")
                .and_then(|v| v.parse().ok())
                .filter(|v| *v <= 2)
                .unwrap_or(1),
        )
    } else {
        None
    };
    let mut check_regex: Option<String> = if config_loaded {
        Some(
            config_vars
                .get("DEVSCRIPTS_CHECK_DIRNAME_REGEX")
                .cloned()
                .unwrap_or_else(|| "PACKAGE(-.+)?".to_string()),
        )
    } else {
        None
    };

    if let Some(l) = &opts.level {
        match l.as_str() {
            "0" | "1" | "2" => check_level = Some(l.parse().unwrap()),
            _ => die(
                &prog,
                "unrecognised --check-dirname-level value (allowed are 0,1,2)",
            ),
        }
    }
    if let Some(r) = &opts.regex {
        check_regex = Some(r.clone());
    }

    // Is a .changes file listed on the command line?
    let mut operands = opts.operands.clone();
    let mut changes: Option<String> = None;
    if !operands.is_empty() && operands[0].ends_with(".changes") {
        changes = Some(operands.remove(0));
    }
    let pkgs: Vec<String> = operands;

    // Need to determine $arch in any event
    let arch = match target_arch(opts.a.as_deref(), opts.t.as_deref()) {
        Ok(a) => a,
        Err(code) => die_code(&prog, "unable to determine target architecture.", code),
    };

    let mut chdir_happened = false;
    // $debsdir is undef under --no-conf without --debs-dir.
    let mut debs_dir: Option<String> = if config_loaded {
        Some(
            config_vars
                .get("DEBRELEASE_DEBS_DIR")
                .cloned()
                .unwrap_or_else(|| "..".to_string()),
        )
    } else {
        None
    };
    let mut mchanges = String::new();

    if changes.is_none() {
        if let Some(d) = &opts.debs_dir {
            let norm = normalize_dir(d);
            if !Path::new(&norm).is_dir() {
                let code = fs::metadata(&norm).err().map(|e| errno_of(&e)).unwrap_or(0);
                die_code(
                    &prog,
                    &format!("--debs-dir directory {} does not exist!", norm),
                    if code == 0 { 255 } else { code },
                );
            }
            debs_dir = Some(norm);
        }
        let debs_dir_val = match &debs_dir {
            Some(d) => d.clone(),
            None => {
                // Perl: -d on undef warns, then die with undef warning.
                let argv0 = env::args().next().unwrap_or_else(|| prog.clone());
                eprintln!(
                    "Use of uninitialized value $debsdir in -d at {} line 262.",
                    argv0
                );
                eprintln!(
                    "Use of uninitialized value $debsdir_warning in concatenation (.) or string at {} line 263.",
                    argv0
                );
                die_code(&prog, "", 2);
            }
        };
        if !Path::new(&debs_dir_val).is_dir() {
            let msg = if opts.debs_dir.is_some() {
                format!("--debs-dir directory {} does not exist!", debs_dir_val)
            } else {
                format!(
                    "config file specified DEBRELEASE_DEBS_DIR directory {} does not exist!",
                    debs_dir_val
                )
            };
            let code = fs::metadata(&debs_dir_val)
                .err()
                .map(|e| errno_of(&e))
                .unwrap_or(0);
            die_code(&prog, &msg, if code == 0 { 255 } else { code });
        }
        let mut debs_dir = debs_dir_val;

        // Look for .changes file via debian/changelog, walking up.
        loop {
            if Path::new("debian/changelog").is_file() {
                break;
            }
            chdir_happened = true;
            if let Err(e) = env::set_current_dir("..") {
                die_code(
                    &prog,
                    &format!("can't chdir ..: {}", strip_os_err(&e)),
                    errno_of(&e),
                );
            }
            if cwd() == Path::new("/") {
                eprintln!("{}: cannot find readable debian/changelog anywhere!", prog);
                eprintln!("Are you in the source code tree?");
                return 255;
            }
        }

        // .svn/deb-layout buildArea override (svn-buildpackage trees)
        if opts.debs_dir.is_none() && Path::new(".svn/deb-layout").is_file() {
            if let Ok(text) = fs::read_to_string(".svn/deb-layout") {
                for line in text.lines() {
                    if let Some(v) = line.strip_prefix("buildArea=") {
                        let v = v.trim();
                        if Path::new(v).is_dir() {
                            debs_dir = v.to_string();
                        }
                    }
                }
            }
        }

        let (source, sversion) = match parse_changelog(Path::new("debian/changelog")) {
            Ok(v) => v,
            Err("version") => die(&prog, "no package version in changelog!"),
            Err(_) => die(&prog, "no package name in changelog!"),
        };

        // Is the directory name acceptable?
        if matches!(check_level, Some(2)) || (check_level == Some(1) && chdir_happened) {
            let check_regex = check_regex.clone().unwrap_or_default();
            let re = check_regex.replace("PACKAGE", &regex::escape(&source));
            let target = if re.contains('/') {
                cwd().to_string_lossy().into_owned()
            } else {
                basename(&cwd())
            };
            let ok = regex::Regex::new(&format!("^{}$", re))
                .map(|r| r.is_match(&target))
                .unwrap_or(false);
            if !ok {
                let pwd = cwd().to_string_lossy().into_owned();
                eprintln!(
                    "{}: found debian/changelog for package {} in the directory",
                    prog, source
                );
                eprintln!("  {}", pwd);
                eprintln!(
                    "but this directory name does not match the package name according to the"
                );
                eprintln!("regex  {}.", check_regex);
                eprintln!();
                eprintln!(
                    "To run {} on this package, see the --check-dirname-level and",
                    prog
                );
                eprintln!(
                    "--check-dirname-regex options; run {} --help for more info.",
                    prog
                );
                return 255;
            }
        }

        let pva = format!("{}_{}_{}", source, sversion, arch);
        let mut ch = format!("{}/{}.changes", debs_dir, pva);

        if !Path::new(&ch).exists() && Path::new("../build-area").is_dir() {
            // Try out default svn-buildpackage structure in case
            // we were going to fail anyway...
            ch = format!("../build-area/{}.changes", pva);
        }

        if opts.multi {
            let dir_path = Path::new(&debs_dir);
            let mut cands: Vec<String> = fs::read_dir(dir_path)
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .filter(|n| {
                            glob_match_simple(&format!("{}_{}_*+*.changes", source, sversion), n)
                        })
                        .filter(|n| {
                            let re = format!(r"[_+]{}[\.+]", regex::escape(&arch));
                            regex::Regex::new(&re)
                                .map(|r| r.is_match(n))
                                .unwrap_or(false)
                        })
                        .collect()
                })
                .unwrap_or_default();
            cands.sort();
            mchanges = if let Some(first) = cands.into_iter().next() {
                format!("{}/{}", debs_dir, first)
            } else {
                let mc = format!("{}/{}_{}_multi.changes", debs_dir, source, sversion);
                if Path::new(&mc).is_file() {
                    mc
                } else {
                    String::new()
                }
            };
        }
        changes = Some(ch);
    }

    let changes_path = changes.unwrap();
    if opts.list_changes {
        println!("{}", changes_path);
        return 0;
    }

    // chdir to the .changes file's directory; work with its basename
    let dir = dirname_str(&changes_path);
    if let Err(e) = env::set_current_dir(&dir) {
        die_code(
            &prog,
            &format!(
                "can't chdir to {} directory: {}",
                changes_path,
                strip_os_err(&e)
            ),
            errno_of(&e),
        );
    }
    let changes_name = basename_str(&changes_path);
    if opts.multi {
        mchanges = basename_str(&mchanges);
    }

    let readable = |p: &str| !p.is_empty() && Path::new(p).exists();
    if !readable(&changes_name) || (opts.multi && !mchanges.is_empty() && !readable(&mchanges)) {
        // -r failure leaves errno set; die exits with it
        let code = fs::metadata(&changes_name)
            .err()
            .map(|e| errno_of(&e))
            .unwrap_or(2);
        if opts.multi && !mchanges.is_empty() {
            die_code(
                &prog,
                &format!("can't read {} or {}!", changes_name, mchanges),
                code,
            );
        }
        die_code(&prog, &format!("can't read {}!", changes_name), code);
    }

    let files_field = match changes_debs(Path::new(&changes_name)) {
        Ok(d) => d,
        Err(e) => die_code(
            &prog,
            &format!("can't read {}: {}", changes_name, strip_os_err(&e)),
            errno_of(&e),
        ),
    };
    let debs = match files_field {
        Some(d) => d,
        None => {
            // $ctrl->{Files} is undef → split warns, list is empty
            let argv0 = env::args().next().unwrap_or_else(|| prog.clone());
            eprintln!("Use of uninitialized value in split at {} line 369.", argv0);
            Vec::new()
        }
    };

    // every operand is a package filter key with a match count
    let mut counts: HashMap<String, usize> = pkgs.iter().map(|p| (p.clone(), 0usize)).collect();
    let mut selected: Vec<String> = Vec::new();
    // Tracks the last dpkg-deb -f child status for die's `$? >> 8` exit path.
    let mut last_child_code: Option<i32> = None;
    for deb in &debs {
        if pkgs.is_empty() {
            selected.push(deb.clone());
            continue;
        }
        let (pkg, child_code) = deb_package(deb);
        if child_code >= 0 {
            last_child_code = Some(child_code);
        }
        if let Some(p) = pkg {
            if counts.contains_key(&p) {
                selected.push(deb.clone());
                *counts.get_mut(&p).unwrap() += 1;
                continue;
            }
        }
        if counts.contains_key(deb) {
            selected.push(deb.clone());
            *counts.get_mut(deb).unwrap() += 1;
        }
    }

    if selected.is_empty() {
        // die exits with leftover $!: Dpkg::Control->load leaves errno 25 on
        // this platform; a spawned dpkg-deb -f clears $! so $? >> 8 applies
        // (0 for success → 255; the child's code on failure).
        let code = match last_child_code {
            Some(c) if c != 0 => c,
            Some(_) => 255,
            None => 25,
        };
        die_code(
            &prog,
            &format!(
                "no appropriate .debs found in the changes file {}!",
                changes_name
            ),
            code,
        );
    }

    for deb in &selected {
        if opts.list_debs {
            println!("{}/{}", cwd().to_string_lossy(), deb);
            continue;
        }
        println!("{}", deb);
        println!("{}", "-".repeat(deb.len()));
        match Command::new("dpkg-deb").args(["-I", deb]).status() {
            Ok(s) if s.success() => {}
            Ok(s) => die_code(
                &prog,
                &format!("dpkg-deb -I {} failed", deb),
                s.code().unwrap_or(1),
            ),
            Err(_) => die(&prog, &format!("dpkg-deb -I {} failed", deb)),
        }
        match Command::new("dpkg-deb").args(["-c", deb]).status() {
            Ok(s) if s.success() => {}
            Ok(s) => die_code(
                &prog,
                &format!("dpkg-deb -c {} failed", deb),
                s.code().unwrap_or(1),
            ),
            Err(_) => die(&prog, &format!("dpkg-deb -c {} failed", deb)),
        }
        println!();
    }

    // sanity-check warnings (stderr), in operand order
    for p in &pkgs {
        let n = counts.get(p).copied().unwrap_or(0);
        if n == 0 {
            eprintln!(
                "{}: package {} not found in {}, ignoring",
                prog, p, changes_name
            );
        } else if n > 1 {
            eprintln!(
                "{}: package {} found more than once in {}, installing all",
                prog, p, changes_name
            );
        }
    }

    0
}
