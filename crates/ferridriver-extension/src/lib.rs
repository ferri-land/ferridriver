//! Extensions: programs that add to ferridriver without being trusted with it.
//!
//! An extension is one module whose default export says what it is, what it adds
//! and what it needs. [`Program::load`] reads that in a realm that has nothing,
//! so finding out what an extension wants takes no trust in it, and checks it
//! against what the user granted. An [`Instance`] then runs it in a realm of its
//! own, which holds what was granted and nothing else: what an extension may not
//! use is absent rather than refusing, and no object of one realm reaches
//! another.

mod command;
mod declaration;
mod error;
mod hooks;
mod host;
mod instance;
mod lock;
mod module;
mod permissions;
mod program;
mod realm;
mod reporter;
mod reporter_events;
mod secrets;
mod words;

pub use declaration::{
  CommandDeclaration, Declaration, HookDeclaration, HookFilter, ReporterDeclaration, ToolDeclaration, ToolHints,
};
pub use error::{Error, Result};
pub use ferrijs::Cancel;
pub use hooks::Hooks;
pub use host::{Extension, Host, Setup, Tool};
pub use instance::{Calling, Instance};
pub use permissions::{Grant, PageAccess, Permissions};
pub use program::Program;
pub use realm::Resources;
pub use reporter::ExtensionReporters;
pub use words::usage;
