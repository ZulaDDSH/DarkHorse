use std::io::Write;

use anyhow::Result;

use crate::cli::ProfileCommands;
use crate::config::CliPaths;

pub fn execute_profile<W: Write>(
    command: &ProfileCommands,
    paths: &CliPaths,
    out: &mut W,
) -> Result<()> {
    let manager = paths.profile_manager();
    match command {
        ProfileCommands::List => {
            let active = manager.active_profile_name();
            for name in manager.list_profiles()? {
                let marker = if name == active { "*" } else { " " };
                writeln!(out, "{marker} {name}")?;
            }
            Ok(())
        }
        ProfileCommands::Create { name } => {
            let created = manager.create_profile(name)?;
            writeln!(
                out,
                "Created profile `{}` at {}",
                created.name(),
                created.root().display()
            )?;
            Ok(())
        }
        ProfileCommands::Use { name } => {
            let active = manager.use_profile(name)?;
            writeln!(out, "Switched active profile to `{}`", active.name())?;
            Ok(())
        }
        ProfileCommands::Delete { name } => {
            if manager.delete_profile(name)? {
                writeln!(out, "Deleted profile `{name}`")?;
            } else {
                writeln!(out, "Profile `{name}` did not exist")?;
            }
            Ok(())
        }
    }
}
