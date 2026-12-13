//! The tree uses the same parent lookup as the brush. Expansion is local UI
//! state. A drop changes only the parent, never the order of saved paths.
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use craft::behavior::{DisplayOrder, EditEvent, IconId, ItemSource, Selection};
use craft::ui::contract::{Bind, CollectionEvent, ReorderRule, SelectMode, ShowCollection as _};
use craft::ui::list::{List, ListRow};
use craft::ui::primitives::IconSpec;
use photocraft_doc::{Document, LayerId, NamedPath, RulerParent};

use super::{Action, is_ruler, parent_value, ruler_parent, settings};

struct Node<'a> {
    path: &'a NamedPath,
    depth: usize,
    group: bool,
    open: bool,
}

struct Tree<'a> {
    rows: Vec<Node<'a>>,
    children: HashMap<String, Vec<&'a NamedPath>>,
}

#[derive(Clone, Default)]
struct TreeState {
    closed: HashSet<String>,
    selected: Option<String>,
}

impl<'a> Tree<'a> {
    /// A collapsed descendant must not become a candidate parent either.
    fn subtree(&self, root: &'a NamedPath) -> HashSet<&'a str> {
        let mut stack = vec![root];
        let mut names = HashSet::new();
        while let Some(path) = stack.pop() {
            if names.insert(path.name.as_str())
                && let Some(nested) = self.children.get(&path.name)
            {
                stack.extend(nested.iter().copied());
            }
        }
        names
    }
}

impl DisplayOrder<String> for Tree<'_> {
    fn len(&self) -> usize {
        self.rows.len()
    }
    fn key(&self, at: usize) -> String {
        self.rows[at].path.name.clone()
    }
    fn index_of(&self, key: &String) -> Option<usize> {
        self.rows.iter().position(|row| row.path.name == *key)
    }
    fn text(&self, at: usize) -> Option<Cow<'_, str>> {
        Some(Cow::Borrowed(&self.rows.get(at)?.path.name))
    }
    fn depth(&self, at: usize) -> usize {
        self.rows[at].depth
    }
    fn has_children(&self, at: usize) -> bool {
        self.rows[at].group
    }
    fn allows_center_drop(&self, _: usize) -> bool {
        true
    }
    fn open(&self, at: usize) -> bool {
        self.rows[at].open
    }
}

impl ItemSource<String> for Tree<'_> {}

fn rows<'a>(doc: &'a Document, closed: &HashSet<String>) -> Tree<'a> {
    let mut children: HashMap<String, Vec<&NamedPath>> = HashMap::new();
    let mut stack = Vec::new();
    for p in doc.paths.iter().rev().filter(|p| is_ruler(p)) {
        if let Some(parent) = ruler_parent(doc, &p.name)
            && doc.paths.iter().any(|q| q.name == parent && is_ruler(q))
        {
            children.entry(parent).or_default().push(p);
        } else {
            stack.push((p, 0));
        }
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    while let Some((path, depth)) = stack.pop() {
        if !seen.insert(path.name.as_str()) {
            continue;
        }
        let nested = children.get(&path.name);
        let group = nested.is_some();
        let open = group && !closed.contains(&path.name);
        out.push(Node { path, depth, group, open });
        if open && let Some(nested) = nested {
            stack.extend(nested.iter().map(|&c| (c, depth + 1)));
        }
    }
    Tree { rows: out, children }
}

fn row(doc: &Document, node: &Node<'_>) -> ListRow<'static> {
    let name = &node.path.name;
    let rule = settings(node.path);
    let icon = match node.path.symmetry.as_ref().and_then(|s| s.preset.as_deref()) {
        Some("horizontal") => "symmetry_horizontal",
        Some("diagonal") => "symmetry_diagonal",
        Some("dual") => "symmetry_dual",
        Some("radial" | "mandala") => "painting_symmetry",
        _ => "symmetry_vertical",
    };
    let mut row = ListRow::new(name.clone()).depth(node.depth).icon(IconSpec::svg(IconId::new(icon)));
    if node.group {
        row = row.group(node.open);
    }
    if node.path.symmetry.as_ref().is_some_and(|s| !s.active) {
        row = row.trailing_named(tl!("Off"), tl!("Off"));
    }
    if rule.locked {
        row = row.trailing_icon(IconId::new("lock"), tl!("Locked"));
    }
    if !rule.visible {
        row = row.trailing_icon(IconId::new("eye_off"), tl!("Hidden"));
    }
    if let Some(owner) = rule.owner.and_then(|id| doc.layer(id)) {
        row = row.optional(owner.name.clone());
    }
    row
}

pub(super) fn show<'a>(
    ui: &mut egui::Ui,
    doc: &'a Document,
    selected: Option<&str>,
    layer: Option<LayerId>,
    action: &mut Option<Action>,
) -> Option<(&'a NamedPath, HashSet<&'a str>)> {
    let id = egui::Id::unique(("ruler-tree", doc.id.0));
    let mut state = ui.data(|d| d.get_temp::<TreeState>(id)).unwrap_or_default();
    // A newly added ruler or a click in Layers or Paths can target a collapsed subtree.
    let reveal = selected != state.selected.as_deref();
    if reveal {
        state.selected = selected.map(str::to_owned);
        let mut target = state.selected.clone();
        for _ in 0..doc.paths.len() {
            if state.closed.is_empty() {
                break;
            }
            let Some(parent) = target.and_then(|name| ruler_parent(doc, &name)) else { break };
            state.closed.remove(&parent);
            target = Some(parent);
        }
        ui.data_mut(|d| d.insert_temp(id, state.clone()));
    }
    let tree = rows(doc, &state.closed);
    let current = tree
        .rows
        .iter()
        .find(|n| Some(n.path.name.as_str()) == selected)
        .or_else(|| tree.rows.iter().find(|n| settings(n.path).owner == layer))
        .or_else(|| tree.rows.first());
    let mut choice = current.map(|n| Selection::single(n.path.name.clone())).unwrap_or_default();
    let mut list = List::<String>::new(tl!("Ruler hierarchy"))
        .tree(true)
        .empty(tl!("Add a ruler to a layer or folder."))
        .max_rows(6)
        .select(SelectMode::Single)
        .reorder(ReorderRule::new().into_groups())
        .selection(Bind::bound(&mut choice));
    if reveal && let Some(current) = current {
        list = list.reveal(current.path.name.clone());
    }
    let shown = list.show_items(ui, &tree, &mut |key, _| tree.index_of(key).and_then(|i| tree.rows.get(i)).map_or_else(ListRow::spacer, |node| row(doc, node)));
    for event in shown.events {
        match event {
            CollectionEvent::Open(change) => {
                if change.all {
                    state.closed.clear();
                    if !change.open {
                        state.closed.extend(tree.children.keys().cloned());
                    }
                } else if change.open {
                    state.closed.remove(&change.key);
                } else {
                    state.closed.insert(change.key);
                }
                if !change.open
                    && let Some(selected) = selected
                    && let Some(parent) = tree.rows.iter().find(|row| state.closed.contains(&row.path.name) && tree.subtree(row.path).contains(selected))
                {
                    *action = Some(Action::Select(parent.path.name.clone()));
                }
                ui.data_mut(|d| d.insert_temp(id, state.clone()));
                ui.ctx().request_repaint();
            }
            CollectionEvent::Selection { .. } => {
                if let Some(name) = choice.items.first() {
                    *action = Some(Action::Select(name.clone()));
                }
            }
            CollectionEvent::Activate(name) => {
                if let Some(path) = doc.paths.iter().find(|p| p.name == name)
                    && !settings(path).locked
                    && path.symmetry.as_ref().is_some_and(|s| s.active)
                {
                    *action = Some(Action::Transform(name));
                }
            }
            CollectionEvent::Reorder(EditEvent::Set { after, .. } | EditEvent::Commit { after, .. }) if after.parent != ruler_parent(doc, &after.key) => {
                let parent = after.parent.map_or(RulerParent::Independent, RulerParent::Explicit);
                *action = Some(Action::Configure(after.key, parent_value(&parent)));
            }
            _ => {}
        }
    }
    current.map(|row| (row.path, tree.subtree(row.path)))
}
