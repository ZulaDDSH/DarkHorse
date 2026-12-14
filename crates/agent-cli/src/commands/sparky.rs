use std::io::Write;

use agent_core::{
    DEFAULT_HEARTBEAT_MAX_AGE_SECS, DesktopHeartbeat, SparkyInboxEntry, SparkyInboxStore,
    SparkyPriority, VoiceEngine, play_audio_bytes_blocking,
};
use anyhow::{Context, Result};

use crate::cli::{SparkyCommands, SparkyPriorityArg, SparkySayArgs};
use crate::config::CliPaths;

pub async fn execute_sparky(
    command: &SparkyCommands,
    paths: &CliPaths,
    out: &mut dyn Write,
) -> Result<()> {
    match command {
        SparkyCommands::Say(args) => execute_sparky_say(args, paths, out).await,
    }
}

async fn execute_sparky_say(
    args: &SparkySayArgs,
    _paths: &CliPaths,
    out: &mut dyn Write,
) -> Result<()> {
    let inbox = SparkyInboxStore::default_store();
    let heartbeat = DesktopHeartbeat::default_heartbeat();
    execute_sparky_say_with_stores(args, &inbox, &heartbeat, out).await
}

async fn execute_sparky_say_with_stores(
    args: &SparkySayArgs,
    inbox: &SparkyInboxStore,
    heartbeat: &DesktopHeartbeat,
    out: &mut dyn Write,
) -> Result<()> {
    let priority = match args.priority {
        SparkyPriorityArg::Normal => SparkyPriority::Normal,
        SparkyPriorityArg::Urgent => SparkyPriority::Urgent,
    };
    let entry = SparkyInboxEntry::new(
        args.message.clone(),
        args.source.clone(),
        args.session.clone(),
        args.title.clone(),
        priority,
    )
    .context("invalid sparky say message")?;

    inbox
        .append(&entry)
        .context("failed to append message to sparky inbox")?;

    let desktop_running = heartbeat.is_desktop_running(DEFAULT_HEARTBEAT_MAX_AGE_SECS);
    let mut spoken_directly = false;

    if args.speak_if_closed && !desktop_running {
        let engine = VoiceEngine::new();
        let output = engine
            .synthesize(&entry.message, args.voice.as_deref(), 0)
            .await
            .context("failed to synthesize speech while desktop is closed")?;
        let audio = output.audio_bytes;
        let format = output.format;
        tokio::task::spawn_blocking(move || play_audio_bytes_blocking(&audio, format))
            .await
            .context("audio playback task panicked")?
            .context("failed to play synthesized speech")?;
        spoken_directly = true;
    }

    writeln!(
        out,
        "queued sparky message {} (source={}, priority={:?}, desktop_running={}, spoken_directly={})",
        entry.id, entry.source, entry.priority, desktop_running, spoken_directly
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;
    use crate::cli::{Cli, Commands};

    #[test]
    fn parses_sparky_say_cli_arguments() -> Result<()> {
        let cli = Cli::try_parse_from([
            "darkhorse",
            "sparky",
            "say",
            "Build finished cleanly",
            "--source",
            "antigravity",
            "--session",
            "conv-42",
            "--title",
            "PR #34",
            "--priority",
            "urgent",
            "--speak-if-closed",
        ])?;
        let Some(Commands::Sparky {
            command: SparkyCommands::Say(args),
        }) = cli.command
        else {
            anyhow::bail!("expected Sparky::Say command");
        };
        assert_eq!(args.message, "Build finished cleanly");
        assert_eq!(args.source, "antigravity");
        assert_eq!(args.session.as_deref(), Some("conv-42"));
        assert_eq!(args.title.as_deref(), Some("PR #34"));
        assert_eq!(args.priority, SparkyPriorityArg::Urgent);
        assert!(args.speak_if_closed);
        Ok(())
    }

    #[tokio::test]
    async fn sparky_say_emits_bounded_entry_to_local_inbox() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = CliPaths::resolve(Some(dir.path().to_path_buf()))?;
        let args = SparkySayArgs {
            message: "Antigravity finished refactoring".to_owned(),
            source: "antigravity".to_owned(),
            session: Some("sess-99".to_owned()),
            title: Some("Voice Bridge".to_owned()),
            priority: SparkyPriorityArg::Urgent,
            speak_if_closed: false,
            voice: None,
        };
        let mut buf = Vec::new();
        let store = SparkyInboxStore::new(paths.config_dir().join("sparky-inbox.jsonl"));
        let heartbeat = DesktopHeartbeat::new(paths.config_dir().join("sparky-desktop.heartbeat"));
        execute_sparky_say_with_stores(&args, &store, &heartbeat, &mut buf).await?;

        let (entries, _) = store.read_since(0)?;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].message, "Antigravity finished refactoring");
        assert_eq!(entries[0].source, "antigravity");
        assert_eq!(entries[0].session_id.as_deref(), Some("sess-99"));
        assert_eq!(entries[0].title.as_deref(), Some("Voice Bridge"));
        assert_eq!(entries[0].priority, SparkyPriority::Urgent);
        Ok(())
    }
}
