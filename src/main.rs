//! stdio entry point: one JSON-RPC message per line, answers on stdout.

use std::io::{BufRead, Write};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut input = stdin.lock();
    let mut buf = String::new();
    loop {
        buf.clear();
        if input.read_line(&mut buf)? == 0 {
            break;
        }
        let line = buf.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(response) = laertes_search::rpc::handle(line).await {
            if writeln!(stdout, "{response}").is_err() {
                break;
            }
            let _ = stdout.flush();
        }
    }
    Ok(())
}