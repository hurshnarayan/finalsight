fn main() {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--version")
    {
        let channel = if cfg!(feature = "experimental") {
            "experimental"
        } else {
            "stable"
        };
        println!("lens {} ({channel})", env!("CARGO_PKG_VERSION"));
    }
}
