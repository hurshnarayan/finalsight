set dotenv-load

# Show the available recipes, grouped by task.
default:
    @just --list

# Install the pinned development tools through mise.
[group('Setup and install')]
setup:
    mise install rust bun just

# Use `just linux install` on Ubuntu or `just linux run [args...]` on Linux.
[group('Linux')]
[positional-arguments]
linux action *args:
    #!/bin/sh
    set -eu
    action="$1"
    shift
    case "$action" in
        install)
            if [ "$#" != 0 ]; then
                echo 'Use just linux install without extra arguments.' >&2
                exit 1
            fi
            exec just install-ubuntu
            ;;
        run)
            if [ "$(uname -s)" != Linux ]; then
                echo 'Run just linux run inside your Linux desktop session.' >&2
                exit 1
            fi
            if [ "$#" = 0 ]; then
                echo 'Building and opening Finalsight from source.'
                echo 'This copy keeps its settings beside the executable in target/experimental/.'
                case "${XDG_CURRENT_DESKTOP:-}" in
                    *GNOME*|*gnome*)
                        echo 'On GNOME 50, the cursor cue uses the Finalsight Cursor extension.'
                        echo 'After the first package install, sign out and back in once if the cue is missing.'
                        echo 'For this source run, enable Finalsight Cursor in Extensions and Cursor cue in Settings > Appearance.'
                        echo 'See linux-installation-readme.md for the extension setup.'
                        ;;
                esac
            fi
            exec cargo run --locked --release --no-default-features --features finalsight/experimental --target-dir target/experimental -p finalsight -- "$@"
            ;;
        *)
            echo 'Use just linux install to install on Ubuntu, or just linux run [args...] to launch from source.' >&2
            exit 1
            ;;
    esac

# Build and install Finalsight Dev on this Ubuntu machine, then print first-run steps.
[group('Setup and install')]
install-ubuntu:
    #!/bin/sh
    set -eu
    if [ "$(uname -s)" != Linux ] || ! command -v apt >/dev/null 2>&1; then
        echo 'Run this recipe inside Ubuntu. See linux-installation-readme.md.' >&2
        exit 1
    fi
    if [ "$(id -u)" = 0 ]; then
        echo 'Run just linux install as your normal user. APT will ask for sudo when installing.' >&2
        exit 1
    fi
    for tool in cargo rustc cc pkg-config dpkg dpkg-deb file sudo; do
        if ! command -v "$tool" >/dev/null 2>&1; then
            echo "Missing $tool. Follow the build prerequisites in linux-installation-readme.md." >&2
            exit 1
        fi
    done
    if ! pkg-config --exists gio-2.0; then
        echo 'Missing GLib development files. Install libglib2.0-dev before continuing.' >&2
        exit 1
    fi
    architecture=$(dpkg --print-architecture)
    case "$architecture" in
        arm64) target=aarch64-unknown-linux-gnu ;;
        amd64) target=x86_64-unknown-linux-gnu ;;
        *) echo "Unsupported Ubuntu architecture: $architecture" >&2; exit 1 ;;
    esac
    if [ "$(rustc -vV | sed -n 's/^host: //p')" != "$target" ]; then
        echo 'Use a native Ubuntu Rust toolchain for this recipe. See linux-installation-readme.md.' >&2
        exit 1
    fi
    version=$(sed -n 's/^version = "\([^"]*\)"$/\1/p' Cargo.toml)
    case "$version" in
        *-dev|*-dev.[0-9]*) ;;
        *) echo 'The Ubuntu development package requires a -dev workspace version.' >&2; exit 1 ;;
    esac
    echo 'Building Finalsight Dev for this machine.'
    CARGO_BUILD_TARGET="$target" just build-experimental
    just package-ubuntu "$target" "target/experimental/$target/release/finalsight"
    package="$(pwd -P)/dist/finalsight-dev_${version}_${architecture}.deb"
    echo 'Installing Finalsight Dev. Enter your Ubuntu password if APT asks.'
    sudo apt install --reinstall "$package"
    if command -v gnome-extensions >/dev/null 2>&1; then
        gnome-extensions enable finalsight-cursor@hurshnarayan.github.io >/dev/null 2>&1 || true
    fi
    cat <<'STEPS'

    Finalsight Dev is installed.

    1. Quit any running Finalsight Dev, then launch it from Ubuntu's app menu.
    2. If GNOME asks to add keyboard shortcuts, choose Add.
    3. Open Settings, then General. Turn on Offline mock mode to try a sample answer,
       or choose OpenAI or Gemini and paste the matching API key for live answers.
    4. Click Take Screenshot, choose a window or display, and click Share.
    5. Click Solve when your screenshots are ready. Use Copy for the generated code.

    Finalsight enables its bundled GNOME stealth & cursor extension automatically.
    If Settings -> Privacy warns that the extension is off after the first install,
    sign out and back in once or click Fix extension inside Settings -> Privacy.

    If the bar is hidden or clicks pass through, open Finalsight Dev from the app menu.
    For help, run FINALSIGHT_MOCK=1 finalsight-dev --check in your Ubuntu desktop.
    Full instructions are in linux-installation-readme.md.
    STEPS

# Type-check every crate.
[group('Checks')]
check:
    cargo check --locked --workspace

# Run the workspace tests.
[group('Checks')]
test:
    cargo test --locked --workspace

# Build the stripped release binary.
[group('Build and package')]
build:
    cargo build --locked --release --workspace --no-default-features --target-dir target
    @identity=$(target/release/finalsight --version) && case "$identity" in \
        'finalsight '*-dev*) echo "Built development binary: $identity" ;; \
        *) just verify-stable target/release/finalsight ;; \
    esac

# Build the experimental release binary, including the Linux backends.
[group('Build and package')]
build-experimental:
    cargo build --locked --release --workspace --no-default-features --features finalsight/experimental --target-dir target/experimental

# Package the experimental Linux executable for its target architecture.
[group('Build and package')]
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
[group('Build and package')]
[positional-arguments]
package-ubuntu target binary:
    sh scripts/package-ubuntu.sh "$1" "$2"

# Inspect the compiled channel, version, and identity of a locally built stable executable.
[group('Checks')]
[positional-arguments]
verify-stable artifact="target/release/finalsight":
    bash scripts/verify_stable_release.sh "$1"

# Build both channels and verify their identities.
[group('Checks')]
smoke: build build-experimental
    @identity=$(target/release/finalsight --version) && case "$identity" in \
        'finalsight '*-dev*) if just verify-stable target/release/finalsight; then echo 'Stable verification accepted a development binary' >&2; exit 1; fi ;; \
        *) just verify-stable target/release/finalsight ;; \
    esac
    @lens_identity=$(target/experimental/release/finalsight --version) && case "$lens_identity" in \
        'finalsight '*" (experimental)") echo "Verified $lens_identity" ;; \
        *) echo "Expected experimental build, got $lens_identity" >&2; exit 1 ;; \
    esac
    @if just verify-stable target/experimental/release/finalsight; then echo 'Stable verification accepted an experimental build' >&2; exit 1; fi

# Opt-in live capture check. Requires Screen Recording access.
[group('Checks')]
[macos]
smoke-macos:
    cargo test --locked -p finalsight-capture-mac macos::tests::native_capture_returns_an_in_memory_frame -- --ignored --exact

# Exercise live SSE against a local synthetic endpoint.
[group('Checks')]
smoke-inference:
    bun scripts/smoke-inference.ts

# Pass application flags directly after `run`.
[group('Run')]
[positional-arguments]
run *args:
    cargo run --locked -p finalsight -- "$@"

# Report the status of the desktop acceptance harness.
[group('Checks')]
accept:
    @echo 'The acceptance harness lands in M8.'
    @exit 1

# Generate the workspace API documentation.
[group('Checks')]
docs:
    cargo doc --locked --workspace --no-deps

# Format Rust code.
[group('Maintenance')]
fmt:
    cargo fmt --all

# Check Rust formatting without changing files.
[group('Checks')]
fmt-check:
    cargo fmt --all --check

# Run Clippy with warnings treated as errors.
[group('Checks')]
lint:
    cargo clippy --locked --workspace --all-targets -- -D warnings

alias clippy := lint
alias format := fmt
alias dev := run
alias install := install-ubuntu

# Remove Cargo build outputs.
[group('Maintenance')]
clean:
    cargo clean
