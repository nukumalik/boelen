mod commands;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "boelen",
    version,
    about = "Boelen v0.1 — Pythonic systems language & runtime"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Initialize a new Boelen project
    Init {
        /// Project directory name
        name: String,
    },
    /// Run the development server with hot reload and Type Profiler
    Dev {
        /// Bind address
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Bind port
        #[arg(long, default_value_t = 8000)]
        port: u16,
    },
    /// Run the Day-1 production edge server (`boelen-http` + Unified Edge Middleware)
    Serve {
        /// Bind address
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Bind port
        #[arg(long, default_value_t = 8000)]
        port: u16,
        /// Allowed CORS origin (repeatable; managed centrally at the edge)
        #[arg(long)]
        cors_origin: Vec<String>,
    },
    /// Add a dependency via uv / native substitution (Phase 3)
    Add {
        /// Package name to add
        package: String,
    },
    /// Check local toolchain and OS sandbox readiness
    Doctor {
        /// Show Migration Heat Map for Tier 2 functions (Phase 4)
        #[arg(long)]
        perf: bool,
    },
    /// Compile the project into a native release binary
    Build {
        /// Build with release optimizations
        #[arg(long)]
        release: bool,
        /// Allow building/running when types.lock sets mode="enforce" without kernel sandboxing
        #[arg(long)]
        allow_unsandboxed_py: bool,
    },
    /// Replay a recorded epoch crash snapshot (Phase 4)
    Replay {
        /// Crash ID from `.boelen/crashes/<id>.bcrash`
        id: String,
    },
    /// Profile `@py` routes into CPU_BOUND, IO_OR_WAIT_BOUND, or MIXED (ADR-06)
    Advise {
        /// Path to a JSON telemetry dump (`TelemetryDump`)
        #[arg(long, default_value = ".boelen/advise.json")]
        input: String,
        /// Output recommendations as JSON
        #[arg(long)]
        json: bool,
        /// Indicate 100% sampling recording mode
        #[arg(long)]
        record: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Doctor { perf } => {
            let code = commands::doctor::run(perf)?;
            if code != 0 {
                std::process::exit(code);
            }
            Ok(())
        }
        Commands::Init { name } => commands::init::run(&name),
        Commands::Dev { host, port } => commands::dev::run(&host, port),
        Commands::Serve {
            host,
            port,
            cors_origin,
        } => commands::serve::run(&host, port, cors_origin),
        Commands::Add { package } => commands::add::run(&package),
        Commands::Build {
            release,
            allow_unsandboxed_py,
        } => commands::build::run(release, allow_unsandboxed_py),
        Commands::Replay { id } => commands::replay::run(&id),
        Commands::Advise {
            input,
            json,
            record,
        } => commands::advise::run(&input, json, record),
    }
}
