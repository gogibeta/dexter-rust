#[tokio::main]
async fn main() {
    let _ = dotenvy::dotenv();
    std::process::exit(dexter::cli::run().await);
}
