use crate::acp::AcpError;
use crate::events::Picture;

pub use crate::acp::{Model, Models, Update};

/// Something that can write a part: a coding agent, or a model reached with an API key.
pub trait Talk {
    fn takes_images(&self) -> bool;
    fn ask(
        &mut self,
        text: &str,
        pictures: &[Picture],
        on_update: &mut dyn FnMut(Update),
    ) -> Result<String, AcpError>;
}
