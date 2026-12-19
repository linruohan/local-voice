fn main() {
    match local_voice::hotkey::capture_key(std::time::Duration::from_secs(10)) {
        Ok(spec) => println!("{}", spec.label()),
        Err(error) => {
            eprintln!("error: {error:#}");
            std::process::exit(1);
        }
    }
}
