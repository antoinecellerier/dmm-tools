//! Which form each part of a window takes, and where it goes.
//!
//! A surface describes itself as a tree of [`Node`]s: what it is made of and
//! the ways it can be shown, best first. [`solve`] measures the tree, makes
//! every choice in it for the room there is, and lists what to draw where.
//! Nothing here draws or knows what a leaf is: a [`Host`] measures those.

mod choose;
mod kept;
mod lines;
mod measure;
mod place;
mod size;
mod solve;
mod table;
mod text;
mod tree;

pub use kept::Kept;
pub use measure::{Host, Measure, Size};
pub use place::{Event, Found, Layout, Rect};
pub use solve::{least, solve, solve_and_least, why};
pub use tree::*;
