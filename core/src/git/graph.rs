// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GraphPosition {
    pub row: usize,
    pub lane: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphNodeKind {
    Normal,
    Merge,
    Root,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphEdgeKind {
    FirstParent,
    AdditionalParent,
}
