mod commands;
mod core;
mod libs;
mod utils;

fn main() {
    let version = commands::version::text();
    let action = commands::cli::arguments::parse(version);
    let result = match action {
        commands::cli::arguments::Action::Run(cli) => commands::cli::dispatch::run(cli),
        commands::cli::arguments::Action::Version => {
            let output = commands::version::run();
            Ok(output)
        }
    };
    match result {
        Ok(output) => {
            for warning in output.warnings {
                eprintln!("warning: {warning}");
            }
            print!("{}", output.text);
            if !output.success {
                std::process::exit(1);
            }
        }
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    }
}
