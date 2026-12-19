fn main() {
    let text = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    match local_voice::insert::type_text(&text) {
        Ok(count) => println!("typed {count} character(s)"),
        Err(error) => {
            eprintln!("error: {error:#}");
            std::process::exit(1);
        }
    }
}
