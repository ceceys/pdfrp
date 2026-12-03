//! The node store: every tree a transformation touches (the source document, the stylesheet,
//! result tree fragments and the result) lives in one arena. Nodes are numbered in the order they
//! are made, and every tree is built in document order (an element, then its attributes, then its
//! children), so sorting node ids sorts nodes in document order, also across trees.

use std::sync::Arc;

use crate::{Error, Limits};

pub type NodeId = usize;

/// An expanded name: namespace URI and local name, with the prefix it was written with (kept for
/// output only; names compare by URI and local name).
#[derive(Clone, Debug)]
pub struct QName {
    pub ns: Option<Arc<str>>,
    pub local: Arc<str>,
    pub prefix: Option<Arc<str>>,
}

impl QName {
    pub fn new(ns: Option<&str>, local: &str, prefix: Option<&str>) -> Self {
        QName { ns: ns.filter(|n| !n.is_empty()).map(Arc::from), local: Arc::from(local), prefix: prefix.filter(|p| !p.is_empty()).map(Arc::from) }
    }

    pub fn local(local: &str) -> Self {
        QName::new(None, local, None)
    }

    /// Same namespace URI and local name.
    pub fn same(&self, other: &QName) -> bool {
        self.local == other.local && self.ns == other.ns
    }

    pub fn is(&self, ns: Option<&str>, local: &str) -> bool {
        &*self.local == local && self.ns.as_deref() == ns
    }

    /// The name as written: `prefix:local` or `local`.
    pub fn written(&self) -> String {
        match &self.prefix {
            Some(p) => format!("{p}:{}", self.local),
            None => self.local.to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Kind {
    Root,
    Element(QName),
    Attribute(QName, String),
    Text(String),
    Comment(String),
    Pi { target: String, data: String },
}

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: Kind,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub attributes: Vec<NodeId>,
    /// Namespace declarations written on this element (prefix, URI): what an XML serialisation
    /// writes, and what `xsl:copy` carries over.
    pub namespaces: Vec<(Option<Arc<str>>, Arc<str>)>,
}

impl Node {
    fn new(kind: Kind, parent: Option<NodeId>) -> Self {
        Node { kind, parent, children: Vec::new(), attributes: Vec::new(), namespaces: Vec::new() }
    }

    pub fn name(&self) -> Option<&QName> {
        match &self.kind {
            Kind::Element(n) | Kind::Attribute(n, _) => Some(n),
            _ => None,
        }
    }

    pub fn is_element(&self) -> bool {
        matches!(self.kind, Kind::Element(_))
    }
}

/// The arena of nodes, with a cap on how many it holds.
pub struct Store {
    nodes: Vec<Node>,
    max_nodes: usize,
}

impl Store {
    pub fn new(limits: &Limits) -> Self {
        Store { nodes: Vec::new(), max_nodes: limits.max_nodes }
    }

    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id)
    }

    fn get_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(id)
    }

    fn push(&mut self, node: Node) -> Result<NodeId, Error> {
        if self.nodes.len() >= self.max_nodes {
            return Err(Error::Limit(format!("more than {} nodes", self.max_nodes)));
        }
        self.nodes.push(node);
        Ok(self.nodes.len() - 1)
    }

    /// A new, empty tree: its root node.
    pub fn new_root(&mut self) -> Result<NodeId, Error> {
        self.push(Node::new(Kind::Root, None))
    }

    pub fn add_element(&mut self, parent: NodeId, name: QName) -> Result<NodeId, Error> {
        let id = self.push(Node::new(Kind::Element(name), Some(parent)))?;
        if let Some(p) = self.get_mut(parent) {
            p.children.push(id);
        }
        Ok(id)
    }

    /// Add text under `parent`, joined to a text node right before it.
    pub fn add_text(&mut self, parent: NodeId, text: &str) -> Result<(), Error> {
        if text.is_empty() {
            return Ok(());
        }
        let last = self.get(parent).and_then(|p| p.children.last().copied());
        if let Some(Node { kind: Kind::Text(t), .. }) = last.and_then(|l| self.get_mut(l)) {
            t.push_str(text);
            return Ok(());
        }
        let id = self.push(Node::new(Kind::Text(text.to_string()), Some(parent)))?;
        if let Some(p) = self.get_mut(parent) {
            p.children.push(id);
        }
        Ok(())
    }

    /// Add or replace the attribute `name` on the element `element`. An attribute after the
    /// element's children, or on something that is no element, is ignored (XSLT 1.0 §7.1.3 lets a
    /// processor recover so).
    pub fn set_attribute(&mut self, element: NodeId, name: QName, value: String) -> Result<(), Error> {
        let Some(e) = self.get(element) else { return Ok(()) };
        if !e.is_element() || !e.children.is_empty() {
            return Ok(());
        }
        let existing = e.attributes.iter().copied().find(|a| self.get(*a).and_then(Node::name).is_some_and(|n| n.same(&name)));
        if let Some(Node { kind: Kind::Attribute(_, v), .. }) = existing.and_then(|a| self.get_mut(a)) {
            *v = value;
            return Ok(());
        }
        let id = self.push(Node::new(Kind::Attribute(name, value), Some(element)))?;
        if let Some(e) = self.get_mut(element) {
            e.attributes.push(id);
        }
        Ok(())
    }

    pub fn add_namespace(&mut self, element: NodeId, prefix: Option<Arc<str>>, uri: Arc<str>) {
        if let Some(e) = self.get_mut(element)
            && !e.namespaces.iter().any(|(p, _)| *p == prefix)
        {
            e.namespaces.push((prefix, uri));
        }
    }

    pub fn add_comment(&mut self, parent: NodeId, text: String) -> Result<(), Error> {
        let id = self.push(Node::new(Kind::Comment(text), Some(parent)))?;
        if let Some(p) = self.get_mut(parent) {
            p.children.push(id);
        }
        Ok(())
    }

    pub fn add_pi(&mut self, parent: NodeId, target: String, data: String) -> Result<(), Error> {
        let id = self.push(Node::new(Kind::Pi { target, data }, Some(parent)))?;
        if let Some(p) = self.get_mut(parent) {
            p.children.push(id);
        }
        Ok(())
    }

    /// Take `child` out of its parent (it stays in the store, unreachable from the tree).
    pub fn detach(&mut self, child: NodeId) {
        let parent = self.get(child).and_then(|c| c.parent);
        if let Some(p) = parent.and_then(|p| self.get_mut(p)) {
            p.children.retain(|c| *c != child);
            p.attributes.retain(|a| *a != child);
        }
    }

    /// Remove the attribute named `local` (no namespace) from `element`.
    pub fn remove_attribute(&mut self, element: NodeId, local: &str) {
        let found: Vec<NodeId> = self
            .get(element)
            .map(|e| e.attributes.iter().copied().filter(|a| self.get(*a).and_then(Node::name).is_some_and(|n| n.is(None, local))).collect())
            .unwrap_or_default();
        for a in found {
            self.detach(a);
        }
    }

    /// The root of the tree `id` is in.
    pub fn root_of(&self, mut id: NodeId) -> NodeId {
        // Bounded by the store: a parent always has a smaller id.
        while let Some(p) = self.get(id).and_then(|n| n.parent) {
            if p >= id {
                break;
            }
            id = p;
        }
        id
    }

    /// The XPath string-value of a node: an element's or root's text descendants joined, an
    /// attribute's value, a text, comment or processing instruction's content.
    pub fn string_value(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.push_string_value(id, &mut out);
        out
    }

    fn push_string_value(&self, id: NodeId, out: &mut String) {
        let Some(n) = self.get(id) else { return };
        match &n.kind {
            Kind::Root | Kind::Element(_) => {
                // Iterative, so a deep tree can't overflow the stack.
                let mut stack: Vec<NodeId> = n.children.iter().rev().copied().collect();
                while let Some(c) = stack.pop() {
                    match self.get(c).map(|c| &c.kind) {
                        Some(Kind::Text(t)) => out.push_str(t),
                        Some(Kind::Element(_)) => stack.extend(self.get(c).map(|c| c.children.iter().rev().copied()).into_iter().flatten()),
                        _ => {}
                    }
                }
            }
            Kind::Attribute(_, v) | Kind::Text(v) | Kind::Comment(v) => out.push_str(v),
            Kind::Pi { data, .. } => out.push_str(data),
        }
    }

    /// Copy the parsed document `doc` into the store; `strip` says which elements' whitespace-only
    /// text children are dropped (`xsl:strip-space`). Returns the new tree's root.
    pub fn load(&mut self, doc: &roxmltree::Document<'_>, strip: &dyn Fn(&QName) -> bool) -> Result<NodeId, Error> {
        let root = self.new_root()?;
        // (source node, parent in the store), depth first in document order.
        let mut stack: Vec<(roxmltree::Node<'_, '_>, NodeId)> = doc.root().children().rev().map(|c| (c, root)).collect();
        while let Some((node, parent)) = stack.pop() {
            match node.node_type() {
                roxmltree::NodeType::Element => {
                    let name = element_name(&node);
                    let id = self.add_element(parent, name.clone())?;
                    for ns in declared_namespaces(&node) {
                        self.add_namespace(id, ns.0, ns.1);
                    }
                    for a in node.attributes() {
                        let prefix = a.namespace().and_then(|uri| node.lookup_prefix(uri));
                        self.set_attribute(id, QName::new(a.namespace(), a.name(), prefix), a.value().to_string())?;
                    }
                    let strip_here = strip(&name) && !preserves_space(&node);
                    for c in node.children().rev() {
                        if strip_here && c.is_text() && c.text().is_some_and(|t| t.chars().all(crate::xml_space)) {
                            continue;
                        }
                        stack.push((c, id));
                    }
                }
                roxmltree::NodeType::Text => self.add_text(parent, node.text().unwrap_or_default())?,
                roxmltree::NodeType::Comment => self.add_comment(parent, node.text().unwrap_or_default().to_string())?,
                roxmltree::NodeType::PI => {
                    if let Some(pi) = node.pi() {
                        self.add_pi(parent, pi.target.to_string(), pi.value.unwrap_or_default().to_string())?;
                    }
                }
                roxmltree::NodeType::Root => {}
            }
        }
        Ok(root)
    }

    /// Every node of the tree under `root`, in document order (attributes after their element).
    pub fn descendants(&self, root: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            out.push(id);
            if let Some(n) = self.get(id) {
                stack.extend(n.children.iter().rev().copied());
                stack.extend(n.attributes.iter().rev().copied());
            }
        }
        out
    }
}

/// An element's name with the prefix it was written with.
pub fn element_name(node: &roxmltree::Node<'_, '_>) -> QName {
    let tag = node.tag_name();
    let prefix = tag.namespace().and_then(|uri| node.lookup_prefix(uri));
    QName::new(tag.namespace(), tag.name(), prefix)
}

/// The namespace declarations written on `node` itself (not inherited).
fn declared_namespaces(node: &roxmltree::Node<'_, '_>) -> Vec<(Option<Arc<str>>, Arc<str>)> {
    let inherited: Vec<(Option<&str>, &str)> =
        node.parent_element().map(|p| p.namespaces().map(|n| (n.name(), n.uri())).collect()).unwrap_or_default();
    node.namespaces()
        .filter(|n| !inherited.contains(&(n.name(), n.uri())) && n.uri() != "http://www.w3.org/XML/1998/namespace")
        .map(|n| (n.name().map(Arc::from), Arc::from(n.uri())))
        .collect()
}

/// Whether `xml:space="preserve"` is in force at `node`.
fn preserves_space(node: &roxmltree::Node<'_, '_>) -> bool {
    node.ancestors()
        .filter(roxmltree::Node::is_element)
        .find_map(|a| a.attribute(("http://www.w3.org/XML/1998/namespace", "space")))
        .is_some_and(|v| v == "preserve")
}
