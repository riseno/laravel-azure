# Changelog

## 0.4.0

Released on 2026-12-19.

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
