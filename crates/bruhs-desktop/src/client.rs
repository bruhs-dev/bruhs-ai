#[cfg(feature = "gpui")]
mod views;
#[cfg(feature = "gpui")]
include!("main.rs");

#[cfg(not(feature = "gpui"))]
include!("peel.rs");
