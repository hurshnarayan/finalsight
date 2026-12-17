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
    @lens_identity=$(target/release/lens --version) && case "$lens_identity" in \
        'lens '*-dev*' (stable)') echo "Built dev release candidate: $lens_identity (run 'just verify-stable' after removing '-dev' for stable release)" ;; \
        *) just verify-stable target/release/lens ;; \
    esac

build-experimental:
    cargo build --locked --release --workspace --no-default-features --features lens/experimental --target-dir target/experimental

# Inspect the compiled channel and version of a locally built executable for stable release.
[positional-arguments]
verify-stable artifact="target/release/lens":
    @lens_identity=$("$1" --version) && case "$lens_identity" in \
        'lens '*-dev*) echo "Stable verification rejected dev version: $lens_identity" >&2; exit 1 ;; \
        'lens '*" (stable)") echo "Verified $lens_identity" ;; \
        *) echo "Stable verification rejected $lens_identity" >&2; exit 1 ;; \
    esac

smoke: build build-experimental
    @lens_identity=$(target/release/lens --version) && case "$lens_identity" in \
        'lens '*-dev*' (stable)') if just verify-stable target/release/lens; then echo 'Stable verification accepted a -dev build' >&2; exit 1; fi ;; \
        *) just verify-stable target/release/lens ;; \
    esac
    @lens_identity=$(target/experimental/release/lens --version) && case "$lens_identity" in \
        'lens '*" (experimental)") echo "Verified $lens_identity" ;; \
        *) echo "Expected experimental build, got $lens_identity" >&2; exit 1 ;; \
    esac
    @if just verify-stable target/experimental/release/lens; then echo 'Stable verification accepted an experimental build' >&2; exit 1; fi

# Opt-in live capture check. Requires Screen Recording access.
[macos]
smoke-macos:
    cargo test --locked -p lens-capture-mac macos::tests::native_capture_returns_an_in_memory_frame -- --ignored --exact

# Exercise live SSE against a local synthetic endpoint.
smoke-inference:
    bun scripts/smoke-inference.ts

# Pass application flags directly after `run`.
[positional-arguments]
run *args:
    cargo run --locked -p lens -- "$@"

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
