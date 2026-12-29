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
    /// Initialize a new Boelen project (Phase 1)
    Init {
        /// Project directory name
        name: String,
    },
    /// Run the development server with hot reload (Phase 2 & 4)
    Dev,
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
    /// Compile the project into a native release binary (Phase 1 & 4)
    Build {
        /// Build with release optimizations
        #[arg(long)]
        release: bool,
    },
    /// Replay a recorded epoch crash snapshot (Phase 4)
    Replay {
        /// Crash ID from `.boelen/crashes/<id>.bcrash`
        id: String,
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
        Commands::Init { name } => {
            println!("boelen init `{name}` is scheduled for Phase 1.");
            Ok(())
        }
        Commands::Dev => {
            println!("boelen dev is scheduled for Phase 2.");
            Ok(())
        }
        Commands::Add { package } => {
            println!("boelen add `{package}` is scheduled for Phase 3.");
            Ok(())
        }
        Commands::Build { release } => {
            println!("boelen build (release={release}) is scheduled for Phase 1.");
            Ok(())
        }
        Commands::Replay { id } => {
            println!("boelen replay `{id}` is scheduled for Phase 4.");
            Ok(())
        }
    }
}
