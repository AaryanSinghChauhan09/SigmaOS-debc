# SigmaOS-debc

debc-compatible display of the `.deb`/`.udeb` contents listed in a
`.changes` file — control info (`dpkg-deb -I`) and file listing
(`dpkg-deb -c`) for each binary package just built.

- **Category:** system / package tooling
- **Language:** Rust
- **Provides:** `debc`

Part of the [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS)
multi-repository component ecosystem.

## Behaviour

Mirrors the reference devscripts `debc` tool: discovers the `.changes`
file via `debian/changelog` (walking up the tree, honouring
`--check-dirname-level`/`--check-dirname-regex`, `.svn/deb-layout`,
`--debs-dir`, `--multi` multiarch resolution), filters by package name
or filename, and prints each package's `dpkg-deb -I`/`-c` output.
`--list-changes` and `--list-debs` provide the scriptable variants.
Reads `/etc/devscripts.conf` and `~/.devscripts` (`--no-conf` disables).
Delegates to `dpkg-deb` and `dpkg-architecture`, including their error
propagation and exit statuses.

## Verification

- `cargo build && cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check`
- Differential suite: stdout, stderr and exit status byte-identical to
  the reference `debc` across discovery, explicit `.changes`, filtering,
  `--list-*`, `--multi`, `--no-conf`, and all error paths.
