use super::*;
mod page;
pub use page::Edit;
pub(super) use page::Page;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    Storage,
    Address,
    Token,
    Changed,
    Unavailable,
}

pub type Save = Box<dyn FnOnce() -> Result<(), Error> + Send>;
pub type Pending = Box<dyn FnOnce() -> Result<Option<Save>, Error> + Send>;
pub type Present = Arc<dyn Fn(&str) -> Result<Pending, Error> + Send + Sync>;
pub type Read = Arc<dyn Fn() -> Result<Profile, Error> + Send + Sync>;

#[derive(Clone)]
pub struct Profile {
    pub origin: Option<String>,
    pub present: Present,
    pub clear: Arc<dyn Fn() -> Result<(), Error> + Send + Sync>,
}
