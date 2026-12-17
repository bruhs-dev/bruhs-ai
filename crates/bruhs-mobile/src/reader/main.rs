use bruhs_peel::companion::paired::Paired;

#[cfg(target_os = "ios")]
mod inputs;
#[cfg(all(feature = "peel-actions", any(test, target_os = "ios")))]
mod relay;
mod service;
#[cfg(any(target_os = "ios", test))]
mod setup;

fn main() -> std::io::Result<()> {
    let app = Paired::new(service::computers);
    #[cfg(target_os = "ios")]
    let app = app
        .with_pairing(setup::present)
        .with_pairing_links(setup::offer)
        .with_restore(service::restore);
    #[cfg(all(target_os = "ios", feature = "peel-actions"))]
    let app = app
        .with_task_host(setup::task_host)
        .with_relay(relay::reader());
    peel::run("Bruhs", 390, 844, app)
}
