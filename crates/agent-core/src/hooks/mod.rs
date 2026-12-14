pub mod config;

pub use config::{
    HooksConfigFile, load_effective_hooks, load_hooks_toml, matches_hook, parse_hooks_toml_str,
    save_hooks_toml,
};
