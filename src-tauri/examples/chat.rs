//! The manual check for S3 with real Codex: two turns in one thread, then a third turn stopped mid-answer.
//! `cargo run --example chat`. Prints the answers and timings; nothing about the account.
use agent_workspace::codex::{Conversation, DEFAULT_TIMEOUT};
use std::sync::Arc;
use std::time::Instant;

fn turn(chat: &Conversation, text: &str) {
    let started = Instant::now();
    let mut first = None;
    let mut pieces = 0;
    let answer = chat.send(text, DEFAULT_TIMEOUT, |_| {
        first.get_or_insert(started.elapsed());
        pieces += 1;
    });
    println!("> {text}");
    match answer {
        Ok(text) => println!("{text}"),
        Err(e) => println!("error: {e}"),
    }
    let first = first.map_or("-".into(), |d| format!("{:.2} s", d.as_secs_f64()));
    println!("  [{pieces} pieces, first after {first}, done after {:.2} s]\n", started.elapsed().as_secs_f64());
}

fn main() {
    let started = Instant::now();
    let chat = match Conversation::start("codex", DEFAULT_TIMEOUT) {
        Ok(chat) => Arc::new(chat),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    println!("[started in {:.2} s]\n", started.elapsed().as_secs_f64());
    turn(&chat, "My name is Nib. Reply in one short sentence: what time is it?");
    turn(&chat, "What is my name? Answer in one word.");

    // third turn: stop it once the first piece arrives, and time how long the turn takes to end
    let text = "Count slowly from 1 to 200, one number per line.";
    let (first, got_first) = std::sync::mpsc::channel();
    let worker = {
        let chat = chat.clone();
        std::thread::spawn(move || chat.send(text, DEFAULT_TIMEOUT, |_| { let _ = first.send(()); }))
    };
    let _ = got_first.recv();
    let asked = Instant::now();
    chat.stop();
    let result = worker.join().unwrap();
    println!("> {text}\n  [stop → turn ended in {:.3} s: {}]", asked.elapsed().as_secs_f64(), match result {
        Ok(_) => "finished before the stop".to_string(),
        Err(e) => e.to_string(),
    });
    let closing = Instant::now();
    chat.close();
    println!("[closed in {:.3} s]", closing.elapsed().as_secs_f64());
}
