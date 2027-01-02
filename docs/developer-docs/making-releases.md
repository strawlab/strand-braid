# Making Releases

This document describes how to cut a release of `strand-braid`.

## What a release is

A `strand-braid` release is a set of **`.zip` files published to a
[GitHub Release](https://github.com/strawlab/strand-braid/releases)**, one per
supported platform:

- for each supported Debian or Ubuntu version, a `.zip` containing the
  `strand-braid` `.deb`, a `README.txt`, and the third-party license files;
- for Windows and for macOS, a portable `.zip` containing the programs
  themselves, the Pylon shim, a `README.txt`, and the third-party license
  files. There is no installer: the programs run from the unzipped folder.

Beside each `.zip` is a checksum file, `<name>.zip.sha256`, holding the
SHA-256 of the `.zip` in the format of `sha256sum` (see
[Checksum files](#checksum-files)).

The `strand-braid` bundle holds every shipped
binary (`strand-cam`, `braid`, `braid-run`, the `braidz` tools, the calibration
tools, the media utilities, etc.). The Windows and macOS zips hold the same set
of binaries as the `.deb`, with two exceptions that are only in the `.deb`:
`flydra-feature-detector-bench`, and the desktop integration (the application
menu entries and the `.braidz` file type).

## Independent crate releases

The [`braid-mvg` crate](https://crates.io/crates/braid-mvg) has its own version
and [changelog](../../geometry/braid-mvg/CHANGELOG.md). The
[release-plz workflow](../../.github/workflows/release-plz.yml) publishes it
to crates.io when its release PR merges into `main`. See
[`release-plz.toml`](../../release-plz.toml) for the packages managed this way.

The crate tag includes the package name, for example
[`braid-mvg/0.2.0`](https://github.com/strawlab/strand-braid/releases/tag/braid-mvg/0.2.0).
It leaves the GitHub **Latest** designation for the application release.
To publish the application bundles, tag the workspace version separately
using the procedure below.

## Platform status

| Platform | Artifact | Release status |
| :--- | :--- | :--- |
| Ubuntu (20.04 / 22.04 / 24.04 / 26.04) and Debian 13 | `.deb` inside a per-version `.zip` | **Published on tag** — fully automated. |
| Windows (x86_64) | portable `.zip` of unsigned `.exe` files | **Published on tag** — automated; unsigned (see below). Presented to users as **experimental**. |
| macOS (Apple Silicon) | portable `.zip` of unsigned binaries | **Published on tag** — automated; unsigned (see below). Presented to users as **experimental**. |

The three kinds of artifact are built by three separate workflows, each of which
runs on a tag push and attaches its own files to the same GitHub Release.

The Windows and macOS packages are called experimental in three places, which
should change together when that status does: the User Guide's
[`installation.md`](../user-docs/users-guide/src/installation.md), the
`README.txt` of each of the two zips, and the platform labels of the release
notes' **Downloads** table in
[`_packaging/update-release-downloads.sh`](../../_packaging/update-release-downloads.sh).

### Windows: portable .zip with the Pylon shim

The Windows workflow
([`build-strand-braid-windows.yml`](../../.github/workflows/build-strand-braid-windows.yml))
builds a portable `.zip` on pushes to `main`, on pull requests and when started
by hand, and, on tag pushes, publishes
`strand-braid-windows-x86_64-<version>.zip` to the GitHub Release.

The `.exe` files are **not code-signed**; the workflow has no signing step.

The programs are linked with the static Microsoft C runtime
(`-C target-feature=+crt-static` for the `x86_64-pc-windows-msvc` target in
[`.cargo/config.toml`](../../.cargo/config.toml)). Without it each `.exe` needs
`VCRUNTIME140.dll`, which is not part of Windows but comes with the "Microsoft
Visual C++ Redistributable", and does not start on a machine which lacks it.
The workflow runs
[`_packaging/check-windows-static-crt.py`](../../_packaging/check-windows-static-crt.py)
on every `.exe` to check that none imports a C runtime DLL. The Pylon shim is a
separate DLL built elsewhere and does still need the redistributable.

The Basler/Pylon backend loads the public Pylon C-ABI shim at runtime. The build
bundles `pylon-cabi-v2-windows-x86_64-pylon_26.11.2.dll` (hosted next to the
Linux `.so` under `https://strawlab.org/assets/libpylon-cabi/precompiled/`)
unconditionally, exactly as the `.deb` bundles the Linux shim. Windows DLLs do
not carry a `lib` prefix, so neither does this file name. The download is
checked against a SHA-256 pinned in the workflow.

The GitHub runner has no Pylon runtime, so the workflow cannot open a camera.
It checks what it can without one:

- the shim exports `pylon_shim_get_api` and reports the ABI generation the
  workspace's `pylon-shimload` expects;
- `strand-cam.exe`, run from the assembled folder, tries to load the bundled
  shim by its full path (the load then fails for want of the Pylon runtime).

A real test against a Pylon runtime on Windows has to be done by hand: install
Pylon 26.11.2, unzip the artifact, and run
`strand-cam.exe --camera-backend pylon --list-cameras` (set `PYLON_CAMEMU=1`
for an emulated camera).

**To update the Windows shim** (new Pylon version, new shim ABI generation, or
a rebuilt shim): build the DLL with `libpylon-cabi/Dockerfile.windows` in
[`pylon-shimload`](https://github.com/strawlab/pylon-shimload), host it under
the URL above, and update `PYLON_CABI_SHA256` in the workflow. If the file
name changes, also update `PYLON_CABI_SHIM` and `PYLON_CABI_URL`, plus the file
name in `_packaging/windows-installer-zip-readme.txt` and the User Guide's
`installation.md`.

The Linux and macOS shims are pinned in the same way. Their SHA-256 values are
in `.github/actions/package-strand-braid-deb/action.yml` and `.gitlab-ci.yml`
(Linux) and in `.github/workflows/build-strand-braid-macos.yml` (macOS). A
shim that is replaced under the same file name fails these builds until its
SHA-256 is updated.

A new Pylon version also goes into `PACKAGED_SHIM_PYLON_VERSION` in
[`camera/ci2-pylon/src/lib.rs`](../../camera/ci2-pylon/src/lib.rs), which
Strand Camera names when the shim cannot be loaded, and into the User Guide's
section "Installing Pylon". A test of `ci2-pylon` fails while these differ from
the shim in the `.deb`.

### The Pylon shim notice

Every package bundles a Pylon C-ABI shim, which is compiled against Basler's
pylon. Basler's pylon End-User License Agreement (`License.txt` in a pylon
installation, section 3.1.1) allows distributing such a "Derivative" on
conditions which include displaying a copyright notice for pylon and
explicitly excluding Basler, its affiliates and its suppliers from liability.

[`_packaging/PYLON-SHIM-NOTICE.txt`](../../_packaging/PYLON-SHIM-NOTICE.txt)
carries both. `gen-strand-braid-third-party-licenses.sh` copies it into the
`licenses` directory of every package, each packaging job fails if it is
missing, and the three `README.txt` files point to it. This is our reading of
the agreement, not legal advice, and it does not address the agreement's
other conditions (such as the terms the Derivative is licensed under).

Pylon itself must never be put into a package: the agreement does not permit
distributing it.

### macOS: portable, unsigned .zip (Apple Silicon)

The macOS workflow
([`build-strand-braid-macos.yml`](../../.github/workflows/build-strand-braid-macos.yml))
builds Apple-Silicon (`aarch64-apple-darwin`) binaries on a `macos-latest`
runner and, on tag pushes, publishes a portable `strand-braid-macos-aarch64-<version>.zip`
to the GitHub Release — mirroring the Windows workflow.

As on Windows, the build bundles the macOS Pylon C-ABI shim,
`libpylon-cabi-v2-macos-universal-pylon_26.11.2.dylib` (hosted next to the Linux
`.so` under `https://strawlab.org/assets/libpylon-cabi/precompiled/`)
unconditionally, exactly as the `.deb` bundles the Linux shim. The download is
checked against a SHA-256 pinned in the workflow.

The binaries are shipped **unsigned / un-notarized**. macOS Gatekeeper
quarantines downloaded binaries, so the bundled
[`_packaging/macos-installer-zip-readme.txt`](../../_packaging/macos-installer-zip-readme.txt)
documents the one-time `xattr -dr com.apple.quarantine <dir>` workaround. Adding
Developer-ID signing + notarization later (an Apple Developer account plus
signing secrets) would remove that friction.

Only Apple Silicon is built. The bundled shim is a universal library which
also serves Intel (`x86_64`) Macs, so an Intel build would need no other shim:
it would need its own build of the programs (on an Intel runner such as
`macos-15-intel`, or for the `x86_64-apple-darwin` target) and its own zip.

### Checksum files

Each packaging job runs
[`_packaging/write-sha256.sh`](../../_packaging/write-sha256.sh) on the `.zip`
it has just made and publishes the resulting `<name>.zip.sha256` with it. The
checksum is thus computed from the very file that is uploaded, on the machine
that built it. With both files in one directory, a download is checked with
`sha256sum -c <name>.zip.sha256` (on macOS, `shasum -a 256 -c`).

There is one checksum file per `.zip`, not one for the whole release, because
the three workflows publish independently of each other: a shared file would
have to be read, extended and uploaded again by each of them, and two doing so
at once would lose an entry.

## How automated is it?

The expensive part — building for every supported Debian-based distribution and
publishing the GitHub Release — is **fully automated**. Pushing the workspace
version tag starts the builds.

The GitHub Actions workflow
[`.github/workflows/build-strand-braid-deb.yml`](../../.github/workflows/build-strand-braid-deb.yml)
runs on pushes to `main`, on tag pushes, on pull requests and when started by
hand (`workflow_dispatch`); so do the Windows and macOS workflows. Pushes to
other branches do **not** build the packages, so changes made on a development
branch are first packaged when they reach `main` or when a workflow is started
by hand on the branch (Actions tab, "Run workflow"). On a **tag push** the
shared composite action
[`.github/actions/package-strand-braid-deb`](../../.github/actions/package-strand-braid-deb/action.yml)
additionally publishes the per-platform `.zip` to the GitHub Release (via
`softprops/action-gh-release`, gated on `github.ref_type == 'tag'`).

It builds for four Ubuntu versions and Debian 13:

| Platform | Codename | How it builds |
| :--- | :--- | :--- |
| Ubuntu 22.04 | jammy | native GitHub-hosted runner |
| Ubuntu 24.04 | noble | native GitHub-hosted runner |
| Ubuntu 20.04 | focal | inside an `ubuntu:focal` container |
| Ubuntu 26.04 | resolute | inside an `ubuntu:resolute` container |
| Debian 13 | trixie | inside a `debian:trixie` container |

The remaining work — bumping the version, refreshing `Cargo.lock`, rolling the
changelog, and tagging — is manual but assisted by a small script. The whole
process is the checklist below.

## Versioning model

The release version lives in **one place**: the `[workspace.package]` table in
the root [`Cargo.toml`](../../Cargo.toml):

```toml
[workspace.package]
version = "1.0.0-rc.3"
```

Every crate that participates in a release inherits it:

```toml
[package]
name = "braid"
version.workspace = true
```

Crates that are *not* part of a release simply keep their own `version = "..."`
and do not opt in, so the set of crates carrying `version.workspace = true` is
exactly the set that ships in a release.

The Debian package version comes from `CARGO_PKG_VERSION` of the
[`write-debian-changelog`](../../utils/write-debian-changelog) crate (which
inherits the workspace version), so bumping the one workspace version is exactly
what sets the version of the published `.deb`.

The release **tag name must equal that version, with no prefix** — e.g. the tag
`1.0.0-rc.3` for version `1.0.0-rc.3`. The tag names the published release `.zip`
files; the workspace version names the `.deb` inside them. To stop these from
drifting, the `.deb` packaging action and the Windows and macOS workflows each
verify `tag == workspace version` on tag builds and fail the build if they
disagree.

(Older tags in this repo such as `strand-cam/0.10.1` predate this whole-project
release scheme and are per-crate; new releases use the bare-version tag.)

## Release checklist

The example below cuts `1.0.0-rc.3`. Substitute your version throughout.

### 1. Start from a clean, up-to-date `main`

```
git switch main
git pull
git status   # should be clean
```

The repository is usually used with `jj` (colocated). The equivalent is:

```
jj git fetch
jj new main
jj status   # the working copy should be empty
```

If the release is cut from a development branch (such as `dec-dev`) which is
to become `main`, start from that branch instead and move `main` to the
release commit in step 5. `main` must be an ancestor of it, so that the move
is a fast-forward.

Decide the version number ([semver](https://semver.org/); release candidates use
the `-rc.N` suffix).

### 2. Bump the version

Set the release version in the `[workspace.package]` table of the root
[`Cargo.toml`](../../Cargo.toml):

```toml
[workspace.package]
version = "1.0.0-rc.3"
```

Every crate with `version.workspace = true` picks up the new version
automatically. Then refresh the lockfile's workspace entries:

```
cargo update --workspace
```

Use `--workspace` (not a bare `cargo update`, which would also bump external
dependencies and pull unrelated churn into the release commit).

### 3. Update the changelog

Edit [`CHANGELOG.md`](../../CHANGELOG.md):

- Rename the top `## unreleased` heading to `## 1.0.0-rc.3 - YYYY-MM-DD` (use the
  release date).
- Read through the entries and make sure they describe this release accurately.
  Compare them with the commits since the previous tag
  (`git log --no-merges <previous-tag>..`): user-visible changes are easily
  left out of the changelog when they are made.
- Start the section with a short `### Highlights` list of the headline
  changes. It is the first thing users read, and the source of the release
  notes (step 8).
- If a change alters a step of the Braid protocol paper (which describes
  1.0.0-rc.6), add it to the User's Guide page
  [Changes since the protocol paper](../user-docs/users-guide/src/protocol-paper-changes.md).

### 4. Build locally to sanity-check (recommended)

A full local build is the same one CI runs. At minimum confirm the workspace
still builds and the lockfile is consistent:

```
cargo check --workspace
```

Better, run all the checks of [`AGENTS.md`](../../AGENTS.md) (`cargo fmt
--check`, `cargo clippy --all-targets --workspace -- -D warnings`,
`workspace-docs --check` and `license-check`), which CI also runs.

To exercise the actual packaging end-to-end (requires the build dependencies
from [`building-for-development.md`](building-for-development.md) plus `trunk`),
you can reproduce what CI does — build the binaries, collect them into `build/`,
then `make -C _packaging`. Besides `trunk` this needs `debhelper`
(`dpkg-buildpackage`), `zip`, and `cargo-bundle-licenses`, which the action
installs with `cargo install cargo-bundle-licenses --locked`. Build from a
`git` checkout (e.g. `git worktree add --detach <dir> <commit>`), not a
secondary `jj` workspace, which has no `.git` from which the build could take
the git hash that tag builds are checked for. The authoritative recipe is the
composite action
[`.github/actions/package-strand-braid-deb/action.yml`](../../.github/actions/package-strand-braid-deb/action.yml);
the GitHub Release is built from exactly those steps, so a local rebuild is
optional.

### 5. Commit

```
git add -A
git commit -m "Release 1.0.0-rc.3"
```

### 6. Tag and push

Push the commit first, then the tag. **Pushing the tag is what triggers the
build and publishes the public GitHub Release** — do this only when you are
ready.

Pushing `main` starts the three packaging workflows on the release commit
(see [How automated is it?](#how-automated-is-it)). If the release brings
changes which have not been packaged on `main` before, wait until they pass
before pushing the tag: a tag whose build fails leaves a partial public
release, which then has to be removed (see
[Fixing a mistake](#fixing-a-mistake)).

```
git push origin main
# wait for the packaging workflows of main to pass
git tag 1.0.0-rc.3
git push origin 1.0.0-rc.3
```

With `jj`:

```
jj bookmark set main -r <release commit>
jj git push --bookmark main
# wait for the packaging workflows of main to pass
git tag 1.0.0-rc.3 <release commit>
git push origin 1.0.0-rc.3
```

### 7. Watch the build

Open the [Actions tab](https://github.com/strawlab/strand-braid/actions) and
confirm that the three packaging workflows pass for the tag:

- [Build strand-braid Debian packages](https://github.com/strawlab/strand-braid/actions/workflows/build-strand-braid-deb.yml)
  (five Linux jobs),
- [Build strand-braid Windows package](https://github.com/strawlab/strand-braid/actions/workflows/build-strand-braid-windows.yml),
- [Build strand-braid macOS package](https://github.com/strawlab/strand-braid/actions/workflows/build-strand-braid-macos.yml).

If the tag and workspace version disagree, the "Verify tag matches workspace
version" step of each fails early — fix the version (step 2), delete and
recreate the tag, and push again.

The workflows are independent: if one fails, the others still attach their
files, and the Release is then missing a platform until the failed workflow is
re-run.

On success a GitHub Release for the tag holds seven `.zip` assets, each with
its `.sha256` checksum file (fourteen files in all):

```
strand-braid-ubuntu-2004-1.0.0-rc.3.zip
strand-braid-ubuntu-2204-1.0.0-rc.3.zip
strand-braid-ubuntu-2404-1.0.0-rc.3.zip
strand-braid-ubuntu-2604-1.0.0-rc.3.zip
strand-braid-debian-trixie-1.0.0-rc.3.zip
strand-braid-windows-x86_64-1.0.0-rc.3.zip
strand-braid-macos-aarch64-1.0.0-rc.3.zip
```

### 8. Finalize the release notes

GitHub creates the Release as part of the first upload. Each of the three
packaging workflows ends with an `update-release-notes` job, which runs
[`_packaging/update-release-downloads.sh`](../../_packaging/update-release-downloads.sh)
to put a **Downloads** table at the top of the release body, so users see the
downloads without expanding the collapsed "Assets" section. The table has one
row per `.zip` attached to the Release at that moment, naming its platform and
linking its checksum file, with the Windows and macOS rows marked
experimental. It therefore gains rows as the workflows finish, and is complete
once the last of them has.

The table sits between `<!-- BEGIN DOWNLOAD TABLE -->` and
`<!-- END DOWNLOAD TABLE -->` markers; each run replaces it in place and leaves
anything below the markers untouched. The three jobs share a concurrency group
so that no two of them rewrite the release body at once.

To see the table without making a release, give the script a list of file
names:

```
printf '%s\n' strand-braid-ubuntu-2404-1.0.0.zip strand-braid-ubuntu-2404-1.0.0.zip.sha256 \
  | _packaging/update-release-downloads.sh table https://example.org/download
```

Edit the release to add human-readable release notes *below* the table (the
relevant `CHANGELOG.md` section is a good source) — leave the marker block
intact — and mark it as a pre-release for `-rc.N` versions.

### 9. Update https://version-check.strawlab.org/

In a step done outside this repository, but the files served from
https://version-check.strawlab.org/ need to be updated to reflect the new
release.

### 10. Prepare for future development

Add a fresh empty `## unreleased` section at the start of CHANGELOG.md for
future work.

## Fixing a mistake

A release is published by a tag, so an aborted or wrong release is undone by
removing the tag (and the GitHub Release, if one was created):

```
git push origin :refs/tags/1.0.0-rc.3   # delete the remote tag
git tag -d 1.0.0-rc.3                    # delete the local tag
```

Then delete the GitHub Release in the web UI, correct the problem, and start
over. Prefer a new version number over re-publishing the same one if anything was
already downloaded.

## Files involved

| File | Role |
| :--- | :--- |
| [`CHANGELOG.md`](../../CHANGELOG.md) | Human-facing change history. |
| [`.github/workflows/build-strand-braid-deb.yml`](../../.github/workflows/build-strand-braid-deb.yml) | Triggers the Debian and Ubuntu builds; publishes on tags. |
| [`.github/actions/package-strand-braid-deb/action.yml`](../../.github/actions/package-strand-braid-deb/action.yml) | The build/package/publish steps, plus the tag/version guard. |
| [`.github/workflows/build-strand-braid-windows.yml`](../../.github/workflows/build-strand-braid-windows.yml) | Builds the Windows `.zip`; publishes on tags. Has its own tag/version guard. |
| [`.github/workflows/build-strand-braid-macos.yml`](../../.github/workflows/build-strand-braid-macos.yml) | Builds the macOS `.zip`; publishes on tags. Has its own tag/version guard. |
| [`_packaging/deb-installer-zip-readme.txt`](../../_packaging/deb-installer-zip-readme.txt), [`windows-installer-zip-readme.txt`](../../_packaging/windows-installer-zip-readme.txt), [`macos-installer-zip-readme.txt`](../../_packaging/macos-installer-zip-readme.txt) | The `README.txt` of each platform's `.zip`. |
| [`_packaging/update-release-downloads.sh`](../../_packaging/update-release-downloads.sh) | Writes the **Downloads** table into the release notes; run at the end of each packaging workflow. |
| [`_packaging/write-sha256.sh`](../../_packaging/write-sha256.sh) | Writes the `.sha256` checksum file published beside each `.zip`. |
| [`_packaging/Makefile`](../../_packaging/Makefile) | Drives `dpkg-buildpackage` for the `strand-braid` package. |
| [`utils/write-debian-changelog`](../../utils/write-debian-changelog) | Emits `debian/changelog`; its `CARGO_PKG_VERSION` is the `.deb` version. |
