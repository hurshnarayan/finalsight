# finalsight

Run the capability check once M1 lands.

```sh
mise exec -- just run --check
```

lens is a desktop overlay for users who want an algorithm explanation and C++ example for a problem shown on a web page. The desktop workflow is planned. macOS is the first target, followed by experimental Wayland. The X11 crates are placeholders. No backend has passed desktop acceptance yet.

## Development

Use mise with the versions in `mise.toml`. If just is missing, bootstrap it with `mise install just`. Then run the project tasks through mise.

```sh
mise exec -- just setup
mise exec -- just check
mise exec -- just test
mise exec -- just build
mise exec -- just smoke
```

The build writes a stripped local binary to `target/release/lens`. Smoke checks both build channels. Application bundles and installation instructions come with the release tooling.

Review the [Git authorization and authorship rules](AGENTS.md#git-authorization-and-authorship) and [commit and branch checkpoints](AGENTS.md#commit-and-branch-checkpoints) before changing Git state.

## Configuration and privacy

See [config.schema.json](config.schema.json) for planned settings and hotkeys. Mock mode is designed to work offline. In live mode, lens will send the buffered screenshots to the inference endpoint you configure. Those images may include other visible material on your screen. The provider's data handling terms apply. The current scaffold captures and sends nothing.

See [AGENTS.md](AGENTS.md) for development rules, [ARCHITECTURE.md](ARCHITECTURE.md) for platform decisions, and [RELEASE_POLICY.md](RELEASE_POLICY.md) for release checks. This workspace has no license file or public release yet.
