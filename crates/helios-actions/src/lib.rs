//! What a model may ask for on the screen, in which form, and which of it needs the user's yes. Nothing here acts.
#![forbid(unsafe_code)]
pub mod action;
pub mod files;
mod foreign;
pub mod groups;
pub mod keys;
pub mod risk;
pub mod text;
pub mod vaults;
pub mod words;

pub use action::{Action, Choices, Side, Step, is_keypad};
pub use files::File;
pub use groups::Group;
pub use keys::Combo;
pub use risk::{
    Assessment, Category, Facts, IS_A_PERSON, Level, Pressed, Save, Target, assess, has_no_name, is_known_command, is_known_control, is_known_harmless, pressed,
};

/// What a control is, on every system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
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
    /// A symbol at the right of the menu bar that may do anything at once, and not only open a menu.
    Symbol,
    #[default]
    Other,
}

impl Role {
    /// Its words are the name of something, and pressing it does not do what they say. Everything else counts as a command, also
    /// kinds that are added later.
    pub fn is_content(self) -> bool {
        matches!(self, Role::Row | Role::Cell | Role::Text | Role::Heading | Role::Field | Role::TextArea | Role::List | Role::Table | Role::Area)
    }
}
