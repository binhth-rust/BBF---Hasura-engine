use anyhow::{Context, Result};
use clap::Parser;
use std::path::PathBuf;

pub mod ndc_types;
pub mod opendd_types;
pub mod generator;

use generator::OpenDDGenerator;

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// NDC connector introspect URL
    #[arg(short, long)]
    introspect_url: String,

    /// Data connector name
    #[arg(short = 'n', long, default_value = "connector")]
    connector_name: String,

    /// Data connector URL (for runtime)
    #[arg(short = 'u', long)]
    connector_url: String,

    /// Output file path
    #[arg(short, long, default_value = "open_dd.json")]
    output: PathBuf,

    /// Subgraph name
    #[arg(short, long, default_value = "app")]
    subgraph: String,

    /// Enable permissions generation
    #[arg(long, default_value = "false")]
    enable_permissions: bool,

    /// Admin role name for permissions
    #[arg(long, default_value = "admin")]
    admin_role: String,

    /// Enable subscriptions
    #[arg(long, default_value = "true")]
    enable_subscriptions: bool,

    /// Subscription polling interval in milliseconds
    #[arg(long, default_value = "1000")]
    polling_interval_ms: u64,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    println!("🔍 Introspecting NDC connector at: {}", args.introspect_url);

    // Fetch schema from introspect endpoint
    let client = reqwest::Client::new();
    let response = client
        .get(&args.introspect_url)
        .send()
        .await
        .context("Failed to fetch introspect data")?;

    if !response.status().is_success() {
        anyhow::bail!(
            "Introspect request failed with status: {}",
            response.status()
        );
    }

    let schema_response: ndc_types::SchemaResponse = response
        .json()
        .await
        .context("Failed to parse introspect response")?;

    println!("✅ Schema fetched successfully");
    println!(
        "   - Scalar types: {}",
        schema_response.schema.scalar_types.len()
    );
    println!(
        "   - Object types: {}",
        schema_response.schema.object_types.len()
    );
    println!(
        "   - Collections: {}",
        schema_response.schema.collections.len()
    );
    println!(
        "   - Functions: {}",
        schema_response.schema.functions.len()
    );
    println!(
        "   - Procedures: {}",
        schema_response.schema.procedures.len()
    );

    // Generate OpenDD configuration
    let generator = OpenDDGenerator::new(
        args.connector_name,
        args.connector_url,
        args.subgraph,
        args.enable_permissions,
        args.admin_role,
        args.enable_subscriptions,
        args.polling_interval_ms,
    );

    println!("\n🔨 Generating OpenDD configuration...");
    let opendd = generator.generate(schema_response.schema)?;

    // Write to file
    let json = serde_json::to_string_pretty(&opendd)
        .context("Failed to serialize OpenDD configuration")?;

    std::fs::write(&args.output, json)
        .context("Failed to write output file")?;

    println!("✅ OpenDD configuration generated successfully");
    println!("   Output: {}", args.output.display());
    println!("\n📊 Generated objects:");
    for subgraph in &opendd.subgraphs {
        println!("   Subgraph '{}': {} objects", subgraph.name, subgraph.objects.len());
    }

    Ok(())
}
