use super::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Group {
    pub(super) any: bool,
    pub(super) words: Vec<String>,
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(super) struct Conditions {
    pub(super) selected: Selection,
    pub(super) groups: Vec<Group>,
    pub(super) any: bool,
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(in crate::inspector) struct Plan {
    pub(super) id: u64,
    pub(super) name: String,
    pub(super) conditions: Conditions,
    #[serde(default)]
    pub(super) query: String,
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
struct Saved {
    plans: Vec<Plan>,
    #[serde(default)]
    recent: Vec<u64>,
}

struct Undo {
    filters: Filters,
    query: String,
    selection: String,
}

#[derive(Default)]
pub(in crate::inspector) struct Library {
    saved: Saved,
    file: Option<PathBuf>,
    unreadable: bool,
    undo: Option<Undo>,
    pub(super) open: bool,
    pub(super) all: bool,
    pub(super) cursor: usize,
    pub(super) scroll: ScrollHandle,
    pub(in crate::inspector) results: Preview,
}

pub(super) struct Search {
    query: String,
    pattern: Option<regex::Regex>,
    tags: Vec<String>,
}

impl Search {
    pub(super) fn new(query: String, capture: bool) -> Self {
        let (query, tags) = search_terms(query.to_lowercase(), capture);
        let pattern = (!capture && query.starts_with('^') && query.ends_with('$'))
            .then(|| regex::Regex::new(&query).ok())
            .flatten();
        Self {
            query,
            pattern,
            tags,
        }
    }
    pub(super) fn matches(&self, row: &Row) -> bool {
        row.matches_search(&self.query, self.pattern.as_ref())
            && self
                .tags
                .iter()
                .all(|tag| row.tags.iter().any(|v| v.to_lowercase().starts_with(tag)))
    }
}

impl Conditions {
    pub(super) fn empty(&self) -> bool {
        self.groups.is_empty() && self.selected.is_empty()
    }

    pub(super) fn toggle(&mut self, field: Field, id: &str) {
        let values = self.selected.entry(field).or_default();
        if !values.remove(id) {
            values.insert(id.to_owned());
        }
        if values.is_empty() {
            self.selected.remove(&field);
        }
    }

    pub(super) fn matches_tags(&self, row: &Row) -> bool {
        self.selected
            .get(&Field::Tag)
            .is_none_or(|tags| tags.iter().all(|tag| row.tags.contains(tag)))
    }

    pub(super) fn matcher(&self) -> impl Fn(&Row) -> bool + '_ {
        let groups: Vec<_> = self
            .groups
            .iter()
            .map(|g| {
                (
                    g.any,
                    g.words
                        .iter()
                        .map(|word| Search::new(word.clone(), false))
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        move |row| {
            self.selected.iter().all(|(field, values)| match field {
                Field::Tag => true,
                _ => values.contains(field.value(row)),
            }) && (groups.is_empty() || {
                let mut hits = groups.iter().map(|(any, words)| {
                    if *any {
                        words.iter().any(|q| q.matches(row))
                    } else {
                        words.iter().all(|q| q.matches(row))
                    }
                });
                if self.any {
                    hits.any(|v| v)
                } else {
                    hits.all(|v| v)
                }
            })
        }
    }
}

impl Plan {
    pub(super) fn summary(&self, locale: Locale) -> String {
        let and = locale.text(" AND ", " 且 ");
        let or = locale.text(" OR ", " 或 ");
        let c = &self.conditions;
        let groups = c
            .groups
            .iter()
            .map(|g| {
                if g.words.len() == 1 {
                    g.words[0].clone()
                } else {
                    format!("({})", g.words.join(if g.any { or } else { and }))
                }
            })
            .collect::<Vec<_>>()
            .join(if c.any { or } else { and });
        let mut parts = vec![];
        if !groups.is_empty() {
            parts.push(
                if c.any && c.groups.len() > 1 && (!self.query.is_empty() || !c.selected.is_empty())
                {
                    format!("({groups})")
                } else {
                    groups
                },
            );
        }
        if !self.query.is_empty() {
            parts.push(self.query.clone());
        }
        for (field, values) in &c.selected {
            let values = values
                .iter()
                .map(|v| field.label(v, locale))
                .collect::<Vec<_>>();
            if *field == Field::Tag {
                parts.push(values.join(and));
            } else if values.len() > 1 {
                parts.push(format!("({})", values.join(or)))
            } else {
                parts.push(values.join(or))
            }
        }
        parts.join(and)
    }
}

impl Field {
    pub(super) fn label(self, value: &str, locale: Locale) -> String {
        match (self, value) {
            (_, "") => locale.text("Unknown", "未知").into(),
            (Field::Tag, _) => format!("#{value}"),
            (Field::Source, "Local") => locale.text("Local proxy", "本机代理").into(),
            (Field::Source, "Tunnel") => locale.text("Tunnel", "设备隧道").into(),
            _ => value.into(),
        }
    }
}

const MAX_BYTES: u64 = 1024 * 1024;
const MAX_PLANS: usize = 100;

impl Library {
    pub(in crate::inspector) fn clear_selection(&mut self) {
        if let Some(undo) = &mut self.undo {
            undo.selection.clear();
        }
    }
    pub(in crate::inspector) fn dismiss(&mut self) {
        self.open = false;
        self.cursor = 0;
    }
    pub(super) fn has_undo(&self) -> bool {
        self.undo.is_some()
    }
    pub(super) fn find(&self, id: u64) -> Option<&Plan> {
        self.saved.plans.iter().find(|v| v.id == id)
    }
    pub(super) fn rows(&self) -> Vec<&Plan> {
        if self.all {
            self.saved.plans.iter().collect()
        } else {
            self.saved
                .recent
                .iter()
                .filter_map(|&id| self.find(id))
                .collect()
        }
    }
    pub(super) fn duplicate(&self, draft: &Plan) -> bool {
        self.saved
            .plans
            .iter()
            .any(|p| p.id != draft.id && p.name.to_lowercase() == draft.name.to_lowercase())
    }
    pub(super) fn full(&self) -> bool {
        self.saved.plans.len() >= MAX_PLANS
    }
    fn write(&mut self, saved: Saved) -> std::io::Result<()> {
        if self.unreadable {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        if let Some(path) = &self.file {
            preferences::write_json(path, &saved, MAX_BYTES)?;
        }
        self.saved = saved;
        Ok(())
    }
    pub(super) fn remember(&mut self, plan: &mut Plan) -> std::io::Result<()> {
        let mut saved = self.saved.clone();
        if plan.id == 0 {
            plan.id = saved
                .plans
                .iter()
                .map(|p| p.id)
                .max()
                .unwrap_or_default()
                .checked_add(1)
                .ok_or(std::io::ErrorKind::InvalidData)?;
        }
        saved.plans.retain(|p| p.id != plan.id);
        saved.plans.insert(0, plan.clone());
        saved.recent.retain(|&id| id != plan.id);
        saved.recent.insert(0, plan.id);
        saved.recent.truncate(5);
        self.write(saved)
    }
}

impl Workspace {
    pub(crate) fn restore_plans(&mut self, path: PathBuf) {
        let library = &mut self.ins.library;
        match preferences::read_json::<Saved>(&path, MAX_BYTES) {
            Ok(mut saved) => {
                let mut ids = HashSet::new();
                if saved.plans.len() > MAX_PLANS
                    || saved.plans.iter().any(|p| p.id == 0 || !ids.insert(p.id))
                {
                    library.unreadable = true;
                    return;
                }
                let mut seen = HashSet::new();
                saved
                    .recent
                    .retain(|id| ids.contains(id) && seen.insert(*id));
                saved.recent.truncate(5);
                library.saved = saved;
                library.file = Some(path);
            }
            Err(error) => {
                eprintln!("Filter library unavailable ({:?})", error.kind());
                library.unreadable = true;
            }
        }
    }

    pub(super) fn current_plan(&self, cx: &App) -> Plan {
        Plan {
            query: self.query.read(cx).value().to_string(),
            conditions: self.ins.filters.conditions.clone(),
            ..Default::default()
        }
    }

    fn snapshot_filter(&mut self, cx: &App) {
        let mut filters = self.ins.filters.clone();
        filters.open = false;
        self.ins.library.undo = Some(Undo {
            filters,
            query: self.query.read(cx).value().to_string(),
            selection: self.ins.selected.clone(),
        });
    }

    fn finish_filter(&mut self, text: String, w: &mut Window, cx: &mut Cx) {
        self.dismiss_pickers();
        self.query.update(cx, |q, cx| q.set_value(text, w, cx));
        self.sync_query_hint(w, cx);
        self.ins.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.ins.reveal_selection = true;
        self.refresh(w, cx);
        cx.notify();
    }

    pub(super) fn apply_plan(&mut self, plan: Plan, w: &mut Window, cx: &mut Cx) {
        self.snapshot_filter(cx);
        self.ins.filters.conditions = plan.conditions;
        self.ins.filters.active_id = (plan.id != 0).then_some(plan.id);
        self.finish_filter(plan.query, w, cx);
    }

    pub(super) fn pick_plan(&mut self, id: u64, w: &mut Window, cx: &mut Cx) {
        let Some(mut plan) = self.ins.library.find(id).cloned() else {
            return;
        };
        if self.ins.library.remember(&mut plan).is_err() {
            self.alert(
                self.t("Couldn’t update recent filters.", "无法更新最近方案。"),
                w,
                cx,
            );
        }
        self.apply_plan(plan, w, cx);
        w.focus(&self.query.focus_handle(cx), cx);
    }

    pub(super) fn forget_plan(&mut self, id: u64, w: &mut Window, cx: &mut Cx) {
        let mut saved = self.ins.library.saved.clone();
        saved.plans.retain(|p| p.id != id);
        saved.recent.retain(|&v| v != id);
        if self.ins.library.write(saved).is_err() {
            self.alert(
                self.t("Couldn’t remove the filter.", "无法移除方案。"),
                w,
                cx,
            );
            return;
        }
        if self.ins.filters.active_id == Some(id) {
            self.ins.filters.active_id = None;
        }
        self.ins.library.cursor = 0;
        self.refresh(w, cx);
        cx.notify();
    }

    pub(super) fn reset_filter(&mut self, w: &mut Window, cx: &mut Cx) {
        self.snapshot_filter(cx);
        let f = &mut self.ins.filters;
        f.conditions = Conditions::default();
        f.origins.clear();
        f.favorites_only = false;
        f.active_id = None;
        self.finish_filter(String::new(), w, cx);
    }

    pub(super) fn undo_filter(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(Undo {
            filters,
            query,
            selection,
        }) = self.ins.library.undo.take()
        else {
            return;
        };
        let f = &mut self.ins.filters;
        f.conditions = filters.conditions;
        f.origins = filters.origins;
        f.favorites_only = filters.favorites_only;
        f.active_id = filters.active_id.filter(|&id| {
            self.ins
                .library
                .find(id)
                .is_some_and(|p| p.conditions == f.conditions)
        });
        if !selection.is_empty() && selection != self.ins.selected {
            self.select_detail(selection, w, cx);
        }
        self.finish_filter(query, w, cx);
    }
}

#[derive(Default)]
pub(in crate::inspector) struct Preview {
    pub(in crate::inspector) counts: BTreeMap<u64, usize>,
    pub(super) rows: Vec<Row>,
    pub(in crate::inspector) choices: BTreeMap<Field, Vec<(String, String)>>,
}

pub(in crate::inspector) enum Request {
    Menu(Vec<Plan>),
    Draft(Plan),
}

impl Request {
    pub(in crate::inspector) fn evaluate(self, rows: &[Row], filters: &Filters) -> Preview {
        let mut result = Preview::default();
        let (plans, edit) = match self {
            Self::Menu(plans) => (plans, false),
            Self::Draft(plan) => (vec![plan], true),
        };
        for plan in plans {
            let query = Search::new(plan.query, false);
            let matches = plan.conditions.matcher();
            let mut count = 0;
            let mut tags = BTreeMap::<&str, usize>::new();
            for row in rows {
                if !filters.in_scope(row) || !query.matches(row) || !matches(row) {
                    continue;
                }
                if edit {
                    for tag in row.tags.iter().collect::<BTreeSet<_>>() {
                        *tags.entry(tag).or_default() += 1;
                    }
                }
                if !plan.conditions.matches_tags(row) {
                    continue;
                }
                count += 1;
                if edit && result.rows.len() < 32 {
                    result.rows.push(row.clone());
                }
            }
            result.counts.insert(plan.id, count);
            if edit {
                for field in [
                    Field::Status,
                    Field::Method,
                    Field::Protocol,
                    Field::App,
                    Field::Source,
                    Field::Device,
                    Field::Tag,
                ] {
                    let mut labels = BTreeMap::new();
                    if field == Field::Tag {
                        for (tag, n) in tags.iter() {
                            labels.insert(*tag, format!("#{tag} · {n}"));
                        }
                    } else {
                        for row in rows {
                            let id = field.value(row);
                            let label = labels.entry(id).or_insert_with(|| id.to_owned());
                            if let Some(name) = field.name(row).filter(|name| *name != id)
                                && label == id
                            {
                                *label = format!("{name} · {id}");
                            }
                        }
                    }
                    for id in plan.conditions.selected.get(&field).into_iter().flatten() {
                        labels.entry(id).or_insert_with(|| id.clone());
                    }
                    result.choices.insert(
                        field,
                        labels.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
                    );
                }
            }
        }
        result
    }
}

impl Workspace {
    pub(in crate::inspector) fn preview_request(&self, cx: &App) -> Option<Request> {
        if self.route != Route::Proxy {
            return None;
        }
        if let Some(editor) = &self.ins.editor {
            return Some(Request::Draft(editor.plan(cx)));
        }
        self.ins
            .library
            .open
            .then(|| Request::Menu(self.ins.library.rows().into_iter().cloned().collect()))
    }

    pub(in crate::inspector) fn receive_preview(&mut self, preview: Option<Preview>) {
        self.ins.library.results = preview.unwrap_or_default();
    }
}
