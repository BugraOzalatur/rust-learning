# Build, Release and Deployment

## Overview

Rust compiles to a native binary with no runtime to install. That makes deployment simple:
copy one file. The engineering work moves to the build: reproducibility, build time, binary size,
target platforms, container images and CI. This chapter covers each, with configurations used and
measured in this repository.

## Reproducible builds

| Practice | Why | Here |
|---|---|---|
| Commit `Cargo.lock` for binaries and workspaces | Same dependency versions everywhere | root and each standalone workspace |
| `--locked` in CI and Docker | Fail instead of silently re-resolving | every CI job, every Dockerfile |
| Pin the toolchain | Same compiler for everyone | `rust-toolchain.toml` (stable channel) + `rust-version` (MSRV 1.89, checked in CI) |
| Check the MSRV | `rust-version` is a promise to users | CI job `msrv` on 1.89 |

`rust-toolchain.toml` with `channel = "stable"` follows the latest stable release. Pin an exact
version (`channel = "1.100.1"`) for bit-for-bit reproducibility, and upgrade it deliberately.

## Release profiles and binary size

The workspace keeps the default `release` profile (plus line tables for usable backtraces and
profiles) and adds a size-optimized profile:

```toml
[profile.release]
debug = "line-tables-only"

[profile.release-small]
inherits = "release"
opt-level = "z"
lto = "fat"
codegen-units = 1
panic = "abort"
strip = "symbols"
```

Measured with rustc 1.100.1 on aarch64-apple-darwin (`stat`, bytes):

| Binary | `release` | `release-small` | Ratio |
|---|---:|---:|---:|
| `todo-cli` (clap, serde) | 1,276,136 | 469,760 | 37% |
| `dproc` (dataproc: clap, csv, serde_json) | 1,986,536 | 687,104 | 35% |

The `release-small` dproc binary was run (`dproc check`) after building. The full matrix of
individual settings and their costs is in [Performance: build profiles](../10-performance/README.md#build-profiles-measured-binary-size).
Size optimization usually costs speed, and `panic = "abort"` changes semantics (no unwinding, no
`catch_unwind`, no destructors on panic): measure, and decide per binary.

## Linking and runtime dependencies

A Rust binary statically links all Rust code and dynamically links the platform C library by
default:

| Target | Default C library linkage | Fully static option |
|---|---|---|
| `*-linux-gnu` | glibc, dynamic | not supported by glibc; use musl |
| `*-linux-musl` | musl, static | yes, by default |
| `*-apple-darwin` | libSystem, dynamic (always) | no |
| `*-pc-windows-msvc` | MSVC CRT, dynamic | `-C target-feature=+crt-static` |

`otool -L` on the macOS `dproc` binary lists only `libSystem` and `libiconv`. On Linux, check with
`ldd`. This matters for container base images: a glibc-linked binary needs a glibc image (here:
`distroless/cc`), a musl-static one runs on `scratch`. musl's allocator is notably slower for
allocation-heavy multi-threaded workloads (*widely reported; not measured here*). If you switch,
benchmark, and consider a different global allocator.

## Cross-compilation

Install the standard library for a target with `rustup target add <triple>` and build with
`--target`. Pure-Rust code then needs nothing else. What needs more: a **linker** for the target
and, for crates with C code (`cc`, `*-sys` crates), a **C cross toolchain**.

| Situation | Approach |
|---|---|
| No C dependencies, `no_std` or WASM | `rustup target add` + `cargo build --target` (verified here for `thumbv7em-none-eabihf` and `wasm32-unknown-unknown` by `scripts/verify-templates.sh`) |
| Linux targets from any host, with C dependencies | `cross` (prebuilt toolchain images, needs Docker) or `cargo-zigbuild` (Zig as the linker; can pin a glibc version) |
| Linux images on a Mac or for another CPU architecture | Build inside Docker: the builder stage compiles for the image's platform. `docker buildx build --platform linux/amd64,linux/arm64` builds both (emulated architectures are slow; cross-compiling in the builder is faster) |
| macOS or Windows binaries | Build on that OS in CI (GitHub runners); signing and notarization need the platform tools anyway |

The Docker builds in this repository ran on an Apple Silicon Mac and produced `linux/arm64`
images. **Not verified here:** amd64 images, `cross`, `cargo-zigbuild`, musl targets.

## Container images

The production apps use one pattern (`applications/rest-api/Dockerfile`):

```dockerfile
{{#include ../../applications/rest-api/Dockerfile}}
```

What each choice buys:

| Choice | Benefit |
|---|---|
| Multi-stage build | The runtime image has no compiler, sources or cargo registry |
| Dependency layer built against stub sources | Editing `src/` doesn't recompile dependencies: the slowest step stays cached |
| `--locked` | The image uses exactly the committed lockfile |
| `distroless/cc:nonroot` | glibc and libgcc only; no shell or package manager; runs as UID 65532 |
| A `healthcheck` subcommand in the binary | A health check without curl in the image; liveness only, so a database outage doesn't cause restart loops |
| `.dockerignore` with `.git/` and `target/` | Small build context, no history in the build |
| Migrations embedded at compile time (`sqlx::migrate!`) | The image is self-contained |

Measured results (VERIFICATION.md): rest-api image 23.3 MB, job-queue 23.8 MB; both run as non-root;
`docker history` showed no secrets. A shell-less image means debugging happens through logs,
metrics and `docker cp`, or the `:debug` variant of distroless with a busybox shell.

A real-world caveat: the stub-source trick breaks if `build.rs` or workspace members are added.
`cargo-chef` automates the dependency layer for complex workspaces.

## Configuration and secrets at deploy time

Configuration comes from flags and environment variables (clap with `env`), parsed and validated
once at startup into a typed `Config` (rest-api `config.rs`). A missing or invalid value stops the process with a clear message,
before it accepts traffic. Secrets arrive through the environment or mounted files from a secret
store, wrapped in a redacting type ([Security](../19-security/README.md#secrets)). `compose.yaml`
files in this repo hold only local placeholders.

## Process lifecycle

| Concern | Implementation in this repo |
|---|---|
| Graceful shutdown | SIGTERM/Ctrl-C → stop accepting, drain in-flight requests or jobs with a deadline (rest-api `with_graceful_shutdown`; job-queue releases unstarted claims; measured: exit 0) |
| Health checks | Liveness (process works) separate from readiness (dependencies reachable) |
| Migrations | A separate `migrate` subcommand run once per deploy, not by every replica at startup (job-queue) |
| Logs | Structured `tracing` output to stdout; the platform collects it |
| Crash recovery | Leases and reaping (job-queue), atomic file replacement (dataproc, kvdb compaction) |

## Continuous integration

The workflow in `.github/workflows/ci.yml` has these jobs: fmt, clippy (`-D warnings`), tests on
Linux/macOS/Windows, Loom, Miri, template verification, production apps, benchmark compilation,
MSRV, docs (rustdoc, mdBook build and tests, link check) and supply chain (`cargo deny`). The
production job, which needs Docker for Testcontainers and image builds:

```yaml
{{#include ../../.github/workflows/ci.yml:production_job}}
```

Practices it follows: cache per workspace (`Swatinem/rust-cache`); install tools as prebuilt binaries
(`taiki-e/install-action`) instead of compiling them in every run; run the *same script* locally and
in CI (`scripts/verify-production.sh`), so "works locally" means "works in CI"; benchmarks compiled
but not run (shared runners are too noisy to measure).

**Honesty note:** this repository has no remote, so the workflow file has been written and its YAML
parsed, but **it has never run on GitHub** (TASKS.md T-012). Every command in it has been run
locally.

## Releasing

| Step | Tooling options |
|---|---|
| Version and changelog | SemVer; `CHANGELOG.md`; `cargo-release` or `release-plz` automate bump, tag and publish |
| API compatibility check for libraries | `cargo-semver-checks` |
| Binary artifacts per platform | CI matrix builds; `cargo-dist` generates release workflows and installers |
| Supply-chain metadata | `cargo auditable` embeds the dependency list in the binary, so scanners can audit deployed binaries |

None of these release tools are used in this repository (nothing is published).

## Checklist

- [ ] `Cargo.lock` committed; `--locked` everywhere; toolchain and MSRV declared and checked
- [ ] Release profile chosen deliberately; size and speed measured
- [ ] Runtime dependencies known (`ldd`/`otool -L`); base image matches the C library
- [ ] Multi-stage, minimal, non-root image with a health check and a `.dockerignore`
- [ ] Config validated at startup; secrets from the environment or a secret store, redacted in logs
- [ ] Graceful shutdown with a deadline; liveness separate from readiness
- [ ] CI runs the same scripts as developers; caches; `-D warnings`; `cargo deny`

## Related

- [Performance](../10-performance/README.md): profiles, LTO, PGO
- [Security](../19-security/README.md): deployment hardening
- Production applications: `applications/rest-api`, `applications/job-queue` (DEPLOYMENT.md each)
