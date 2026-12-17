# paths (`shared/paths`)

Cross-platform filesystem path resolution.

## Responsibilities
- Resolves OS-appropriate directories for user projects, preferences, caches, factory data, and plugin search paths on Windows, macOS, and Linux.
- Kept as a minimal leaf crate so plugins and headless tools can depend on it without pulling in UI or audio dependencies.
