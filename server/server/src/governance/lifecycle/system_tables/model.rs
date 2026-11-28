//! The columns published in the activity tables.

#[derive(Clone, Copy)]
pub enum Type {
    Text,
    Long,
}

pub const RUNS: &[(&str, Type)] = &[
    ("id", Type::Text),
    ("kind", Type::Text),
    ("state", Type::Text),
    ("submitted_by", Type::Text),
    ("target", Type::Text),
    ("started", Type::Long),
    ("finished", Type::Long),
    ("queued_ms", Type::Long),
    ("run_ms", Type::Long),
    ("schedule", Type::Text),
    ("pipeline", Type::Text),
];
