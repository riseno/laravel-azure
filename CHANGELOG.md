# Changelog

## Unreleased

- Added the packages.atomesh.io page as the crate's homepage on crates.io.

## 0.2.1

- Reorganized the source into folders and rewrote the README; no API changes.

## 0.2.0

- Supports `laravel-rust` 0.3.0, which it now requires. For `laravel-rust` 0.2, stay on 0.1.
- No changes to the crate's API: 0.3.0's breaking changes (the database drivers, CSRF's `403`, fallbacks) don't touch it.

## 0.1.0

- First release: clients for six Azure services, Blob and Queue Storage, Key Vault's secrets and keys, Cosmos DB and Event Hubs, one Cargo feature each, built from one shared set of credentials and sent through Laravel's HTTP client, and the `azure:whoami` command.
