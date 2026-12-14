# ADR-001: Rust, Tauri 2, React in a modular monorepo

Status: accepted · 2026-12-14

`enodia-core` holds the domain, use cases and ports. Adapters implement the
ports. Desktop and server are composition roots. Crates appear when they have
content, never as skeletons.

Deviation from the architecture proposal: a Tauri-independent `enodia-client`
crate composes the adapters (sessions, vault, sync, transfers), so the whole
client can be tested headless and reused by a CLI or mobile app. Tauri commands
stay a thin, typed layer over it.
