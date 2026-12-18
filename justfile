set dotenv-load := true

default:
    @just --list

setup:
    mise install rust bun just

# Type-check every crate.
check:
    cargo check --locked --workspace

test:
    cargo test --locked --workspace

# Build the stripped release binary.
build:
    cargo build --locked --release --workspace --no-default-features --target-dir target
    @fs_identity=$(target/release/finalsight --version) && case "$fs_identity" in \
        'finalsight '*-dev*' (stable)') echo "Built dev release candidate: $fs_identity (run 'just verify-stable' after removing '-dev' for stable release)" ;; \
        *) just verify-stable target/release/finalsight ;; \
    esac

build-experimental:
    cargo build --locked --release --workspace --no-default-features --features finalsight/experimental --target-dir target/experimental

# Package an unsigned -dev release archive and SHA256SUMS.txt under dist/.
package-dev:
    cargo build --locked --release --workspace --no-default-features --target-dir target
    @ver=$(target/release/finalsight --version | awk '{print $2}') && \
        case "$ver" in \
            *-dev*) ;; \
            *) echo "Refusing package-dev on non-dev version $ver" >&2; exit 1 ;; \
        esac && \
        os=$(uname -s) && arch=$(uname -m) && \
        case "${os}:${arch}" in \
            Darwin:arm64) target="aarch64-apple-darwin" ;; \
            Darwin:x86_64) target="x86_64-apple-darwin" ;; \
            Linux:x86_64) target="x86_64-unknown-linux-gnu" ;; \
            Linux:aarch64) target="aarch64-unknown-linux-gnu" ;; \
            *) target="$(echo "$os-$arch" | tr '[:upper:]' '[:lower:]')" ;; \
        esac && \
        pkg="finalsight-${ver}-${target}" && \
        stage="dist/${pkg}" && \
        rm -rf "$stage" "dist/${pkg}.tar.gz" "dist/${pkg}.zip" && \
        mkdir -p "$stage" && \
        cp target/release/finalsight "$stage/finalsight" && \
        cp README.md shortcuts.md RELEASE_NOTES.md system_prompt.txt .env.example "$stage/" && \
        tar -C dist -czf "dist/${pkg}.tar.gz" "$pkg" && \
        (cd dist && zip -r -q "${pkg}.zip" "$pkg") && \
        rm -rf "$stage" && \
        (cd dist && shasum -a 256 "${pkg}.tar.gz" "${pkg}.zip" > SHA256SUMS.txt) && \
        echo "Packaged dist/${pkg}.tar.gz, dist/${pkg}.zip, and dist/SHA256SUMS.txt"

# Inspect the compiled channel and version of a locally built executable for stable release.
[positional-arguments]
verify-stable artifact="target/release/finalsight":
    @fs_identity=$("$1" --version) && case "$fs_identity" in \
        'finalsight '*-dev*) echo "Stable verification rejected dev version: $fs_identity" >&2; exit 1 ;; \
        'finalsight '*" (stable)") echo "Verified $fs_identity" ;; \
        *) echo "Stable verification rejected $fs_identity" >&2; exit 1 ;; \
    esac

smoke: build build-experimental
    @fs_identity=$(target/release/finalsight --version) && case "$fs_identity" in \
        'finalsight '*-dev*' (stable)') if just verify-stable target/release/finalsight; then echo 'Stable verification accepted a -dev build' >&2; exit 1; fi ;; \
        *) just verify-stable target/release/finalsight ;; \
    esac
    @fs_identity=$(target/experimental/release/finalsight --version) && case "$fs_identity" in \
        'finalsight '*" (experimental)") echo "Verified $fs_identity" ;; \
        *) echo "Expected experimental build, got $fs_identity" >&2; exit 1 ;; \
    esac
    @if just verify-stable target/experimental/release/finalsight; then echo 'Stable verification accepted an experimental build' >&2; exit 1; fi

# Opt-in live capture check. Requires Screen Recording access.
[macos]
smoke-macos:
    cargo test --locked -p finalsight-capture-mac macos::tests::native_capture_returns_an_in_memory_frame -- --ignored --exact

# Exercise live SSE against a local synthetic endpoint.
smoke-inference:
    bun scripts/smoke-inference.ts

# Pass application flags directly after `run`.
[positional-arguments]
run *args:
    cargo run --locked -p finalsight -- "$@"

accept:
    @echo 'The acceptance harness lands in M8.'
    @exit 1

docs:
    cargo doc --locked --workspace --no-deps

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all --check

lint:
    cargo clippy --locked --workspace --all-targets -- -D warnings

alias clippy := lint
alias format := fmt
alias dev := run

clean:
    cargo clean
