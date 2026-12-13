# DarkHorse Plugin Registry Specification

This document specifies the on-disk formats consumed by DarkHorse for
plugins: the `plugin.toml` manifest shipped inside each plugin package,
the git-backed registry layout scanned by `PluginStore` / `GitRegistry`,
and the local `installed.json` state file written by the store. Field
names, defaults, and validation rules below match the serde structs in
`crates/agent-protocol/src/plugins/mod.rs` (`PluginManifest`,
`SkillPackSpec`, `McpBundleSpec`, `PluginCapabilities`,
`RegistryPluginEntry`, `InstalledPluginInfo`) and the validation code in
`crates/agent-core/src/plugins/` (`manifest.rs`, `registry.rs`,
`store.rs`). The RPC-facing sync result type
`PluginRegistrySyncResult` lives in
`crates/agent-protocol/src/rpc/methods.rs`.

Key constants:

| Constant | Value | Source |
| --- | --- | --- |
| `PLUGIN_SCHEMA_VERSION_V1` | `1` | `agent-protocol/src/plugins/mod.rs` |
| `DEFAULT_REGISTRY_URL` | `https://github.com/ZulaDDSH/darkhorse-plugins.git` | `agent-core/src/plugins/mod.rs` |

## 1. `plugin.toml` manifest schema

Each plugin package contains exactly one manifest named `plugin.toml` at
its root. The file is TOML and deserializes into `PluginManifest`.
Unknown fields are ignored by serde (no `deny_unknown_fields`), so
producers must not rely on unknown keys being rejected.

### 1.1 Top-level fields

| Field | Type | Required | Serde default | Validation |
| --- | --- | --- | --- | --- |
| `schema_version` | integer (`u32`) | yes | none | Must equal `PLUGIN_SCHEMA_VERSION_V1` (`1`); otherwise `UnsupportedSchemaVersion { found, expected }`. |
| `id` | string | yes | none | Non-empty, not `.` or `..`, must not contain `..`, ASCII letters/digits plus `.`, `-`, `_` only. See section 1.4. |
| `name` | string | yes | none | Non-empty after trimming whitespace. |
| `version` | string | yes | none | Non-empty after trimming. Free-form (no semver enforcement in code). |
| `kind` | enum string | yes | none | One of `skill_pack`, `mcp_bundle`, `wasm_tool` (serde `snake_case` of `PluginKind`). Kind-specific section rules in section 1.3. |
| `description` | string | yes | none | Presence required by serde; empty string is accepted by validation. Used as a search haystack. |
| `author` | string | yes | none | Non-empty after trimming. |
| `license` | string | yes | none | Non-empty after trimming. |
| `homepage` | string, optional | no | omitted if absent (`skip_serializing_if = "Option::is_none"`) | No validation. |
| `min_darkhorse_version` | string | yes | none | Non-empty after trimming. Free-form; compared nowhere in v1 code. |
| `tags` | array of string | no | `[]` (`#[serde(default)]`) | No per-element validation. Elements participate in registry search matching. |
| `capabilities` | table (`PluginCapabilities`) | no | all-default table (`#[serde(default)]`) | See section 1.2. |
| `skill_pack` | table (`SkillPackSpec`), optional | conditional | omitted if absent | Required iff `kind = "skill_pack"`; must be absent for other kinds. See section 1.3. |
| `mcp_bundle` | table (`McpBundleSpec`), optional | conditional | omitted if absent | Required iff `kind = "mcp_bundle"`; must be absent for other kinds. See section 1.3. |

There is no `wasm_tool` table in the v1 struct: `PluginManifest` only
declares the optional `skill_pack` and `mcp_bundle` fields. A
`wasm_tool` manifest therefore carries neither table.

### 1.2 `[capabilities]`

`PluginCapabilities` (`#[derive(Default)]`, every field
`#[serde(default)]`, so the whole table may be omitted):

| Field | Type | Default |
| --- | --- | --- |
| `fs_read` | array of string | `[]` |
| `fs_write` | array of string | `[]` |
| `network_hosts` | array of string | `[]` |
| `shell` | boolean | `false` |
| `env_vars` | array of string | `[]` |

These are declarative only in v1: no validation inspects them beyond
serde decoding.

### 1.3 Kind-specific sections

Validation dispatch is in `validate_manifest_catalog`
(`agent-core/src/plugins/manifest.rs`); the stricter
`validate_supported_kind` gate is applied by `parse_manifest` (used by
`darkhorse plugin validate` and by install) but **not** when scanning a
registry catalog (`parse_manifest_catalog` is used there, so a
`wasm_tool` entry can appear in search results yet fail on install).

`kind = "skill_pack"`:

- `[mcp_bundle]` must be absent, else `InvalidManifest`.
- `[skill_pack]` (`SkillPackSpec`) must be present, else
  `InvalidManifest`.
- `[skill_pack].instructions` (array of string, default `[]`) and
  `[skill_pack].templates` (array of string, default `[]`) must not both
  be empty: at least one instruction or template is required.
- Every path in `instructions` and `templates` must pass
  `validate_relative_plugin_path` (section 1.5).

`kind = "mcp_bundle"`:

- `[skill_pack]` must be absent, else `InvalidManifest`.
- `[mcp_bundle]` (`McpBundleSpec`) must be present, else
  `InvalidManifest`.
- `[mcp_bundle].command` (string, required by serde) must be non-empty
  after trimming.
- `[mcp_bundle].args` (array of string, default `[]`) — no validation.
- `[mcp_bundle].transport` (required, `PluginMcpTransport`, serde
  `snake_case`) — one of `stdio`, `http`.

`kind = "wasm_tool"`:

- Must define neither `[skill_pack]` nor `[mcp_bundle]`; defining either
  is `InvalidManifest`.
- `parse_manifest` additionally rejects every `wasm_tool` manifest with
  `NotYetSupported { kind: WasmTool, reason: "wasm_tool plugins are not
  yet supported in DarkHorse v1" }`, and rejects any other (future)
  kind the same way. Catalog scanning tolerates them.

### 1.4 Plugin `id` rules

`validate_plugin_id` rejects an id that is empty, `.` , `..`, or contains
the substring `..`. Every byte must be an ASCII alphanumeric or one of
`.`, `-`, `_`. The id doubles as the on-disk install directory name
(`plugins/<id>/`), so these rules keep installs traversal-safe.

### 1.5 Relative path rules (`skill_pack` entries)

`validate_relative_plugin_path(plugin_id, raw)` trims the value, then
rejects (`PathTraversal { plugin_id, path }`):

- empty after trimming;
- starting with `/` or `\`;
- containing `:` anywhere (drive letters, URL schemes);
- containing a NUL byte;
- any `Path` component that is `ParentDir` (`..`), `RootDir`, or a
  `Prefix` component (after `\` is normalized to `/`);
- yielding zero normal components (e.g. `.` or `./`).

`CurDir` components (`.`) are dropped during normalization; the returned
`PathBuf` is the cleaned relative path. Absolute paths, `../secrets.md`,
`C:\Windows\win.ini`, and `a\..\b` are all rejected.

### 1.6 Example manifests

```toml
schema_version = 1
id = "zuladdsh.postgres-inspector"
name = "Postgres Inspector"
version = "0.1.0"
kind = "mcp_bundle"
description = "Inspect PostgreSQL schemas and query plans"
author = "ZulaDDSH"
license = "MIT"
homepage = "https://github.com/ZulaDDSH/postgres-inspector"
min_darkhorse_version = "0.1.0"
tags = ["database", "postgres"]

[capabilities]
fs_read = ["./migrations"]
fs_write = []
network_hosts = ["localhost:5432"]
shell = false
env_vars = ["DATABASE_URL"]

[mcp_bundle]
command = "npx"
args = ["-y", "@modelcontextprotocol/server-postgres"]
transport = "stdio"
```

```toml
schema_version = 1
id = "example.review-pack"
name = "Review Pack"
version = "1.2.0"
kind = "skill_pack"
description = "Code review instructions and templates"
author = "Example"
license = "Apache-2.0"
min_darkhorse_version = "0.1.0"
tags = ["review"]

[skill_pack]
instructions = ["instructions/review.md"]
templates = ["templates/pr.md"]
```

## 2. Registry format (`index.json` and git layout)

There is **no standalone `index.json` file** in the current
implementation. `GitRegistry::sync` clones/pulls a git repository and
`scan_registry_dir` discovers plugins by walking the tree; the
in-memory result of a scan is a list of `RegistryPluginEntry` values
(serialized as JSON whenever the store or RPC layer emits them), and the
only JSON file the store persists is `installed.json` (section 3). This
section documents both the git layout that acts as the registry index
and the `RegistryPluginEntry` JSON shape that consumers see.

### 2.1 Git registry layout

```
<registry_dir>/                 # <store root>/registry
  .git/                         # created by `git clone`
  plugins/                      # scanned root; absent => empty catalog
    <dir-name>/                 # one directory per plugin (any name)
      plugin.toml               # required; dirs without it are skipped
      ...payload files...
```

Rules enforced by `scan_registry_dir` (`agent-core/src/plugins/registry.rs`):

- A missing registry directory yields `RegistryNotSynced`
  (`PluginStore::list_available` maps that to an empty list; `install`
  propagates the error).
- A missing `plugins/` directory yields an empty catalog (`Ok(vec![])`).
- Entries directly under `plugins/` are processed in sorted path order;
  non-directories are ignored.
- Every immediate subdirectory containing `plugin.toml` is parsed with
  `parse_manifest_catalog`.
- Duplicate manifest `id` values across the tree are an error:
  `InvalidManifest("duplicate plugin id `<id>` in registry")`.
- Results are sorted by manifest `id`.
- Each entry's `relative_path` is `plugins/<dir-name>` where
  `<dir-name>` is the immediate subdirectory name (not the manifest id).

Sync semantics (`GitRegistry::sync`):

- The URL is trimmed; empty or starting with `-` is
  `InvalidManifest("registry_url must be non-empty and must not start
  with `-`")` (the leading-dash check prevents option injection into
  `git clone`).
- If `<registry_dir>/.git` exists and its `origin` URL equals the
  requested URL: `git fetch --prune origin` then `git pull --ff-only`.
- If the origin differs, or `.git` is absent (any existing directory is
  deleted first): fresh `git clone -- <url> <target>`.
- All git invocations run with `GIT_TERMINAL_PROMPT=0`.
- Effective URL precedence in `PluginStore::sync_registry`: explicit
  argument, then the stored `registry_url` in `installed.json`, then
  `DEFAULT_REGISTRY_URL`. After a successful sync the store persists
  `registry_url` and `last_synced_at` and returns
  `PluginRegistrySyncResult { registry_url, plugin_count, synced_at }`.
- Install copies the plugin directory recursively, skipping any `.git`
  entry and refusing (erroring on) symlinks anywhere in the tree.

Offline operation: when `DARKHORSE_OFFLINE_REGISTRY` is set to a
non-empty value other than `0`/`false` (case-insensitive), or `--offline`
is passed, the CLI skips `sync_registry` entirely and serves
search/install/update from the already-synced local cache under
`<store root>/registry`. Tests use this (or a pre-populated cache) to
stay deterministic and network-free.

### 2.2 `RegistryPluginEntry` JSON shape

This is the entry shape produced by scanning and returned by
`PluginStore::list_available` (and by the `plugins` array of
`PluginListAvailableResult` over RPC). It is also the shape a future
`index.json` should contain if one is introduced: an array of these
objects, or an object wrapping them under `plugins` as in
`PluginListAvailableResult { plugins: [...] }`.

```json
{
  "manifest": { "...": "PluginManifest, section 1" },
  "relative_path": "plugins/postgres-inspector",
  "installed": false,
  "enabled": false
}
```

| Field | Type | Default on decode | Meaning |
| --- | --- | --- | --- |
| `manifest` | `PluginManifest` object | none (required) | The parsed `plugin.toml`, serialized with the same field names/defaults as section 1 (`homepage`, `skill_pack`, `mcp_bundle` omitted when `None`). |
| `relative_path` | string | none (required) | Path of the plugin directory inside the registry repo, always `plugins/<dir-name>`. |
| `installed` | boolean | `false` | Derived at listing time: whether the id exists in `installed.json`. Not stored in the registry. |
| `enabled` | boolean | `false` | Derived at listing time: the stored `enabled` flag when installed, else `false`. |

Search filtering (`list_available`): results are filtered by exact
`kind` when given, and by a case-insensitive substring query matched
against manifest `id`, `name`, `description`, and each element of
`tags`. Output is sorted by manifest `id`.

### 2.3 Sync result JSON shape

`PluginRegistrySyncResult` (RPC type, also the return of
`PluginStore::sync_registry`, surfaced by `darkhorse plugin search` /
`install` in human-readable form):

```json
{
  "registry_url": "https://github.com/ZulaDDSH/darkhorse-plugins.git",
  "plugin_count": 2,
  "synced_at": "2026-01-15T12:00:00Z"
}
```

| Field | Type | Meaning |
| --- | --- | --- |
| `registry_url` | string | The effective URL that was synced. |
| `plugin_count` | integer (`usize`) | Number of discovered plugin entries after the sync. |
| `synced_at` | RFC 3339 timestamp (`DateTime<Utc>`) | Sync completion time; also persisted as `last_synced_at`. |

## 3. Local state: `installed.json`

`PluginStore` persists state at `<store root>/plugins/installed.json`
(`InstalledState` in `agent-core/src/plugins/store.rs`; the struct is
private, but the file format is stable). Writes are atomic: the payload
is written to `installed.json.tmp.<uuid>` in the same directory and
renamed over `installed.json`. A missing file decodes as the default
(empty) state.

```json
{
  "registry_url": "https://github.com/ZulaDDSH/darkhorse-plugins.git",
  "last_synced_at": "2026-01-15T12:00:00Z",
  "plugins": {
    "zuladdsh.postgres-inspector": {
      "manifest": { "...": "PluginManifest, section 1" },
      "enabled": true,
      "install_dir": "/home/user/.darkhorse/plugins/zuladdsh.postgres-inspector",
      "installed_at": "2026-01-15T12:05:00Z",
      "source_registry": "https://github.com/ZulaDDSH/darkhorse-plugins.git"
    }
  }
}
```

| Field | Type | Default on decode | Meaning |
| --- | --- | --- | --- |
| `registry_url` | string, optional | absent | Last synced registry URL; omitted when `None`. |
| `last_synced_at` | timestamp, optional | absent | Last successful sync time; omitted when `None`. |
| `plugins` | object keyed by plugin id | `{}` | Installed plugins (`InstalledPluginInfo` values). |

`InstalledPluginInfo` fields: `manifest` (required), `enabled`
(required boolean; set `true` on install), `install_dir` (required
string, absolute path of `<store root>/plugins/<id>`),
`installed_at` (required timestamp), `source_registry` (optional string,
omitted when `None`; copied from the stored `registry_url` at install
time).

Store layout under the root (default `~/.darkhorse` via
`default_darkhorse_dir()`, or `<config_dir>/darkhorse-home` when an
explicit `--config-dir` is given):

```
<root>/
  registry/                     # git clone of the registry repo
    plugins/<dir-name>/plugin.toml
  plugins/
    installed.json              # InstalledState, section 3
    <plugin-id>/                # installed copy of the package
      plugin.toml
      ...payload files...
```

## 4. Error catalog

All registry/manifest failures surface as `PluginError`
(`agent-core/src/plugins/mod.rs`):

| Variant | Display | Raised when |
| --- | --- | --- |
| `Io` | `i/o error: {0}` | Any filesystem failure (read/write/copy). |
| `TomlParse` | `failed to parse plugin.toml: {0}` | TOML does not decode into `PluginManifest`. |
| `Json` | `failed to serialize or parse plugin state: {0}` | `installed.json` read/write failure. |
| `UnsupportedSchemaVersion { found, expected }` | `unsupported plugin schema_version {found}; expected {expected}` | `schema_version != 1`. |
| `InvalidManifest(String)` | `invalid plugin manifest: {0}` | Bad id, empty required field, kind/section mismatch, duplicate registry id, symlink payload, bad registry URL. |
| `PathTraversal { plugin_id, path }` | ``plugin `{plugin_id}` contains unsafe relative path `{path}` `` | Section 1.5 violations. |
| `NotYetSupported { plugin_id, kind, reason }` | ``plugin `{plugin_id}` of kind `{kind:?}` is not yet supported: {reason}`` | `parse_manifest` on `wasm_tool` or any unknown kind. |
| `PluginNotFound(String)` | `plugin not found: {0}` | Install/enable/disable of an id absent from the registry or state. |
| `RegistryNotSynced` | `plugin registry has not been synced yet` | Scan/install before any sync populated `<root>/registry`. |
| `GitFailed { command, stderr }` | ``git command `{command}` failed: {stderr}`` | Non-zero `git clone/fetch/pull`. |

## 5. CLI surface

| Command | Behavior |
| --- | --- |
| `darkhorse plugin search [QUERY] [--kind skill_pack\|mcp_bundle\|wasm_tool] [--registry-url URL] [--offline]` | Syncs (unless offline), then lists catalog entries matching the query/kind with installed/enabled flags. |
| `darkhorse plugin install <ID> [--registry-url URL] [--offline]` | Syncs (unless offline), copies the package into `plugins/<id>/`, records it enabled in `installed.json`. Rejects unsupported kinds. |
| `darkhorse plugin update <ID> [--registry-url URL] [--offline]` | Same path as install (re-copies over any existing install). |
| `darkhorse plugin remove <ID>` | Deletes the install directory and state entry; succeeds (reporting "was not installed") when absent. |
| `darkhorse plugin enable <ID>` / `disable <ID>` | Flips `enabled` in `installed.json`; errors when the plugin is not installed. |
| `darkhorse plugin list [--available] [--kind KIND] [--query Q] [--include-disabled]` | Installed plugins (enabled only, unless `--include-disabled`) or, with `--available`, the registry catalog. |
| `darkhorse plugin validate <PATH>` | Parses a `plugin.toml` file, a directory containing one, or any `.toml` path with `parse_manifest` and prints id/version/kind/name. |
