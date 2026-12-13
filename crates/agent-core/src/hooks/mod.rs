pub mod config;

pub use config::{
    HooksConfigFile, load_effective_hooks, load_hooks_toml, matches_hook, save_hooks_toml,
};
