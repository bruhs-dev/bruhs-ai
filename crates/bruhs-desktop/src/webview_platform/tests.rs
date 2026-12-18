use super::{linux_backend, LinuxBackend};

#[test]
fn linux_selects_an_inline_capable_parent_in_xwayland_sessions() {
    assert_eq!(linux_backend(true, true, false), LinuxBackend::X11);
    assert_eq!(linux_backend(true, false, false), LinuxBackend::X11);
    assert_eq!(
        linux_backend(false, true, false),
        LinuxBackend::WaylandWithoutX11
    );
    assert_eq!(linux_backend(true, true, true), LinuxBackend::Headless);
    assert_eq!(linux_backend(false, false, false), LinuxBackend::Headless);
}
