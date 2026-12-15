use xdog::cli::{self, FetchBackend, SystemBackend};

pub fn run_main_with(args: Vec<String>, backend: &mut dyn FetchBackend) -> i32 {
    let result = cli::run(args, backend);
    if !result.stdout.is_empty() {
        print!("{}", result.stdout)
    }
    if !result.stderr.is_empty() {
        eprintln!("{}", result.stderr)
    }
    result.code
}
fn main() {
    let code = run_main_with(std::env::args().collect(), &mut SystemBackend);
    std::process::exit(code)
}

#[cfg(test)]
#[path = "main/test.rs"]
mod test;
