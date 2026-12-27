# Contributing

Issues, questions and pull requests are welcome. For security issues, see [SECURITY.md](SECURITY.md). For a larger feature, please open an
issue first. Never attach real tokens or kubeconfig files.

## Where things are

| Folder | What it holds |
| :--- | :--- |
| `src-tauri` | the checks, the schedule, the icon and the windows, in Rust |
| `src` | the pages: `popover`, `mini` and `settings` |
| `dev` | the stand-in for the backend, also used by the tests |
| `test` | tests of the pages |

The checks run in the backend, so they go on while no window is open. The pages only show and edit. All their calls go
through `src/platform/backend.ts`.

## Before a pull request

```bash
npm run build    # also checks the types
npm test
cargo fmt --manifest-path src-tauri/Cargo.toml
cargo clippy --all-targets --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
```

The tests need neither a network nor a cluster.

* New behaviour comes with a test. Comments say *why*, not *what*.
* Every source file begins with the Apache 2.0 licence header.
* Texts of the interface exist in English and German.
* Run `npm run licenses` after every change of a dependency and commit `THIRD-PARTY-NOTICES.txt`.
* The npm packages and the crates of Tauri must have the same major and minor version.

Contributions are licensed under the [Apache License 2.0](LICENSE), like the project.
