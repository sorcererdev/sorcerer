//! Runs of nodes: what one capture name marks in one query match.
//!
//! A capture name written on several nodes of one match marks one run: the text from where the
//! earliest of those nodes starts to where the latest ends, everything between them included.
//! A capture written once is a run of one node. This is how a query says that a unit is more
//! than one node, or that its whole reaches over a signature or a doc comment beside it.
//!
//! Example: Haskell's
//!
//! ```text
//! -- | Closes a table.
//! closeTable :: Int -> Int
//! closeTable n = n + 1
//! ```
//!
//! is three sibling nodes (a haddock, a signature, a function). A pattern that captures all three
//! as `@function.outer` marks one run, lines 1 to 3.

use tree_sitter::Node;

use crate::domain::unit::{Span, lines_of};

/// Where a node or a run starts and ends in the file, in bytes: `start` is the first byte,
/// `end` the byte after the last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ByteRange {
    pub start: usize,
    pub end: usize,
}

impl ByteRange {
    /// The bytes one node covers.
    pub fn of(node: &Node) -> ByteRange {
        ByteRange {
            start: node.start_byte(),
            end: node.end_byte(),
        }
    }

    /// Whether every byte of `inner` is also in this range (a range holds itself).
    pub fn contains(self, inner: ByteRange) -> bool {
        self.start <= inner.start && inner.end <= self.end
    }

    /// Whether the two ranges have no byte in common. Two ranges that only touch, one ending
    /// where the other starts, are apart.
    pub fn is_apart_from(self, other: ByteRange) -> bool {
        self.end <= other.start || other.end <= self.start
    }

    /// Whether the two ranges share some bytes but neither holds the other: what two nodes of
    /// one tree never do, and two runs may.
    ///
    /// Example: bytes 0-10 and 5-20 partly overlap; 0-10 and 2-8 do not (one holds the other),
    /// nor do 0-10 and 10-20 (they are apart).
    pub fn partly_overlaps(self, other: ByteRange) -> bool {
        !self.is_apart_from(other) && !self.contains(other) && !other.contains(self)
    }
}

/// The nodes one capture name marks in one match, in file order, never none.
///
/// Nothing asks the nodes to share a parent: Haskell's first haddock of a file sits outside the
/// declarations its signature is in, and still starts the run.
#[derive(Debug, Clone)]
pub struct NodeRun<'t> {
    nodes: Vec<Node<'t>>,
}

impl<'t> NodeRun<'t> {
    /// The run of these nodes, put in file order with each node once; `None` for no nodes.
    pub fn of(mut nodes: Vec<Node<'t>>) -> Option<NodeRun<'t>> {
        nodes.sort_by_key(|node| {
            (
                node.start_byte(),
                std::cmp::Reverse(node.end_byte()),
                node.id(),
            )
        });
        nodes.dedup_by_key(|node| node.id());
        (!nodes.is_empty()).then_some(NodeRun { nodes })
    }

    /// The nodes, in file order.
    pub fn nodes(&self) -> &[Node<'t>] {
        &self.nodes
    }

    /// The node that starts first.
    pub fn first(&self) -> Node<'t> {
        self.nodes[0]
    }

    /// The node that starts last. For a run of siblings it is also the one that ends last; for
    /// a run whose nodes nest (a node and its child both captured) it is the innermost.
    pub fn last(&self) -> Node<'t> {
        self.nodes[self.nodes.len() - 1]
    }

    /// From where the first node starts to where the latest-ending node ends.
    pub fn bytes(&self) -> ByteRange {
        ByteRange {
            start: self.first().start_byte(),
            end: self.nodes.iter().map(Node::end_byte).max().unwrap_or(0),
        }
    }

    /// The lines the run covers, by the rule of [`lines_of`]: from the first node's first line
    /// to the latest last line of any of its nodes.
    ///
    /// Example: a signature on line 4 and an equation on lines 6-7 give lines 4-7.
    pub fn lines(&self) -> Span {
        Span {
            start: lines_of(&self.first()).start,
            end: self
                .nodes
                .iter()
                .map(|node| lines_of(node).end)
                .max()
                .unwrap_or(0),
        }
    }

    /// Whether the node lies inside the run's bytes (it may be one of its nodes, a node inside
    /// one, or a comment between two of them).
    pub fn holds(&self, node: Node) -> bool {
        self.bytes().contains(ByteRange::of(&node))
    }

    /// Whether the node is itself one of the run's nodes.
    pub fn has_node(&self, node: Node) -> bool {
        self.nodes.iter().any(|own| own.id() == node.id())
    }
}

impl<'t> From<Node<'t>> for NodeRun<'t> {
    /// A run of one node.
    fn from(node: Node<'t>) -> NodeRun<'t> {
        NodeRun { nodes: vec![node] }
    }
}
