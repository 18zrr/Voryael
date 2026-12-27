//! Main entry point for the Voryael terminal.
//!
//! Standalone host harness. Its no_std library defaults to a temporary ext4
//! namespace; the desktop console uses the kernel's active mount.

#![deny(warnings)]

use std::io::{self, BufRead, Write};

use terminal::Terminal;

fn main() {
    let mut terminal = Terminal::new();

    println!("Welcome to Voryael Terminal");
    println!("Type 'help' for available commands, 'exit' to quit.");

    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(line) => line,
            Err(error) => {
                eprintln!("Error reading input: {}", error);
                break;
            }
        };

        print!("{}", terminal.get_prompt());
        let _ = io::stdout().flush();

        match terminal.process_line(&line) {
            Ok(output) => {
                if !output.is_empty() {
                    println!("{}", output);
                }
            }
            Err(error) => {
                if error == "Exiting terminal" {
                    break;
                }
                eprintln!("Error: {}", error);
            }
        }
    }
}
