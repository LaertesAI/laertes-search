//! stdio entry point: one JSON-RPC message per line, answers on stdout.

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    laertes_search::rpc::serve(stdin.lock(), stdout, laertes_search::rpc::MAX_LINE_BYTES).await
}