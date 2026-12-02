//! One real question to Codex: `cargo run --example ask -- "what time is it?"`
//! Prints the answer and how long it took; nothing about the account.
fn main() {
    let text = std::env::args().nth(1).unwrap_or_else(|| "what time is it?".into());
    let started = std::time::Instant::now();
    match agent_workspace::codex::ask("codex", &text, agent_workspace::codex::DEFAULT_TIMEOUT) {
        Ok(answer) => println!("{answer}\n({:.1} s)", started.elapsed().as_secs_f64()),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
