# Changelog

## 0.6.0

Released on 2026-12-27.

- Supports `laravel-rust` 0.7.0, which it now requires (`=0.7.0`). For `laravel-rust` 0.5, stay on 0.5. No change to the crate's API was forced.

## 0.5.0

Released on 2026-12-23.

- Supports `laravel-rust` 0.5.0, which it now requires (`=0.5.0`). For `laravel-rust` 0.4, stay on 0.4. No change to the crate's API was forced, and the crate makes no database writes, so the retry of writes after a dropped connection doesn't touch it.

## 0.4.1

Released on 2026-12-21.

- `cosmos` is back on the current `azure_data_cosmos`, `1.1.2`, which no longer needs the yanked macros crate and installs in a new project. It fixes session tokens, and brings back 1.1's `read_many`, cross-partition `GROUP BY` and aggregates, and full-text and hybrid search, which 0.3 and 0.4.0 lost with the 1.0 pin.
- **Saved checkpoints.** This crate stores no continuation tokens of its own, and the ones your app saved with 0.4.0 are `c1.` checkpoints, which 1.1.2 reads, so they keep working. Going the other way, 1.1.2 writes `c2.` change-feed checkpoints (its query checkpoints are `c1.` again), and 1.0 can't read a `c2.` one: don't go back to 0.4.0 with change-feed tokens saved by 0.4.1.
- An app that depends on `azure_data_cosmos` itself needs `1.1.2` or newer, not `1.0`, for `control_plane`.
- The GitHub Release's notes are this CHANGELOG entry, not GitHub's generated compare link.

## 0.4.0

Released on 2026-12-20.

- Supports `laravel-rust` 0.4.0, which it now requires. For `laravel-rust` 0.3, stay on 0.3.
- No changes to the crate's API: 0.4.0's breaking changes don't touch it.

## 0.3.0

Released on 2026-12-14.

**Upgrading from 0.2.** Cosmos DB is on `azure_data_cosmos` 1.0 until Azure fixes its yanked 1.1 macros crate. The 1.1-only APIs (`read_many`, cross-partition `GROUP BY`, and resuming `c2.` checkpoints) are gone for now. An app that depends on `azure_data_cosmos = "1.1"` itself must change it to `"1"`.

- Added the packages.atomesh.io page as the crate's homepage on crates.io.
- `cosmos` installs in a new project again: `azure_data_cosmos` is pinned to 1.0 (`>=1.0, <1.1`). Azure yanked `azure_data_cosmos` 1.1.0 and its `azure_data_cosmos_macros`, and 1.1.1 still needs those macros, so a project without a lockfile failed to resolve. 1.0 has none of 1.1's additions, such as `read_many` and cross-partition `GROUP BY`, plans queries in Rust or with the gateway instead of Microsoft's prebuilt library, and can't resume the `c2.` query and change-feed checkpoints that 1.1 writes. A dependency of your own on `azure_data_cosmos`, for `control_plane`, needs version `1`, not `1.1`.
- `blob` without `queue` no longer warns of an unread field, and CI builds and lints each feature alone.

## 0.2.1

- Reorganized the source into folders and rewrote the README; no API changes.

## 0.2.0

- Supports `laravel-rust` 0.3.0, which it now requires. For `laravel-rust` 0.2, stay on 0.1.
- No changes to the crate's API: 0.3.0's breaking changes (the database drivers, CSRF's `403`, fallbacks) don't touch it.

## 0.1.0

- First release: clients for six Azure services, Blob and Queue Storage, Key Vault's secrets and keys, Cosmos DB and Event Hubs, one Cargo feature each, built from one shared set of credentials and sent through Laravel's HTTP client, and the `azure:whoami` command.
