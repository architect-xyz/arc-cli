//! `arc provider`: the commands of a seller on the Architect Inference
//! exchange. `arc enable provider` installs this program, and `arc` starts it.

mod client;
mod manage;
mod models;
mod money;
mod providers;
mod reservations;
mod rows;
mod view;

use anyhow::Result;
use clap::{Parser, Subcommand};
use client::Client;
use manage::{ListingCommand, PriceCommand};
use providers::Provider;
use reservations::QuoteArgs;

#[derive(Parser)]
#[command(
    name = "arc provider",
    bin_name = "arc provider",
    version,
    about = "Answer reservation requests and manage your provider",
    after_help = "Sign in first with `arc login --provider`."
)]
struct Cli {
    /// The handle of the provider. The default is the only provider of the workspace.
    #[arg(
        long,
        short,
        global = true,
        env = "INFERENCE_PROVIDER",
        value_name = "PROVIDER"
    )]
    provider: Option<String>,
    /// Print the answer as JSON
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List the providers that this sign-in acts for
    List,
    /// List the reservation requests that are open
    Requests {
        /// Also list the closed requests
        #[arg(long)]
        all: bool,
    },
    /// Show one request, its terms and your quote
    Request {
        /// The id of the request, or the start of it
        request: String,
    },
    /// Offer prices for a request. The buyer can accept the quote at once.
    Quote(QuoteArgs),
    /// Decline a request
    Decline {
        /// The id of the request, or the start of it
        request: String,
        /// A note to the buyer
        #[arg(long, short)]
        message: Option<String>,
        /// Decline without a question
        #[arg(long, short)]
        yes: bool,
    },
    /// Read the conversation about your quote
    Messages {
        /// The id of the request, or the start of it
        request: String,
    },
    /// Send a message to the buyer about your quote
    Reply {
        /// The id of the request, or the start of it
        request: String,
        text: String,
    },
    /// List each revision of your quote
    Revisions {
        /// The id of the request, or the start of it
        request: String,
    },
    /// List the reservation contracts
    Contracts,
    /// Link a deployment to a contract, so that it serves the buyer
    Link {
        /// The id of the contract, or the start of it
        contract: String,
        /// The name or the id of the deployment
        deployment: String,
        /// Link without a question
        #[arg(long, short)]
        yes: bool,
    },
    /// List the deployments of the provider
    Deployments,
    /// List, post and close listings, which a buyer buys with no quote
    Listings {
        #[command(subcommand)]
        command: Option<ListingCommand>,
    },
    /// List, set and remove bulk prices, which are a guide and not an offer
    BulkPrices {
        #[command(subcommand)]
        command: Option<PriceCommand>,
    },
    /// Disconnect the agent of the provider and take its offers out of the market
    Pause {
        /// Pause without a question
        #[arg(long, short)]
        yes: bool,
    },
    /// Take new jobs again after a pause
    Resume,
}

#[tokio::main]
async fn main() {
    if let Err(e) = run(Cli::parse()).await {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> Result<()> {
    let json = cli.json;
    let client = Client::from_env()?;
    if let Command::List = cli.command {
        return providers::list(&client, json).await;
    }
    let provider = Provider::pick(&client, cli.provider).await?;
    let provider = &provider;
    match cli.command {
        Command::List => Ok(()),
        Command::Requests { all } => reservations::requests(provider, all, json).await,
        Command::Request { request } => reservations::show(provider, &request, json).await,
        Command::Quote(args) => reservations::quote(provider, args, json).await,
        Command::Decline {
            request,
            message,
            yes,
        } => reservations::decline(provider, &request, message, yes, json).await,
        Command::Messages { request } => reservations::messages(provider, &request, json).await,
        Command::Reply { request, text } => {
            reservations::reply(provider, &request, &text, json).await
        }
        Command::Revisions { request } => reservations::revisions(provider, &request, json).await,
        Command::Contracts => reservations::contracts(provider, json).await,
        Command::Link {
            contract,
            deployment,
            yes,
        } => manage::link(provider, &contract, &deployment, yes, json).await,
        Command::Deployments => manage::deployments(provider, json).await,
        Command::Listings { command } => {
            manage::listings(provider, command.unwrap_or_default(), json).await
        }
        Command::BulkPrices { command } => {
            manage::bulk_prices(provider, command.unwrap_or_default(), json).await
        }
        Command::Pause { yes } => manage::pause(provider, yes, json).await,
        Command::Resume => manage::resume(provider, json).await,
    }
}
