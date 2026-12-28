//! Cycle-safe DAG Node Graph evaluator for Shader, Compositor, and Geometry nodes.

use serde::{Deserialize, Serialize};

/// Supported node operations in FORGE's procedural node graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum NodeKind {
    Scalar(f32),
    Color([f32; 4]),
    Checkerboard { scale: f32 },
    Mix { factor: f32 },
    Multiply,
    Output,
}

impl NodeKind {
    #[must_use]
    pub const fn title(&self) -> &'static str {
        match self {
            Self::Scalar(_) => "Scalar",
            Self::Color(_) => "Color",
            Self::Checkerboard { .. } => "Checkerboard",
            Self::Mix { .. } => "Mix",
            Self::Multiply => "Multiply",
            Self::Output => "Material Output",
        }
    }
}

/// A single node in a [`NodeGraph`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: u32,
    pub kind: NodeKind,
    pub pos: [f32; 2],
}

/// Directed connection from `from_node` output to `to_node` input slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeLink {
    pub from_node: u32,
    pub to_node: u32,
    pub to_slot: usize,
}

/// Serializable node graph with cycle-safe RGBA evaluation at `(u, v)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeGraph {
    pub nodes: Vec<GraphNode>,
    pub links: Vec<NodeLink>,
}

impl Default for NodeGraph {
    fn default() -> Self {
        Self {
            nodes: vec![
                GraphNode {
                    id: 1,
                    kind: NodeKind::Checkerboard { scale: 6.0 },
                    pos: [20.0, 40.0],
                },
                GraphNode {
                    id: 2,
                    kind: NodeKind::Color([0.18, 0.58, 0.95, 1.0]),
                    pos: [20.0, 150.0],
                },
                GraphNode {
                    id: 3,
                    kind: NodeKind::Multiply,
                    pos: [200.0, 90.0],
                },
                GraphNode {
                    id: 4,
                    kind: NodeKind::Output,
                    pos: [370.0, 90.0],
                },
            ],
            links: vec![
                NodeLink {
                    from_node: 1,
                    to_node: 3,
                    to_slot: 0,
                },
                NodeLink {
                    from_node: 2,
                    to_node: 3,
                    to_slot: 1,
                },
                NodeLink {
                    from_node: 3,
                    to_node: 4,
                    to_slot: 0,
                },
            ],
        }
    }
}

impl NodeGraph {
    /// Evaluate the final [`NodeKind::Output`] color at normalized UV `(u, v)`.
    #[must_use]
    pub fn evaluate_output(&self, u: f32, v: f32) -> [f32; 4] {
        let Some(out_node) = self
            .nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::Output))
        else {
            return [0.5, 0.5, 0.5, 1.0];
        };
        self.eval_node(out_node.id, u, v, 0)
    }

    fn input_color(
        &self,
        node_id: u32,
        slot: usize,
        u: f32,
        v: f32,
        depth: u8,
    ) -> Option<[f32; 4]> {
        let link = self
            .links
            .iter()
            .find(|l| l.to_node == node_id && l.to_slot == slot)?;
        Some(self.eval_node(link.from_node, u, v, depth + 1))
    }

    fn eval_node(&self, node_id: u32, u: f32, v: f32, depth: u8) -> [f32; 4] {
        if depth > 16 {
            return [1.0, 0.0, 1.0, 1.0];
        }
        let Some(node) = self.nodes.iter().find(|n| n.id == node_id) else {
            return [0.0, 0.0, 0.0, 1.0];
        };
        match &node.kind {
            NodeKind::Scalar(s) => [*s, *s, *s, 1.0],
            NodeKind::Color(c) => *c,
            NodeKind::Checkerboard { scale } => {
                let s = scale.max(1.0);
                let cx = (u * s).floor() as i32;
                let cy = (v * s).floor() as i32;
                if (cx + cy).rem_euclid(2) == 0 {
                    [0.95, 0.95, 0.97, 1.0]
                } else {
                    [0.20, 0.22, 0.26, 1.0]
                }
            }
            NodeKind::Mix { factor } => {
                let a = self
                    .input_color(node_id, 0, u, v, depth)
                    .unwrap_or([0.0, 0.0, 0.0, 1.0]);
                let b = self
                    .input_color(node_id, 1, u, v, depth)
                    .unwrap_or([1.0, 1.0, 1.0, 1.0]);
                let t = factor.clamp(0.0, 1.0);
                [
                    a[0] + (b[0] - a[0]) * t,
                    a[1] + (b[1] - a[1]) * t,
                    a[2] + (b[2] - a[2]) * t,
                    a[3] + (b[3] - a[3]) * t,
                ]
            }
            NodeKind::Multiply => {
                let a = self
                    .input_color(node_id, 0, u, v, depth)
                    .unwrap_or([1.0, 1.0, 1.0, 1.0]);
                let b = self
                    .input_color(node_id, 1, u, v, depth)
                    .unwrap_or([1.0, 1.0, 1.0, 1.0]);
                [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
            }
            NodeKind::Output => self
                .input_color(node_id, 0, u, v, depth)
                .unwrap_or([0.5, 0.5, 0.5, 1.0]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_graph_evaluates_checkerboard_tint() {
        let graph = NodeGraph::default();
        let c0 = graph.evaluate_output(0.05, 0.05);
        let c1 = graph.evaluate_output(0.25, 0.05);
        assert_ne!(c0, c1);
    }
}
