//! CLI argument definitions using clap derive macros.

use clap::{Parser, Subcommand};

#[derive(Parser, Debug, Clone)]
#[command(
    name = "wireclaw",
    version,
    about = "Local HTTP proxy that captures, replays, and inspects API traffic",
    long_about = "wireclaw — an API request logger & replay engine.\n\
        Spins up a local HTTP proxy, captures every request/response into SQLite,\n\
        and gives you a terminal-native interface to search, replay, and export."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,

    #[arg(
        long,
        global = true,
        default_value = "127.0.0.1:8080",
        env = "WIRECLAW_ADDR"
    )]
    pub addr: String,

    #[arg(
        long,
        global = true,
        default_value = "~/.config/wireclaw/config.toml",
        env = "WIRECLAW_CONFIG"
    )]
    pub config: String,

    #[arg(long, global = true, default_value = "info")]
    pub log_level: String,
}

#[derive(Subcommand, Debug, Clone)]
pub enum Commands {
    #[command(about = "Start the HTTP proxy and capture traffic")]
    Capture {
        #[arg(short, long, default_value = "default")]
        session: String,

        #[arg(long, default_value_t = false)]
        verbose: bool,

        #[arg(long, default_value_t = false)]
        intercept: bool,

        #[arg(long)]
        intercept_rule: Option<String>,

        #[arg(long, default_value_t = false)]
        dashboard: bool,

        #[arg(long, default_value = "127.0.0.1:8746")]
        dashboard_addr: String,
    },

    #[command(about = "Replay a previously captured request")]
    Replay {
        #[arg(short, long)]
        id: Option<String>,

        #[arg(short, long, default_value = "default")]
        session: String,

        #[arg(long, default_value_t = 1)]
        count: u32,

        #[arg(long, default_value_t = false)]
        dry_run: bool,

        #[arg(long, default_value_t = false)]
        diff: bool,

        #[arg(long, default_value_t = false)]
        edit: bool,

        #[arg(short, long)]
        filter: Option<String>,

        #[arg(long)]
        chain: Option<String>,

        #[arg(long)]
        pre_script: Option<String>,

        #[arg(long)]
        post_script: Option<String>,
    },

    #[command(about = "List captured requests in a session")]
    List {
        #[arg(short, long, default_value = "default")]
        session: String,

        #[arg(short, long, default_value = "50")]
        limit: usize,

        #[arg(long, default_value_t = false)]
        headers: bool,

        #[arg(long, default_value_t = false)]
        bodies: bool,
    },

    #[command(about = "Search captured requests by pattern")]
    Search {
        #[arg(short, long)]
        query: String,

        #[arg(short, long, default_value = "default")]
        session: String,

        #[arg(long, default_value = "path")]
        field: String,
    },

    #[command(about = "Export captured traffic")]
    Export {
        #[arg(short, long)]
        format: ExportFormat,

        #[arg(short, long, default_value = "default")]
        session: String,

        #[arg(short, long)]
        output: Option<String>,
    },

    #[command(about = "Launch the interactive terminal UI")]
    Tui {
        #[arg(short, long, default_value = "default")]
        session: String,
    },

    #[command(about = "Show session statistics and metrics")]
    Stats {
        #[arg(short, long, default_value = "default")]
        session: String,
    },

    #[command(about = "Initialize configuration file")]
    Init,

    #[command(about = "Certificate authority management")]
    Ca {
        #[command(subcommand)]
        command: CaCommands,
    },

    #[command(about = "Launch the web dashboard for real-time traffic visualization")]
    Dashboard {
        #[arg(short, long, default_value = "default")]
        session: String,

        #[arg(long, default_value = "127.0.0.1:8746")]
        addr: String,
    },

    #[command(about = "Compare two captured requests side-by-side")]
    Diff {
        #[arg(short, long)]
        a: String,

        #[arg(short, long)]
        b: String,

        #[arg(short, long, default_value = "default")]
        session: String,
    },

    #[command(about = "Generate OpenAPI spec from captured traffic")]
    Openapi {
        #[arg(short, long, default_value = "default")]
        session: String,

        #[arg(short, long)]
        output: Option<String>,
    },

    #[command(about = "Replay a WebSocket conversation from captured frames")]
    WsReplay {
        #[arg(short, long)]
        id: String,

        #[arg(short, long, default_value = "default")]
        session: String,

        #[arg(long, default_value_t = 0)]
        delay_ms: u64,
    },
}

#[derive(clap::Subcommand, Debug, Clone)]
pub enum CaCommands {
    #[command(about = "Generate a new CA certificate (or show existing)")]
    Generate,

    #[command(about = "Print the CA certificate PEM")]
    Show,
}

#[derive(clap::ValueEnum, Debug, Clone, Copy)]
pub enum ExportFormat {
    Har,
    Curl,
    Raw,
    Postman,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_accepts_global_options_after_the_subcommand() {
        let cli = Cli::try_parse_from([
            "wireclaw",
            "capture",
            "--addr",
            "127.0.0.1:9000",
            "--config",
            "settings.toml",
            "--log-level",
            "debug",
            "--session",
            "integration",
            "--verbose",
            "--intercept",
            "--intercept-rule",
            "method=POST",
            "--dashboard",
            "--dashboard-addr",
            "127.0.0.1:9746",
        ])
        .unwrap();

        assert_eq!(cli.addr, "127.0.0.1:9000");
        assert_eq!(cli.config, "settings.toml");
        assert_eq!(cli.log_level, "debug");
        match cli.command {
            Commands::Capture {
                session,
                verbose,
                intercept,
                intercept_rule,
                dashboard,
                dashboard_addr,
            } => {
                assert_eq!(session, "integration");
                assert!(verbose);
                assert!(intercept);
                assert_eq!(intercept_rule.as_deref(), Some("method=POST"));
                assert!(dashboard);
                assert_eq!(dashboard_addr, "127.0.0.1:9746");
            }
            command => panic!("expected capture command, got {command:?}"),
        }
    }

    #[test]
    fn replay_maps_all_mode_and_script_flags() {
        let cli = Cli::try_parse_from([
            "wireclaw",
            "replay",
            "--id",
            "request-1",
            "--session",
            "recorded",
            "--count",
            "3",
            "--dry-run",
            "--diff",
            "--edit",
            "--filter",
            "status=200",
            "--chain",
            "request-1:",
            "--pre-script",
            "before.lua",
            "--post-script",
            "after.lua",
        ])
        .unwrap();

        match cli.command {
            Commands::Replay {
                id,
                session,
                count,
                dry_run,
                diff,
                edit,
                filter,
                chain,
                pre_script,
                post_script,
            } => {
                assert_eq!(id.as_deref(), Some("request-1"));
                assert_eq!(session, "recorded");
                assert_eq!(count, 3);
                assert!(dry_run);
                assert!(diff);
                assert!(edit);
                assert_eq!(filter.as_deref(), Some("status=200"));
                assert_eq!(chain.as_deref(), Some("request-1:"));
                assert_eq!(pre_script.as_deref(), Some("before.lua"));
                assert_eq!(post_script.as_deref(), Some("after.lua"));
            }
            command => panic!("expected replay command, got {command:?}"),
        }
    }

    #[test]
    fn export_rejects_an_unknown_format() {
        let error = Cli::try_parse_from(["wireclaw", "export", "--format", "yaml"]).unwrap_err();
        let message = error.to_string();

        assert_eq!(error.kind(), clap::error::ErrorKind::InvalidValue);
        assert!(message.contains("invalid value 'yaml'"));
        assert!(message.contains("har"));
        assert!(message.contains("postman"));
    }
}
