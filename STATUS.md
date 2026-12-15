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
