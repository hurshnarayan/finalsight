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
    @identity=$(target/release/finalsight --version) && case "$identity" in \
        'finalsight '*-dev*' (stable)') echo "Built development binary: $identity" ;; \
        *) just verify-stable ;; \
    esac

build-experimental:
    cargo build --locked --release --workspace --no-default-features --features finalsight/experimental --target-dir target/experimental

# Package the experimental Linux executable for its target architecture.
[positional-arguments]
package-wayland target binary:
    @case "$1" in \
        aarch64-unknown-linux-gnu|x86_64-unknown-linux-gnu) ;; \
        *) echo "Unsupported Wayland package target: $1" >&2; exit 1 ;; \
    esac && \
    ver=$(sed -n 's/^version = "\([^"]*\)"$/\1/p' Cargo.toml) && \
    case "$ver" in \
        *-dev|*-dev.[0-9]*) ;; \
        *) echo "Wayland packages require a -dev version" >&2; exit 1 ;; \
    esac && \
    binary_name=${2##*/} && package="$binary_name-$ver-$1" && \
    stage=$(mktemp -d) && trap 'rm -r -- "$stage"' 0 && \
    mkdir -p dist "$stage/$package/docs/development" && \
    install -m 755 "$2" "$stage/$package/$binary_name" && \
    cp README.md linux-installation-readme.md shortcuts.md RELEASE_NOTES.md config.schema.json system_prompt.txt .env.example "$stage/$package/" && \
    cp docs/development/wayland.md "$stage/$package/docs/development/" && \
    tar -C "$stage" -czf "dist/$package.tar.gz" "$package"

# Package the experimental Ubuntu build as a desktop app.
[positional-arguments]
package-ubuntu target binary:
    sh scripts/package-ubuntu.sh "$1" "$2"

# Inspect the compiled channel of a locally built executable.
[positional-arguments]
verify-stable artifact="target/release/finalsight":
    @lens_identity=$("$1" --version) && case "$lens_identity" in \
        'finalsight '*-dev*) echo "Stable verification rejected dev version: $lens_identity" >&2; exit 1 ;; \
        'finalsight '*" (stable)") echo "Verified $lens_identity" ;; \
        *) echo "Stable verification rejected $lens_identity" >&2; exit 1 ;; \
    esac

smoke: build build-experimental
    @identity=$(target/release/finalsight --version) && case "$identity" in \
        'finalsight '*-dev*) if just verify-stable target/release/finalsight; then echo 'Stable verification accepted a development binary' >&2; exit 1; fi ;; \
        *) just verify-stable ;; \
    esac
    @lens_identity=$(target/experimental/release/finalsight --version) && case "$lens_identity" in \
        'finalsight '*" (experimental)") echo "Verified $lens_identity" ;; \
        *) echo "Expected experimental build, got $lens_identity" >&2; exit 1 ;; \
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
