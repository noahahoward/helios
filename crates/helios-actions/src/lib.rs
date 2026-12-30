//! What a model may ask for on the screen, in which form, and which of it needs the user's yes. Nothing here acts.
#![forbid(unsafe_code)]
pub mod action;
pub mod groups;
pub mod keys;
pub mod risk;
pub mod text;

pub use action::{Action, Choices, Side, Step};
pub use groups::Group;
pub use keys::Combo;
pub use risk::{Assessment, Category, Facts, File, Level, Target, assess};

/// What a control is, on every system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Button,
    Link,
    Field,
    TextArea,
    SecureField,
    Checkbox,
    Radio,
    Popup,
    MenuItem,
    Tab,
    Row,
    Cell,
    Slider,
    Stepper,
    Disclosure,
    Image,
    Text,
    Heading,
    List,
    Table,
    Area,
    Group,
    /// Text that was recognised in a picture.
    SeenText,
    Other,
}
