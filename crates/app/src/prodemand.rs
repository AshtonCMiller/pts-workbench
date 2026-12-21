//! A non-Ford vehicle's ProDemand tab (crates/prodemand): which ProDemand vehicle it is, then its fluid capacities,
//! common specs and labor times. Read only as they're opened.
//!
//! The vehicle is picked from the RO (year, make and model from Xtime; the engine from the VIN) as far as that goes;
//! a step it can't tell (often the trim) is asked once, and the answer kept for that VIN in this profile's
//! `prodemand-vehicles.json` (on this computer only).

use std::collections::{BTreeMap, HashMap, HashSet};

use iced::Task;
use prodemand::{Fluid, Heading, Known, LaborDetail, LaborGroup, Operation, ProDemand, Resolved, Table, Vehicle};

/// Something being read, read, or not
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Load<T> {
    #[default]
    NotRead,
    Reading,
    Ready(T),
    Failed(String),
}

impl<T> Load<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Load::Ready(t) => Some(t),
            _ => None,
        }
    }
}

/// Which ProDemand vehicle this is
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Pick {
    #[default]
    NotYet,
    Picking,
    /// A step to pick: which, its choices, the vehicle so far
    Ask {
        step: usize,
        choices: Vec<String>,
        vehicle: Vehicle,
    },
    Ready(Vehicle),
    SignedOut,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Fluids,
    Specs,
    Labor,
}

impl Section {
    pub const ALL: [Section; 3] = [Section::Fluids, Section::Specs, Section::Labor];
    pub fn label(self) -> &'static str {
        match self {
            Section::Fluids => "Fluids",
            Section::Specs => "Specs",
            Section::Labor => "Labor",
        }
    }
}

/// A labor subgroup's key: its group and its name
pub type Sub = (String, String);

/// An operation open: where it is, which, and its times
#[derive(Debug, Clone, PartialEq)]
pub struct Detail {
    pub sub: Sub,
    pub op: Operation,
    pub load: Load<LaborDetail>,
    pub phase: ui_kit::anim::Phase,
}

#[derive(Debug, Clone, Default)]
pub struct PdView {
    pub known: Known,
    pub pick: Pick,
    pub section: Section,
    pub fluids: Load<Vec<Fluid>>,
    pub specs: Load<Vec<Heading>>,
    /// The spec sections opened, and their tables
    pub open_specs: HashSet<String>,
    pub spec_tables: HashMap<String, Load<Vec<Table>>>,
    pub labor_query: String,
    /// What the labor list is for ("" : every group), and it
    pub labor_for: String,
    pub labor: Load<Vec<LaborGroup>>,
    pub open_subs: HashSet<Sub>,
    /// Each subgroup's operations, when browsing
    pub ops: HashMap<Sub, Load<Vec<Operation>>>,
    pub detail: Option<Detail>,
}

#[derive(Debug, Clone)]
pub enum PdMsg {
    /// Pick the vehicle (or go on picking): read, picked
    Start,
    Picked(Result<Resolved, PdError>),
    Choose(String),
    /// Pick it again from the start
    Again,
    Section(Section),
    FluidsRead(Result<Vec<Fluid>, PdError>),
    SpecsRead(Result<Vec<Heading>, PdError>),
    ToggleSpec(String),
    SpecRead(String, Result<Vec<Table>, PdError>),
    LaborQuery(String),
    LaborSearch,
    LaborAll,
    LaborRead(String, Result<Vec<LaborGroup>, PdError>),
    ToggleSub(Sub),
    OpsRead(Sub, Result<Vec<Operation>, PdError>),
    OpenOp(Sub, Operation),
    DetailRead(Sub, Operation, Result<LaborDetail, PdError>),
    CloseDetail,
    DetailGone,
    SignIn,
}

/// What only the app can do
#[derive(Debug, Clone)]
pub enum PdOut {
    SignIn,
    /// Keep which ProDemand vehicle this VIN is
    Remember(String, Vehicle),
}

#[derive(Debug, Clone, PartialEq)]
pub enum PdError {
    SignedOut,
    Other(String),
}

impl From<prodemand::Error> for PdError {
    fn from(e: prodemand::Error) -> Self {
        match e {
            prodemand::Error::NeedsLogin => PdError::SignedOut,
            e => PdError::Other(e.to_string()),
        }
    }
}

impl PdError {
    pub fn text(&self) -> String {
        match self {
            PdError::SignedOut => "Sign in to ProDemand".into(),
            PdError::Other(s) => s.clone(),
        }
    }
}

fn failed<T>(e: PdError) -> Load<T> {
    Load::Failed(e.text())
}

// ---------- the vehicles kept ----------

fn file() -> std::path::PathBuf {
    crate::settings::app_dir().join("prodemand-vehicles.json")
}

/// The ProDemand vehicle kept for a VIN
pub fn kept(vin: &str) -> Option<Vehicle> {
    let text = std::fs::read_to_string(file()).ok()?;
    let map: BTreeMap<String, Vehicle> = serde_json::from_str(&text).ok()?;
    map.get(&vin.trim().to_uppercase()).cloned().filter(|v| !v.id.is_empty())
}

pub fn keep(vin: &str, v: &Vehicle) {
    let vin = vin.trim().to_uppercase();
    if vin.is_empty() {
        return;
    }
    let mut map: BTreeMap<String, Vehicle> = std::fs::read_to_string(file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    map.insert(vin, v.clone());
    // (the newest few hundred: an old one can be picked again)
    while map.len() > 400 {
        let first = map.keys().next().cloned().unwrap_or_default();
        map.remove(&first);
    }
    if let Ok(text) = serde_json::to_string_pretty(&map) {
        let _ = std::fs::write(file(), text);
    }
}

// ---------- which spec sections fit this vehicle ----------

/// A heading's sections that fit this vehicle: ProDemand lists every engine's and trim's ("ENGINE COOLING (2.5L)",
/// "XLE, 2.5L, Gas, In-Line4, VIN 1"); the others are left out (all are kept when none would be)
pub fn fitting<'a>(items: &'a [Heading], v: &Vehicle) -> Vec<&'a Heading> {
    let all: Vec<&Heading> = items.iter().collect();
    let engine = v.get(3);
    let (size, code) = engine.split_once(' ').unwrap_or((engine, ""));
    let narrow = |list: Vec<&'a Heading>, says: &dyn Fn(&str) -> bool, fits: &dyn Fn(&str) -> bool| -> Vec<&'a Heading> {
        if !list.iter().any(|h| says(&h.title)) {
            return list;
        }
        let kept: Vec<&Heading> = list.iter().copied().filter(|h| !says(&h.title) || fits(&h.title)).collect();
        if kept.is_empty() { list } else { kept }
    };
    let up = |s: &str| s.to_ascii_uppercase();
    // an engine size ("2.5L")
    let has_size = |t: &str| {
        let t = up(t);
        t.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == 'L'))
            .any(|w| w.len() >= 3 && w.ends_with('L') && w[..w.len() - 1].parse::<f32>().is_ok())
    };
    let list = narrow(all, &has_size, &|t: &str| !size.is_empty() && up(t).contains(&format!("{size}L")));
    // the VIN's engine code ("VIN 1")
    let has_code = |t: &str| up(t).contains("VIN ");
    let list = narrow(list, &has_code, &|t: &str| {
        !code.is_empty() && up(t).split(',').any(|p| p.trim() == format!("VIN {}", code.to_ascii_uppercase()))
    });
    // the trim, first in the title ("XLE, 2.5L, …"; "Hybrid XLE, …" is another)
    let sub = up(v.get(4));
    let has_trim = |t: &str| t.contains(',');
    narrow(list, &has_trim, &|t: &str| !sub.is_empty() && up(t).split(',').next().is_some_and(|f| f.trim() == sub))
}

// ---------- what each message changes ----------

impl PdView {
    pub fn new(known: Known) -> Self {
        PdView {
            known,
            ..Default::default()
        }
    }

    pub fn vehicle(&self) -> Option<&Vehicle> {
        match &self.pick {
            Pick::Ready(v) => Some(v),
            _ => None,
        }
    }

    /// The tab shown: the vehicle picked (or picking started), and the section showing read
    pub fn load(&mut self, pd: &ProDemand) -> Task<PdMsg> {
        match &self.pick {
            Pick::NotYet => {
                if let Some(v) = kept(&self.known.vin) {
                    self.pick = Pick::Ready(v);
                    return self.load_section(pd);
                }
                self.pick = Pick::Picking;
                let (pd, known) = (pd.clone(), self.known.clone());
                Task::perform(
                    async move { pd.resolve(Vehicle::new(), &known).await.map_err(PdError::from) },
                    PdMsg::Picked,
                )
            }
            Pick::Ready(_) => self.load_section(pd),
            _ => Task::none(),
        }
    }

    fn load_section(&mut self, pd: &ProDemand) -> Task<PdMsg> {
        let Some(v) = self.vehicle().cloned() else { return Task::none() };
        let pd = pd.clone();
        match self.section {
            Section::Fluids if matches!(self.fluids, Load::NotRead) => {
                self.fluids = Load::Reading;
                Task::perform(async move { pd.fluids(&v).await.map_err(PdError::from) }, PdMsg::FluidsRead)
            }
            Section::Specs if matches!(self.specs, Load::NotRead) => {
                self.specs = Load::Reading;
                Task::perform(async move { pd.specs(&v).await.map_err(PdError::from) }, PdMsg::SpecsRead)
            }
            Section::Labor if matches!(self.labor, Load::NotRead) => self.read_labor(&pd, String::new()),
            _ => Task::none(),
        }
    }

    fn read_labor(&mut self, pd: &ProDemand, q: String) -> Task<PdMsg> {
        let Some(v) = self.vehicle().cloned() else { return Task::none() };
        self.labor = Load::Reading;
        self.labor_for = q.clone();
        self.open_subs.clear();
        let pd = pd.clone();
        Task::perform(
            async move {
                let r = pd.labor(&v, &q).await.map_err(PdError::from);
                (q, r)
            },
            |(q, r)| PdMsg::LaborRead(q, r),
        )
    }

    fn signed_out(&mut self) {
        self.pick = Pick::SignedOut;
    }

    /// Signed in to ProDemand (again): what couldn't be read is read again
    pub fn signed_in(&mut self) {
        if self.pick == Pick::SignedOut {
            self.pick = match kept(&self.known.vin) {
                Some(v) => Pick::Ready(v),
                None => Pick::NotYet,
            };
        }
        for l in [&mut self.fluids].into_iter() {
            if matches!(l, Load::Failed(_)) {
                *l = Load::NotRead;
            }
        }
        if matches!(self.specs, Load::Failed(_)) {
            self.specs = Load::NotRead;
        }
        if matches!(self.labor, Load::Failed(_)) {
            self.labor = Load::NotRead;
        }
    }

    pub fn update(&mut self, msg: PdMsg, pd: &ProDemand) -> (Task<PdMsg>, Vec<PdOut>) {
        let mut outs = Vec::new();
        let task = match msg {
            PdMsg::Start => {
                if matches!(self.pick, Pick::Failed(_) | Pick::SignedOut) {
                    self.pick = Pick::NotYet;
                }
                self.load(pd)
            }
            PdMsg::Picked(r) => match r {
                Ok(Resolved::Done(v)) => {
                    outs.push(PdOut::Remember(self.known.vin.clone(), v.clone()));
                    self.pick = Pick::Ready(v);
                    self.load_section(pd)
                }
                Ok(Resolved::Ask { step, choices, vehicle }) => {
                    self.pick = Pick::Ask { step, choices, vehicle };
                    Task::none()
                }
                Err(PdError::SignedOut) => {
                    self.signed_out();
                    Task::none()
                }
                Err(e) => {
                    self.pick = Pick::Failed(e.text());
                    Task::none()
                }
            },
            PdMsg::Choose(c) => {
                let Pick::Ask { step, vehicle, .. } = &self.pick else { return (Task::none(), outs) };
                let mut v = vehicle.clone();
                v.set(*step, &c);
                self.pick = Pick::Picking;
                let (pd, known) = (pd.clone(), self.known.clone());
                Task::perform(async move { pd.resolve(v, &known).await.map_err(PdError::from) }, PdMsg::Picked)
            }
            PdMsg::Again => {
                // everything read was for the old one
                let known = self.known.clone();
                let section = self.section;
                *self = PdView::new(known);
                self.section = section;
                self.pick = Pick::Picking;
                let (pd, known) = (pd.clone(), self.known.clone());
                // (from the start, asking every step the RO can't tell: here, also the year, make and model)
                Task::perform(async move { pd.resolve(Vehicle::new(), &known).await.map_err(PdError::from) }, PdMsg::Picked)
            }
            PdMsg::Section(s) => {
                self.section = s;
                self.load_section(pd)
            }
            PdMsg::FluidsRead(r) => {
                match r {
                    Ok(f) => self.fluids = Load::Ready(f),
                    Err(PdError::SignedOut) => {
                        self.fluids = Load::NotRead;
                        self.signed_out();
                    }
                    Err(e) => self.fluids = failed(e),
                }
                Task::none()
            }
            PdMsg::SpecsRead(r) => {
                match r {
                    Ok(h) => self.specs = Load::Ready(h),
                    Err(PdError::SignedOut) => {
                        self.specs = Load::NotRead;
                        self.signed_out();
                    }
                    Err(e) => self.specs = failed(e),
                }
                Task::none()
            }
            PdMsg::ToggleSpec(id) => {
                if !self.open_specs.remove(&id) {
                    self.open_specs.insert(id.clone());
                    // a section with nothing under it: its tables, read once
                    let leaf = self.specs.ready().is_some_and(|list| find(list, &id).is_some_and(|h| h.items.is_empty()));
                    let unread = !matches!(self.spec_tables.get(&id), Some(Load::Ready(_) | Load::Reading));
                    if let (true, true, Some(v)) = (leaf, unread, self.vehicle().cloned()) {
                        self.spec_tables.insert(id.clone(), Load::Reading);
                        let pd = pd.clone();
                        return (
                            Task::perform(
                                async move {
                                    let r = pd.section(&v, &id).await.map_err(PdError::from);
                                    (id, r)
                                },
                                |(id, r)| PdMsg::SpecRead(id, r),
                            ),
                            outs,
                        );
                    }
                }
                Task::none()
            }
            PdMsg::SpecRead(id, r) => {
                match r {
                    Ok(t) => {
                        self.spec_tables.insert(id, Load::Ready(t));
                    }
                    Err(PdError::SignedOut) => {
                        self.spec_tables.remove(&id);
                        self.signed_out();
                    }
                    Err(e) => {
                        self.spec_tables.insert(id, failed(e));
                    }
                }
                Task::none()
            }
            PdMsg::LaborQuery(q) => {
                self.labor_query = q;
                Task::none()
            }
            PdMsg::LaborSearch => {
                let q = self.labor_query.trim().to_string();
                self.read_labor(pd, q)
            }
            PdMsg::LaborAll => {
                self.labor_query.clear();
                self.read_labor(pd, String::new())
            }
            PdMsg::LaborRead(q, r) => {
                if q == self.labor_for {
                    match r {
                        Ok(g) => {
                            // a search: its subgroups open, showing what matched
                            if !q.is_empty() {
                                self.open_subs = g
                                    .iter()
                                    .flat_map(|g| g.subgroups.iter().map(|s| (g.name.clone(), s.name.clone())))
                                    .collect();
                            }
                            self.labor = Load::Ready(g);
                        }
                        Err(PdError::SignedOut) => {
                            self.labor = Load::NotRead;
                            self.signed_out();
                        }
                        Err(e) => self.labor = failed(e),
                    }
                }
                Task::none()
            }
            PdMsg::ToggleSub(sub) => {
                if !self.open_subs.remove(&sub) {
                    self.open_subs.insert(sub.clone());
                    // browsing: its operations, read once
                    let browsing = self.labor_for.is_empty();
                    let unread = !matches!(self.ops.get(&sub), Some(Load::Ready(_) | Load::Reading));
                    if let (true, true, Some(v)) = (browsing, unread, self.vehicle().cloned()) {
                        self.ops.insert(sub.clone(), Load::Reading);
                        let pd = pd.clone();
                        return (
                            Task::perform(
                                async move {
                                    let r = pd.labor_operations(&v, &sub.0, &sub.1).await.map_err(PdError::from);
                                    (sub, r)
                                },
                                |(sub, r)| PdMsg::OpsRead(sub, r),
                            ),
                            outs,
                        );
                    }
                }
                Task::none()
            }
            PdMsg::OpsRead(sub, r) => {
                match r {
                    Ok(o) => {
                        self.ops.insert(sub, Load::Ready(o));
                    }
                    Err(PdError::SignedOut) => {
                        self.ops.remove(&sub);
                        self.signed_out();
                    }
                    Err(e) => {
                        self.ops.insert(sub, failed(e));
                    }
                }
                Task::none()
            }
            PdMsg::OpenOp(sub, op) => {
                let Some(v) = self.vehicle().cloned() else { return (Task::none(), outs) };
                self.detail = Some(Detail {
                    sub: sub.clone(),
                    op: op.clone(),
                    load: Load::Reading,
                    phase: ui_kit::anim::Phase::Entering(std::time::Instant::now()),
                });
                let pd = pd.clone();
                Task::perform(
                    async move {
                        let r = pd.labor_detail(&v, &sub.0, &sub.1, &op).await.map_err(PdError::from);
                        (sub, op, r)
                    },
                    |(sub, op, r)| PdMsg::DetailRead(sub, op, r),
                )
            }
            PdMsg::DetailRead(sub, op, r) => {
                if let Some(d) = self.detail.as_mut().filter(|d| d.sub == sub && d.op == op) {
                    d.load = match r {
                        Ok(x) => Load::Ready(x),
                        Err(e) => failed(e),
                    };
                }
                Task::none()
            }
            PdMsg::CloseDetail => {
                if let Some(d) = self.detail.as_mut() {
                    if !matches!(d.phase, ui_kit::anim::Phase::Leaving(_)) {
                        d.phase = ui_kit::anim::Phase::Leaving(std::time::Instant::now());
                    }
                }
                Task::perform(tokio::time::sleep(ui_kit::anim::MODAL_OUT), |_| PdMsg::DetailGone)
            }
            PdMsg::DetailGone => {
                if self.detail.as_ref().is_some_and(|d| matches!(d.phase, ui_kit::anim::Phase::Leaving(_))) {
                    self.detail = None;
                }
                Task::none()
            }
            PdMsg::SignIn => {
                outs.push(PdOut::SignIn);
                Task::none()
            }
        };
        (task, outs)
    }
}

/// A heading anywhere in the tree, by ID
pub fn find<'a>(list: &'a [Heading], id: &str) -> Option<&'a Heading> {
    list.iter().find_map(|h| if h.id == id { Some(h) } else { find(&h.items, id) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(title: &str) -> Heading {
        Heading {
            id: title.into(),
            title: title.into(),
            items: Vec::new(),
        }
    }

    #[test]
    fn keeps_the_sections_for_this_vehicle() {
        let mut v = Vehicle::new();
        v.set(0, "2020");
        v.set(1, "Toyota");
        v.set(2, "Camry");
        v.set(3, "2.5 1");
        v.set(4, "XLE");
        let engines = [h("CHARGING SYSTEM (2.5L)"), h("CHARGING SYSTEM (3.5L)")];
        let t: Vec<&str> = fitting(&engines, &v).iter().map(|x| x.title.as_str()).collect();
        assert_eq!(t, ["CHARGING SYSTEM (2.5L)"]);
        let trims = [
            h("2.5L, Gas, In-Line4, VIN 1"),
            h("Hybrid XLE, 2.5L, Gas/Electric, In-Line4, VIN 3"),
            h("LE, 2.5L, Gas, In-Line4, VIN 1"),
            h("XLE, 2.5L, Gas, In-Line4, VIN 1"),
            h("XLE, 3.5L, Gas, V6, VIN Z"),
        ];
        let t: Vec<&str> = fitting(&trims, &v).iter().map(|x| x.title.as_str()).collect();
        assert_eq!(t, ["XLE, 2.5L, Gas, In-Line4, VIN 1"]);
        // nothing would be left: all kept
        let other = [h("A (1.5L)"), h("B (2.0L)")];
        assert_eq!(fitting(&other, &v).len(), 2);
        // none say: all kept
        let plain = [h("AIR CONDITIONING"), h("BRAKE SYSTEMS")];
        assert_eq!(fitting(&plain, &v).len(), 2);
    }
}