use crate::mesh::{Face, Point};

const LEAF: usize = 4;

struct Node {
    min: Point,
    max: Point,
    /// Range of `order` for a leaf; otherwise the two child nodes.
    kind: Kind,
}

enum Kind {
    Leaf(usize, usize),
    Split(usize, usize),
}

/// Finds the faces near a ray without testing all of them.
pub struct Tree<'a> {
    faces: &'a [Face],
    order: Vec<usize>,
    nodes: Vec<Node>,
}

impl<'a> Tree<'a> {
    pub fn new(faces: &'a [Face]) -> Self {
        let mut tree = Self {
            faces,
            order: (0..faces.len()).collect(),
            nodes: Vec::new(),
        };
        if !faces.is_empty() {
            tree.grow(0, faces.len());
        }
        tree
    }

    fn grow(&mut self, from: usize, to: usize) -> usize {
        let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for i in &self.order[from..to] {
            for corner in self.faces[*i].corners() {
                for axis in 0..3 {
                    min[axis] = min[axis].min(corner[axis]);
                    max[axis] = max[axis].max(corner[axis]);
                }
            }
        }
        let at = self.nodes.len();
        self.nodes.push(Node {
            min,
            max,
            kind: Kind::Leaf(from, to),
        });
        if to - from > LEAF {
            let axis = (0..3)
                .max_by(|a, b| (max[*a] - min[*a]).total_cmp(&(max[*b] - min[*b])))
                .unwrap_or(0);
            let middle = (from + to) / 2;
            let faces = self.faces;
            let key = |i: &usize| faces[*i].corners().iter().map(|c| c[axis]).sum::<f64>();
            self.order[from..to]
                .select_nth_unstable_by(middle - from, |a, b| key(a).total_cmp(&key(b)));
            let low = self.grow(from, middle);
            let high = self.grow(middle, to);
            self.nodes[at].kind = Kind::Split(low, high);
        }
        at
    }

    /// The closest face in front of `origin`, other than `skip`, and its distance.
    pub fn first_hit(&self, origin: Point, dir: Point, skip: usize) -> Option<(f64, usize)> {
        const NEAREST: f64 = 1e-3;
        let mut best: Option<(f64, usize)> = None;
        let mut open = if self.nodes.is_empty() { Vec::new() } else { vec![0] };
        while let Some(at) = open.pop() {
            let node = &self.nodes[at];
            let limit = best.map_or(f64::INFINITY, |(t, _)| t);
            if !touches(node, origin, dir, limit) {
                continue;
            }
            match node.kind {
                Kind::Split(low, high) => open.extend([low, high]),
                Kind::Leaf(from, to) => {
                    for i in self.order[from..to].iter().filter(|i| **i != skip) {
                        let hit = self.faces[*i].hit(origin, dir);
                        if let Some(t) = hit.filter(|t| {
                            *t > NEAREST && best.is_none_or(|(least, _)| *t < least)
                        }) {
                            best = Some((t, *i));
                        }
                    }
                }
            }
        }
        best
    }
}

fn touches(node: &Node, origin: Point, dir: Point, limit: f64) -> bool {
    let (mut near, mut far) = (0.0f64, limit);
    for axis in 0..3 {
        let (low, high) = (node.min[axis] - 1e-9, node.max[axis] + 1e-9);
        if dir[axis].abs() < 1e-12 {
            if origin[axis] < low || origin[axis] > high {
                return false;
            }
            continue;
        }
        let (a, b) = ((low - origin[axis]) / dir[axis], (high - origin[axis]) / dir[axis]);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    near <= far
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cad::compile;

    #[test]
    fn the_tree_agrees_with_testing_every_face() {
        let mesh = compile("$fn = 32; difference() { sphere(20); sphere(15); cube(30); }").unwrap();
        let faces: Vec<Face> = mesh.triangles.iter().map(|t| Face::new(mesh.corners(t))).collect();
        let tree = Tree::new(&faces);
        for (i, face) in faces.iter().enumerate().step_by(7) {
            let [a, b, c] = face.corners();
            let from = [0, 1, 2].map(|k| 0.5 * a[k] + 0.3 * b[k] + 0.2 * c[k]);
            let dir = face.normal.map(|v| -v);
            let all = (0..faces.len()).filter(|j| *j != i).filter_map(|j| faces[j].hit(from, dir));
            let least = all.filter(|t| *t > 1e-3).fold(f64::INFINITY, f64::min);
            let found = tree.first_hit(from, dir, i).map_or(f64::INFINITY, |(t, _)| t);
            assert!(least == found || (least - found).abs() < 1e-9, "{least} {found}");
        }
    }
}
