#![deny(unsafe_code)]

mod archive;
mod clipboard;
mod create;
mod error;
mod fable;
mod git;
mod imagegen;
mod util;
mod worker;

pub mod cli;

use cli::{Cli, Command};
use error::{Error, Result};

/// Execute one parsed command.
pub fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Create(arguments) => create::run(arguments),
        Command::Archive(arguments) => archive::run(arguments),
        Command::Fable(arguments) => fable::run(arguments.effort, &prompt(arguments.prompt)?),
        Command::Imagegen(mut arguments) => {
            let prompt = prompt(arguments.prompt.take())?;
            imagegen::run(arguments, &prompt)
        }
    }
}

fn prompt(argument: Option<String>) -> Result<String> {
    let prompt = match argument {
        Some(prompt) => prompt,
        None => std::io::read_to_string(std::io::stdin())?,
    };
    if prompt.trim().is_empty() {
        return Err(Error::usage("provide a nonempty prompt as an argument or on stdin"));
    }
    Ok(prompt)
}
