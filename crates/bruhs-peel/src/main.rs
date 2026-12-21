fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    match (args.next(), args.next(), args.next()) {
        #[cfg(feature = "test-support")]
        (Some(flag), None, None) if flag == "--live" => bruhs_peel::preview::run(),
        (None, None, None) => peel::run(
            "Bruhs (Peel sidebar trial)",
            1280,
            640,
            bruhs_peel::sidebar(),
        ),
        (Some(flag), Some(path), None) if flag == "--snapshot" => {
            let model = bruhs_peel::open_snapshot(std::path::Path::new(&path))?;
            peel::run("Bruhs (offline workspace)", 1280, 900, model)
        }
        (Some(flag), Some(path), Some(save))
            if flag == "--snapshot" && save == "--save-copy" && args.len() == 1 =>
        {
            let copy = args.next().expect("checked output path");
            let model = bruhs_peel::open_workspace_copy(
                std::path::Path::new(&path),
                std::path::Path::new(&copy),
            )?;
            peel::run("Bruhs (workspace copy)", 1280, 900, model)
        }
        _ => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Usage: bruhs-peel [--snapshot <desktop-state.json> [--save-copy <new.json>]]",
        )),
    }
}
