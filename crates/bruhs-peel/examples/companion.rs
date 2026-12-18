#[path = "support/catalog.rs"]
mod catalog;

fn main() -> std::io::Result<()> {
    peel::run("Bruhs (offline companion)", 390, 844, catalog::sample())
}
