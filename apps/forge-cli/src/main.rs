//! Headless CLI for FORGE document creation, inspection, PNG/GIF/PSD export, and Asset MCP server.

mod mcp;

use clap::{Parser, Subcommand};
use forge_core::{ForgeResult, init_logging};
use forge_document::Document;
use forge_io::{
    export_gif, export_mp4, export_png, export_psd, load_forge_project, save_forge_project,
};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "forge-cli", version, about = "FORGE Creative Engine CLI")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Create a new blank .forge project.
    New {
        #[arg(long, default_value = "Untitled")]
        name: String,
        #[arg(long, default_value_t = 1280)]
        width: u32,
        #[arg(long, default_value_t = 720)]
        height: u32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Inspect a .forge project's layers, dimensions, and memory usage.
    Info {
        #[arg(short, long)]
        input: PathBuf,
    },
    /// Export an existing .forge project to PNG.
    ExportPng {
        #[arg(short, long)]
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Export an existing .forge project's animation frames to a looping GIF.
    ExportGif {
        #[arg(short, long)]
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Export an existing .forge project to Adobe Photoshop .psd format.
    ExportPsd {
        #[arg(short, long)]
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Export an existing .forge project's animation timeline to .mp4 (requires ffmpeg).
    ExportMp4 {
        #[arg(short, long)]
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Run the built-in stdio MCP server (PolyHaven, Sketchfab, Anime Trace, Project Inspector).
    Mcp,
}

fn main() -> ForgeResult<()> {
    init_logging();
    let cli = Cli::parse();
    match cli.command {
        Commands::New {
            name,
            width,
            height,
            output,
        } => {
            let doc = Document::new(name, width, height)?;
            save_forge_project(&doc, &output)?;
            println!("Created {} ({}x{})", output.display(), width, height);
        }
        Commands::Info { input } => {
            let doc = load_forge_project(&input)?;
            println!(
                "Document: {} ({}x{})",
                doc.name, doc.size.width, doc.size.height
            );
            println!("Layers: {}", doc.layers.len());
            for (i, layer) in doc.layers.iter().enumerate() {
                println!(
                    "  {}. {} (visible={}, opacity={:.0}%, blend={:?})",
                    i + 1,
                    layer.name,
                    layer.visible,
                    layer.opacity * 100.0,
                    layer.blend_mode
                );
            }
            println!(
                "Resident raster tiles: {:.2} MB",
                doc.resident_raster_bytes() as f64 / (1024.0 * 1024.0)
            );
        }
        Commands::ExportPng { input, output } => {
            let doc = load_forge_project(&input)?;
            export_png(&doc, &output)?;
            println!("Exported {}", output.display());
        }
        Commands::ExportGif { input, output } => {
            let doc = load_forge_project(&input)?;
            export_gif(&doc, &output)?;
            println!("Exported GIF {}", output.display());
        }
        Commands::ExportPsd { input, output } => {
            let doc = load_forge_project(&input)?;
            export_psd(&doc, &output)?;
            println!("Exported PSD {}", output.display());
        }
        Commands::ExportMp4 { input, output } => {
            let doc = load_forge_project(&input)?;
            export_mp4(&doc, &output)?;
            println!("Exported MP4 {}", output.display());
        }
        Commands::Mcp => {
            mcp::run_stdio_mcp_server()?;
        }
    }
    Ok(())
}
