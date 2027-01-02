# Contributing

Issues, questions and pull requests are welcome. For security issues, see [SECURITY.md](SECURITY.md). For a larger feature, please open an
issue first. Never attach real tokens or kubeconfig files.

## Where things are

| Folder | What it holds |
| :--- | :--- |
| `crates/core` | what both apps share in Rust: the checks, the schedule, the configuration and the secrets. It knows no window |
| `packages/ui` | what both apps share in their pages: texts, states, forms, the settings of entries and Grafana |
| `apps/desktop` | NuskuWatch for macOS and Windows: icon, list, notifications, updates |
| `apps/ipad` | NuskuBoard for the iPad: the dashboard |

In each app, `src-tauri` holds the Rust part, `src` the pages, `dev` the stand-in for the backend, which the tests use too, and
`test` the tests of the pages.

The checks run in the backend. The pages only show and edit. All their calls go through `src/platform/backend.ts`.

## Before a pull request

```bash
npm run build    # also checks the types
npm test
cargo fmt
cargo clippy --all-targets
cargo test
```

The tests need neither a network nor a cluster.

* If a test says that something has changed for the pages or that the format has changed, its comment says what to do: both apps and the pages have to agree.
* New behaviour comes with a test. Comments say *why*, not *what*.
* Every source file begins with the Apache 2.0 licence header.
* Texts of the interface exist in English and German.
* Run `npm run licenses` after every change of a dependency and commit both `THIRD-PARTY-NOTICES.txt`.
* The npm packages and the crates of Tauri must have the same major and minor version.

Contributions are licensed under the [Apache License 2.0](LICENSE), like the project.
