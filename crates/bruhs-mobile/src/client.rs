#[cfg(feature = "gpui")]
include!("main.rs");

#[cfg(not(feature = "gpui"))]
include!("reader/main.rs");
