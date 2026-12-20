# Architecture

* [Overview](overview.md) - Sohi fork layout, visible brand versus internal identifiers, preserved seams, and `Prefs` compatibility rules.
* [Brand Packs](brand-packs.md) - Build-time pack definitions that set the visible product name, bundle identifier, icon and, for a tenant pack, its tenant id, admin address and own data folder, while leaving internal identifiers unchanged.
* [Execution Providers](providers.md) - Execution provider seam and per-provider modules under `src-rust/src/providers/`.
* [Tool Catalogue and Sources](tool-catalogue-and-sources.md) - Static tool catalogue and runtime tool-source adapters for Orca CLI and stdio MCP servers.
* [Memory Sources](memory-sources.md) - Memory seam combining the local SQLite store with read-only project knowledge (OKF), Obsidian notes, and Honcho.
