fn main() -> std::io::Result<()> {
    println!(
        "{}",
        resource_core::sample(std::env::args().nth(1).as_deref() == Some("--background"))?
    );
    Ok(())
}
