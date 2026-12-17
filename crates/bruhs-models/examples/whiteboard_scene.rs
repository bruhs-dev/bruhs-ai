use bruhs_models::whiteboard::benchmark_scene;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let count: usize = args.next().ok_or("pass shape count")?.parse()?;
    let path = args.next().ok_or("pass output path")?;
    let scene = benchmark_scene(count)?;
    let bytes = serde_json::to_vec(&scene)?;
    #[expect(
        clippy::disallowed_methods,
        reason = "This native example writes the requested output file outside the portable library"
    )]
    std::fs::write(path, bytes)?;
    Ok(())
}
