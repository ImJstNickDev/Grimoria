//! The declarative RTDungeon interpreter. It has no database, clock, or I/O dependencies.
mod expression;
mod graph;
mod state;

pub use graph::{CompiledGraph, ReferenceKind, registry};
pub use state::{Action, Actor, Effect, EffectKind, State};

#[cfg(test)]
use state::SequenceResult;

#[cfg(test)]
mod tests;
