# AGENTS.md

This file is a guide for AI coding agents working in the **AyinLauncher** repository. It distills the project's architecture, conventions, and hard-won gotchas from an analysis of the codebase. Read this before editing or analyzing code.

## What this project is

AyinLauncher is a **desktop Minecraft launcher** built for personal use by [Ayinaki](https://github.com/Ayinaki). It is:

- **Tauri 2** desktop shell (Rust) — `apps/app`
- **Vue 3 + TypeScript** frontend (Vite, no SSR) — `apps/app-frontend`
- **Theseus app library** (Rust) — `packages/app-lib`

The codebase is a **fork of the Modrinth desktop-app monorepo** (originally built on [Theseus](https://github.com/modrinth/theseus)). The Nuxt web frontend (`apps/frontend`), the labrinth/backend services, and other upstream components were **stripped out**; the `@modrinth/*` package names, crate names (`theseus`, `theseus_gui`, `daedalus`, `ariadne`), and much of the shared UI library remain as inherited heritage.

Consequences an agent must know:

- Many docs (standards, `.claude/skills`, upstream READMEs) still reference `apps/frontend`, `packages/blog`, `@nuxt/*`, hosting/servers/billing features. **Those parts do not exist here.** The only two apps are `apps/app` and `apps/app-frontend`.
- `packages/ui` ships a huge shared component library, but only the subset wired up by `apps/app-frontend` is actually used (upstream hosting/servers/billing components are present but unused by this app). Don't assume a `@modrinth/ui` component is in use just because it exists.
- The launcher ships **English only**: `App.vue` forces `i18n.global.locale.value = 'en-US'` and ignores saved locales. `packages/ui/src/locales/` contains many languages from upstream, but the en-US catalogs actually in use are extracted into `apps/app-frontend/src/locales/` and `packages/ui/src/locales/`.
- This is a personal project, not a supported product. Features are scoped by what the owner wants (see README roadmap).

## Monorepo layout

Managed by **pnpm workspaces** (`pnpm-workspace.yaml`) + **Turborepo** (`turbo.jsonc`).

| Path                                   | What it is                                                                                                          | Stack             |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------------------- | ----------------- |
| `apps/app`                             | Desktop app shell — Rust crate `theseus_gui`; Tauri commands, window, updater, platform glue                        | Rust, Tauri 2     |
| `apps/app-frontend`                    | Desktop frontend — pages, components, composables, helpers, store, providers                                        | Vue 3, TS, Vite   |
| `packages/app-lib`                     | Theseus app library — Rust crate `theseus`; Minecraft install/launch, instance state, SQLite DB, events             | Rust, sqlx, tokio |
| `packages/daedalus`                    | Model structs + parsing for Minecraft/loader meta APIs (also an npm package)                                        | Rust              |
| `packages/ariadne`                     | Error/diagnostic models (used by app-lib)                                                                           | Rust              |
| `packages/path-util`                   | Path manipulation utilities                                                                                         | Rust              |
| `packages/modrinth-content-management` | Content-management (mod upload) API models                                                                          | Rust              |
| `packages/async-minecraft-ping`        | Minecraft ServerListPing protocol client (vendored upstream crate)                                                  | Rust              |
| `packages/api-client`                  | `@modrinth/api-client` — TS client for the Modrinth API; works over Tauri IPC (`TauriModrinthClient`) or plain HTTP | TS, ofetch, mitt  |
| `packages/ui`                          | `@modrinth/ui` — shared Vue component library, i18n utilities, DI `createContext` providers, composables, layouts   | Vue 3, TS         |
| `packages/assets`                      | `@modrinth/assets` — styling (Tailwind/SCSS), icons, illustrations                                                  | TS, SCSS          |
| `packages/utils`                       | `@modrinth/utils` — misc helpers (rendering, parsing)                                                               | TS                |
| `packages/tooling-config`              | Shared ESLint / Prettier / TypeScript / Tailwind configs                                                            | JS                |
| `standards/`                           | Internal standards docs (frontend conventions, changelog style)                                                     | Markdown          |
| `scripts/`                             | Root tooling scripts (i18n contract checks)                                                                         | TS                |
| `.github/`                             | CI workflows, issue templates, agent instructions (`.claude/skills` mirror `standards/`)                            | YAML              |

## Architecture and data flow

```
Vue frontend (apps/app-frontend)
  │  Tauri invoke() / events
  ▼
Tauri shell (apps/app — crate theseus_gui)
  │  uses library
  ▼
Theseus library (packages/app-lib — crate theseus)
  │  sqlx (SQLite), reqwest, tokio
  ▼
Minecraft game dirs, Modrinth/CurseForge APIs, launcher-meta
```

- **Frontend → Rust:** pages and helpers call Tauri commands via `invoke(...)` (`@tauri-apps/api/core`). Command implementations live in `apps/app/src/api/*.rs` (registered in `apps/app/src/main.rs`), and most delegate to `theseus` functions in `packages/app-lib/src/api/*`.
- **Frontend helper layer:** `apps/app-frontend/src/helpers/` wraps every IPC surface (e.g. `instance.ts`, `settings.ts`, `install.ts`, `worlds.ts`, `skins.ts`, `events.js`, `state.ts`). Add new IPC calls through a helper; keep `invoke` out of page components where possible.
- **Rust → Frontend events:** the library emits events (`loading`, `process`, `instance`, `log`, `command`, `warning`, `notification`, `cf_install_progress`, `install_job`, `minecraft_auth_signed_out`, `instance_bulk_update_progress`, `friend`) via `theseus::EventState`. The frontend subscribes with `listen(...)` wrappers in `helpers/events.js`.
- **API client:** the app constructs a `TauriModrinthClient` (`@modrinth/api-client`) in `App.vue` with `AuthFeature`/`NodeAuthFeature` and provides it through the `provideModrinthClient` DI context. Types come from `@modrinth/api-client` namespaces (`Labrinth.*`, matching the API 1:1).
- **State & persistence:** instance/profile state lives in SQLite via **sqlx**, with migrations in `packages/app-lib/migrations/` (timestamped SQL files). A compiled offline query cache is checked in under `packages/app-lib/.sqlx/`, so builds/tests run with `SQLX_OFFLINE=true`; `DATABASE_URL` is only needed when touching the schema.
- **Frontend state:** Pinia stores in `apps/app-frontend/src/store/` — theme (`theme.ts`), errors (`error.js`), breadcrumbs (`breadcrumbs.js`); `state.js` is just a barrel re-exporting them, and settings live in `helpers/settings.ts`, not a store. Plus TanStack Query (`@tanstack/vue-query`) for server data and Vue `provide/inject` DI providers in `apps/app-frontend/src/providers/` and `packages/ui/src/providers/` (`createContext`).
- **Routing:** `apps/app-frontend/src/routes.js` (vue-router, `createWebHistory`). Pages are async components with top-level `await`; a root `<Suspense>` boundary in `App.vue` renders them (see the long comment there about why there is deliberately **no** out-in Transition around it).

### Key runtime facts

- Frontend dev server runs on `http://localhost:1420` (`tauri.conf.json` `devUrl`); `pnpm app:dev` wires it into the Tauri window with hot reload.
- App identifier `com.ayinaki.ayinlauncher`; debug builds append `.dev` (`get_app_identifier` in `main.rs`).
- The window is frameless with an overlay title bar on Windows/Linux (`decorations: false`); macOS keeps native decorations with traffic lights (`tauri.macos.conf.json`). Per-OS Tauri overrides: `tauri.macos.conf.json`, `tauri.linux.conf.json`, `tauri-release.conf.json`.
- Tauri capabilities (permissions) live in `apps/app/capabilities/` (`ads`, `core`, `plugins`, `updater`). New plugin/command permissions must be added there.
- Updater: `tauri-plugin-updater` (pinned git rev of Modrinth's plugins workspace); public key checked in as `apps/app/ayinlauncher.key.pub`, private key lives only in GitHub secrets.

## Development setup

Prerequisites: Node `>=24.15.0` (`.nvmrc` pins `24.15.0`), pnpm `10.x` (repo pins `10.33.2`, use corepack), Rust `1.95.0` (`rust-toolchain.toml`, with macOS cross targets), and Tauri v2 system dependencies for your OS. A JDK is required to build app-lib: its `build.rs` runs a Gradle build of a small Java agent (`packages/app-lib/java`, used for Minecraft launch/quick-play); CI installs JDK 17.

```bash
pnpm install
cp packages/app-lib/.env.staging packages/app-lib/.env   # or .env.prod for production values
pnpm app:dev
```

**Environment files are tracked and required** — `packages/app-lib/.env` itself is gitignored, but the templates `.env.local`, `.env.staging`, `.env.prod`, `.env.prod-with-staging-archon` **are committed** (they contain URLs only, no secrets). Turborepo treats `packages/app-lib/.env` as a global dependency; the CI copies `.env.staging` → `.env`.

The **CurseForge API key** is separate: copy the root `.env.example` → `.env` (root, gitignored), or export `CURSEFORGE_API_KEY`, or embed it at build time. Without it, CurseForge catalog installs fail with a clear error. Never commit the key. The curated pack catalog is `apps/app-frontend/src/assets/curseforge-packs.json`, fetched live from this repo at startup (bundled copy is the fallback).

### Commands (run from the root)

| Command                                               | What it does                                                                                                       |
| ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `pnpm app:dev`                                        | Run the app in dev mode (Tauri + Vite hot reload)                                                                  |
| `pnpm app:build`                                      | Build a release bundle                                                                                             |
| `pnpm lint`                                           | Lint + format-check everything (`turbo run lint lint:ancillary`)                                                   |
| `pnpm test`                                           | Run tests (Rust `cargo nextest` + frontend `vue-tsc` typecheck)                                                    |
| `pnpm fix`                                            | Auto-fix lint/formatting                                                                                           |
| `pnpm ci`                                             | CI equivalent: lint + test                                                                                         |
| `pnpm prepr`                                          | Full pre-PR pass (lint, fix, i18n extract/prune) for frontend packages                                             |
| `pnpm prepr:frontend:app` / `pnpm prepr:frontend:lib` | Scoped pre-PR passes                                                                                               |
| `pnpm storybook`                                      | Storybook for `packages/ui` (port 6006)                                                                            |
| `pnpm scripts ...`                                    | Root scripts (`node scripts/run.mjs`), e.g. `pnpm scripts i18n-icu-contract prune-local --scope apps/app-frontend` |

For frontend **lint checks**, use the `prepr` commands only — do not run bare `tsc`/`typecheck` as a substitute. `vue-tsc` runs as part of `build`/`test` in `apps/app-frontend`.

**There is no JavaScript unit-test framework in this repo** (no vitest/jest). The frontend `test` script is `vue-tsc --noEmit`. Real tests are Rust (`cargo nextest run --all-targets --no-fail-fast`). Root `scripts/` are CLI utilities run via `pnpm scripts <name>` — `scripts/i18n-icu-contract.test.ts` exists but has no wired test runner.

## Code conventions

### Formatting

- **Tabs** for indentation everywhere except Rust: `.editorconfig` sets `indent_style = tab` for all files; YAML uses spaces; **Rust uses 4-space indent** (`rustfmt.toml`, `max_width = 80`).
- **Prettier** via `@modrinth/tooling-config` (`semi: false`, `singleQuote: true`); per-package overrides exist for the frontend (Tailwind plugin) and app-lib (SQL plugin). `Cargo.toml` is formatted by **tombi**, not prettier.
- **Rust**: `cargo fmt` + `cargo clippy` with strict workspace lints (see `Cargo.toml [workspace.lints.clippy]` — e.g. `dbg_macro`, `todo`, `uninlined_format_args` are warnings). CI sets `RUSTFLAGS=-Dwarnings`, so warnings fail CI even though they don't fail local builds. `cargo shear` (unused-dependency detection) runs in CI.

### Code style

- **No "heading" comments** like `=== Helper methods ===`. Prefer doc comments; code should be self-documenting. Inline comments only where truly necessary.
- **i18n is mandatory**: every user-visible string in a Vue SFC must go through `@modrinth/ui`'s i18n utilities (`defineMessage`/`defineMessages`, `useVIntl().formatMessage`, `<IntlFormatted>`). No hard-coded English in templates. Message IDs are stable and descriptive (e.g. `app.update.complete-toast.title`). ICU placeholders/plurals/selects for dynamic content. See `standards/frontend/INTERNATIONALIZATION.md` and `.github/instructions/i18n-convert.instructions.md`.
  - English catalogs are extracted with `formatjs` into `apps/app-frontend/src/locales/en-US/index.json` and `packages/ui/src/locales/en-US/index.json`; **CI verifies `intl:extract` has been run** (`pnpm turbo run intl:extract` + `i18n-icu-contract prune-local --check` + `git diff --exit-code`). After adding strings, run the extract or CI fails.
- **API-client types** from `@modrinth/api-client` are authoritative; types in `@modrinth/utils` are considered outdated — prefer api-client types in components.
- **Modals**: use `NewModal` (or `MultiStageModal` for wizards) from `@modrinth/ui`; `ModalWrapper` is deprecated. See `standards/frontend/MODALS.md`.
- **Server data**: use TanStack Query (`useQuery`/`useMutation`, hierarchical `queryKey` arrays); see `standards/frontend/FETCHING_DATA.md`.
- **DI**: shared platform-agnostic logic goes through `createContext` providers in `packages/ui/src/providers/`; app-specific wiring in `apps/app-frontend/src/providers/setup/` (registered in `setup.ts`, called from `App.vue`). Default to props/emits for 1–2 levels of nesting. See `standards/frontend/DEPENDENCY_INJECTION.md`.
- **Changelog**: user-visible, past-tense, single-sentence bullets; no implementation detail, no PR references. See `standards/maintaining/CHANGELOG.md`.
- Do not create new non-source files (scripts, SQL, etc.) unless explicitly asked.

## Testing and CI

Workflows in `.github/workflows/`:

- `turbo-ci.yml` — the main gate: lint + tests on Ubuntu (`pnpm ci`), `RUSTFLAGS=-Dwarnings`, copies `.env.staging` → `.env`, then verifies i18n extraction is clean.
- `check-rust.yml` — `cargo shear` on PRs/pushes to main.
- `check-generic.yml` — `typos` (config `_typos.toml`) and `tombi lint`/`tombi fmt --check`.
- `release-build.yml` — triggered by `v*` tags (and manual dispatch): builds installers for macOS (universal), Windows (NSIS), Linux (deb/rpm/AppImage), signs updater artifacts, generates `latest.json`/`update-manifest.json`, and publishes a GitHub release. Requires secrets `TAURI_PRIVATE_KEY`, `TAURI_KEY_PASSWORD`, `CURSEFORGE_API_KEY`.
- `prepare-pnpm-cache.yml`, `cancel-pr-workflow-on-merge.yml` — cache and hygiene.

**Release process**: versions are driven by **release-please** (`release-please-config.json`, `.release-please-manifest.json`, simple release type). It bumps `apps/app/tauri.conf.json` version and writes `apps/CHANGELOG.md`; tags are `v*`. Don't hand-bump versions; commit conventional commits (`feat:`, `fix:`, `chore:`) and let release-please handle tagging.

## Gotchas and warnings

- **Stale upstream docs**: `standards/*` and `.claude/skills/*` were written for the full Modrinth monorepo. They're mostly accurate for patterns still in use, but anything mentioning `apps/frontend`, Nuxt, hosting servers, or billing does not apply. Cross-check against the actual code before following them.
- **English-only i18n**: don't add locales; do keep the en-US catalog extraction clean.
- **Dependency pins to respect**: `rand` is locked `=0.8.5` (until argon2/p256 update), `windows =0.61.3` / `windows-core =0.61.2` (until webview2-com updates), `webview2-com` must track `wry`. Don't bump these casually.
- **pnpm `minimumReleaseAge: 10080`** (7 days) — installing a dependency published less than a week ago will fail; wait or pin an older version.
- Root `package.json` (`pnpm.peerDependencyRules.allowedVersions`) allows `vite: 8` / `esbuild: 0` — `apps/app-frontend` deliberately runs Vite 8 while `packages/ui` still uses Vite 5; don't "unify" them. (`frontend.prettier.config.cjs` has a separate note about why the Tailwind Prettier plugin is contained to the frontend package.)
- A pnpm patch exists for `readable-stream@2.3.8` (`patches/`); keep it if bumping related deps.
- `updater` is a **default cargo feature** (`default = ["custom-protocol", "updater"]`) that swaps `apps/app/src/updater_impl.rs` (real updater logic) ↔ `updater_impl_noop.rs` (no-op) in `main.rs`; `tauri-release.conf.json` adds `createUpdaterArtifacts: "v1Compatible"` and re-enables the feature. Keep this feature-gating when touching updater code — note `tauri-plugin-updater` is oddly re-declared as an optional Linux-only dependency in `apps/app/Cargo.toml` even though it is already a general dependency.
- The frontend runs inside a Tauri webview with a strict CSP (see `tauri.conf.json`) — external scripts/CDNs must be added to the CSP `script-src`/`connect-src` lists to work.
- `packages/app-lib/build.rs` compiles `.env` variables into the binary (`option_env!`) — that's how the CurseForge key gets embedded in release builds.
- Debug builds use the `.dev` app identifier, which changes the on-disk data directory — dev and release data are kept separate.

## Where to start per task type

- **Fix a frontend bug** → `apps/app-frontend/src/` (pages → components → helpers), follow `invoke` down into `apps/app/src/api/*.rs` if needed.
- **Fix an install/launch/instance bug** → `packages/app-lib/src/{install,launcher,state,api}/`, with events surfaced via `packages/app-lib/src/event/`.
- **Add or change a DB column** → new migration in `packages/app-lib/migrations/`, update sqlx models in `packages/app-lib/src/state/`, regenerate the offline cache (needs `DATABASE_URL` + `cargo sqlx prepare`; otherwise keep `SQLX_OFFLINE=true`).
- **Add an API-client module** → follow `standards/frontend/ADDING_API_MODULES.md` (types in namespaces, module class, `MODULE_REGISTRY`).
- **Touch strings/UI** → i18n messages + run `pnpm turbo run intl:extract` before finishing.

## Reference docs

- `README.md` — product overview, setup, CurseForge catalog, roadmap.
- `standards/` — frontend patterns (i18n, TanStack Query, modals, DI, cross-platform pages, API modules) and changelog style.
- `.github/instructions/i18n-convert.instructions.md` — full i18n conversion rules.
- `COPYING.md` — licensing per package (mixed: GPL-3.0 app, LGPL-3.0 api-client, MIT/Apache for vendored crates).
