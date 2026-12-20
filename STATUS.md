# SigmaOS-debc — Current Working & Connection Status

## Component

- **Name:** SigmaOS-debc
- **Description:** debc-compatible display of .deb/.udeb contents from a .changes file
- **Manifest:** `COMPONENT.toml`
- **Agent rules:** `AGENTS.md`

## Working status

- Implementation: Rust crate (`src/lib.rs` + `src/main.rs`), real working code — no stubs.
- Verification gates: `cargo build`, `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.
- Differential verification: 35/35 cases byte-identical (stdout+stderr+exit status) to the reference devscripts `debc`, including `--no-conf` undef semantics, errno/child-status exit codes, and `--multi` resolution.
- Delegates to `dpkg-deb`/`dpkg-architecture` like the reference tool.

## Connections

- Contract `provides`: `debc`, `sigmaos-debc`.
- Sibling components: `SigmaOS-dpkg-deb`, `SigmaOS-dpkg-architecture`, `SigmaOS-debsums`, `SigmaOS-dpkg-parsechangelog`.
- Interconnect helper: `tools-sigmaos.sh` (`info|test|build|sync|deps|peers|link|status|check`).

## Debian-track readiness (agent guide)

This component ships as a `sigmaos-*` `.deb` in the `trixie-sigmaos` apt
overlay: `scripts/build-deb.sh` builds it, `tests/build-deb.sh` verifies
control fields/payload, and the `deb-lintian` CI job gates on lintian
errors. Open release gates before it is "ready to use" on installed
systems:

1. **Signed publish** — the `.deb` must be ingested into the
   `trixie-sigmaos` reprepro suite by `SigmaOS-pkgs-deb`
   (`publish-deb.sh`) with a maintainer-held GPG signing key
   (`SIGMAOS_DEB_SIGN_KEY` from CI secrets, never committed).
2. **Repo hosting** — the suite must be served over HTTPS and referenced
   via `SIGMAOS_DEB_REPO_URL` when building the Debian live image.
3. **Installed-system verification** — `apt install sigmaos-*` on a
   clean trixie system; `piuparts` install/upgrade and `autopkgtest`
   smoke (`--help`, exit codes) are still TODO in CI.
4. **Parity upkeep** — keep differential tests vs the reference tool
   current as Debian point releases land; bump `COMPONENT.toml`
   `next_milestone` when a gate flips.

