mod model;
use model::Picker;
use peel::run;

fn main() -> std::io::Result<()> {
    run("Peel · Thread picker", 540, 570, Picker::sample())
}
