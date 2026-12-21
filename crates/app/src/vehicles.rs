//! The vehicles you have open, kept between starts: `workspaces.json` in the app's folder. Each has its RO, VIN and
//! year / make / model, and the app's place on it (`rs`: which tab, the Service Manual's tab, Labor Times' tray and
//! last search). VINs stay in this file, on this computer.
//!
//! Which ROs are open also goes in the hours (`openROs`: the RO number and year / make / model only, never the VIN),
//! which sync carries between your computers.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Value, json};
use xtime::dashboard::AssignedRo;

use crate::workspace::{ManualTab, Tab, Workspace};

fn file() -> PathBuf {
    crate::settings::app_dir().join("workspaces.json")
}

/// A vehicle as it was saved
#[derive(Debug, Clone, PartialEq)]
pub struct SavedVehicle {
    pub ro: String,
    pub vin: String,
    /// "2023 Ford Bronco Sport"
    pub ymm: String,
    pub tab: Tab,
    pub manual: ManualTab,
    /// Labor Times: the tray and the last search
    pub labor: ford::labor::Saved,
}

impl SavedVehicle {
    /// The RO as much as it's known (the rest comes with your ROs from Xtime)
    pub fn assigned(&self) -> AssignedRo {
        let mut words = self.ymm.split_whitespace();
        let first = words.next().unwrap_or("");
        let (year, make) = if first.len() == 4 && first.chars().all(|c| c.is_ascii_digit()) {
            (first.to_string(), words.next().unwrap_or("").to_string())
        } else {
            (String::new(), first.to_string())
        };
        AssignedRo {
            ro: self.ro.clone(),
            tag: String::new(),
            year,
            make,
            model: words.collect::<Vec<_>>().join(" "),
            vin: self.vin.clone(),
            mode: None,
            waiting_parts: false,
            waiting_customer: false,
            waiting_warranty: false,
            dash: Default::default(),
        }
    }
}

/// What was open: the vehicles, and the one showing
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Saved {
    pub list: Vec<SavedVehicle>,
    pub active: Option<String>,
}

// The tabs' names in the file
fn tab_kind(t: Tab) -> &'static str {
    match t {
        Tab::Maintenance => "maint",
        Tab::XtimeView => "xview",
        Tab::XtimeSite => "xtime",
        Tab::ServiceManual => "service",
        Tab::PtsSite => "pts",
        Tab::ProDemand => "prodemand",
    }
}

fn manual_kind(m: ManualTab) -> &'static str {
    match m {
        ManualTab::Oasis | ManualTab::Doc(_) => "oasisview",
        ManualTab::ConnectedVehicle => "cvview",
        ManualTab::Diagnostics => "diag",
        ManualTab::History => "vhist",
        ManualTab::Software => "vsw",
        ManualTab::Tsbs => "tsb",
        ManualTab::Workshop => "manual",
        ManualTab::Wiring => "wiring",
        ManualTab::Labor => "labor",
    }
}

fn manual_of(kind: &str) -> Option<ManualTab> {
    Some(match kind {
        "oasisview" | "oasis" => ManualTab::Oasis,
        "cvview" | "cvd" | "ota" => ManualTab::ConnectedVehicle,
        "diag" => ManualTab::Diagnostics,
        "vhist" => ManualTab::History,
        "vsw" => ManualTab::Software,
        "tsb" => ManualTab::Tsbs,
        "manual" | "pced" => ManualTab::Workshop,
        "wiring" => ManualTab::Wiring,
        "labor" => ManualTab::Labor,
        _ => return None,
    })
}

/// One entry of the file, read
fn read_entry(e: &Value) -> Option<SavedVehicle> {
    let s = |v: &Value| v.as_str().map(|x| x.trim().to_string()).unwrap_or_default();
    let ro = match &e["ro"] {
        Value::Number(n) => n.to_string(),
        v => s(v),
    };
    let vin = s(&e["vin"]).to_uppercase();
    if ro.is_empty() || vin.is_empty() {
        return None;
    }
    let (mut tab, mut manual) = (Tab::XtimeView, ManualTab::Oasis);
    if let Some(rs) = e.get("rs").filter(|v| v.is_object()) {
        tab = match s(&rs["tab"]).as_str() {
            "service" => Tab::ServiceManual,
            "xtime" => Tab::XtimeSite,
            "pts" => Tab::PtsSite,
            "prodemand" => Tab::ProDemand,
            "maint" => Tab::Maintenance,
            _ => Tab::XtimeView,
        };
        manual = manual_of(&s(&rs["manual"])).unwrap_or(ManualTab::Oasis);
    }
    Some(SavedVehicle {
        ro,
        vin,
        ymm: s(&e["ymm"]),
        tab,
        manual,
        labor: serde_json::from_value(e["rs"]["labor"].clone()).unwrap_or_default(),
    })
}

/// What was open last time (nothing when there's no file, or it can't be read)
pub fn load() -> Saved {
    let Some(root) = std::fs::read_to_string(file())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    else {
        return Saved::default();
    };
    parse(&root)
}

fn parse(root: &Value) -> Saved {
    let mut list: Vec<SavedVehicle> = Vec::new();
    for e in root["list"].as_array().into_iter().flatten() {
        if let Some(v) = read_entry(e) {
            if !list.iter().any(|x| x.ro == v.ro) {
                list.push(v);
            }
        }
    }
    let active = root["activeRO"]
        .as_str()
        .map(str::to_string)
        .filter(|a| list.iter().any(|v| &v.ro == a));
    Saved { list, active }
}

/// What each vehicle's entry had in an older layout of the file (dropped when it's written)
const LEGACY: &[&str] = &["tabs", "activeIndex", "svcIndex", "layout"];

/// The file with these vehicles open (`root`: the file as it is, kept as far as it goes)
fn update(mut root: Value, open: &[&Workspace], selected: Option<&str>) -> Value {
    if !root.is_object() {
        root = json!({});
    }
    let old: Vec<Value> = root["list"].as_array().cloned().unwrap_or_default();
    let list: Vec<Value> = open
        .iter()
        .map(|ws| {
            let mut e = old
                .iter()
                .find(|e| e["ro"].as_str() == Some(ws.ro.ro.as_str()) || e["ro"].as_i64().map(|n| n.to_string()) == Some(ws.ro.ro.clone()))
                .cloned()
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({}));
            // (left over from an older layout of the file)
            if let Some(o) = e.as_object_mut() {
                for k in LEGACY {
                    o.remove(*k);
                }
            }
            e["ro"] = json!(ws.ro.ro);
            e["vin"] = json!(ws.ro.vin);
            let ymm = ws.vehicle();
            if !ymm.is_empty() {
                e["ymm"] = json!(ymm);
            }
            let labor = serde_json::to_value(&ws.labor.saved).unwrap_or(Value::Null);
            e["rs"] = json!({ "tab": tab_kind(ws.tab), "manual": manual_kind(ws.manual), "labor": labor });
            e
        })
        .collect();
    root["list"] = Value::Array(list);
    root["activeRO"] = selected.map_or(Value::Null, |s| json!(s));
    root
}

/// Keeps which vehicles are open, and the one showing (best effort: whole or not at all)
pub fn save(open: &[&Workspace], selected: Option<&str>) -> std::io::Result<()> {
    let f = file();
    let root = std::fs::read_to_string(&f)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or_else(|| json!({}));
    let next = update(root, open, selected);
    if let Some(dir) = f.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = f.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(&next).map_err(std::io::Error::other)?)?;
    std::fs::rename(tmp, f)
}

/// The open ROs as the hours keep them for sync: RO number → year / make / model
pub fn open_ros(open: &[&Workspace]) -> BTreeMap<String, hours::OpenRo> {
    open.iter()
        .map(|ws| (ws.ro.ro.clone(), hours::OpenRo { ymm: ws.vehicle() }))
        .collect()
}

/// What's kept changes with: which vehicles, their VINs and tabs, and the one showing
pub fn snapshot(open: &[Workspace], selected: Option<&str>) -> String {
    let mut s = selected.unwrap_or("").to_string();
    for ws in open {
        s.push_str(&format!(
            "|{}:{}:{}:{}:{}:{}",
            ws.ro.ro,
            ws.ro.vin,
            ws.vehicle(),
            tab_kind(ws.tab),
            manual_kind(ws.manual),
            serde_json::to_string(&ws.labor.saved).unwrap_or_default()
        ));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{"activeRO":"820367","other":"kept",
      "list":[{"ro":"820367","vin":"3fmcr9d97prd31969","ymm":"2023 Ford Bronco Sport",
        "rs":{"tab":"service","manual":"manual"},"tabs":[{"kind":"xview"}],"activeIndex":0,"layout":7},
        {"ro":820400,"vin":"1FTFW1E50PFA00000","ymm":"2023 Ford F-150","rs":{"tab":"xview","manual":"oasisview"}},
        {"ro":"","vin":"x"}]}"#;

    #[test]
    fn reads_the_vehicles() {
        let s = parse(&serde_json::from_str(FILE).unwrap());
        assert_eq!(s.list.len(), 2);
        assert_eq!(s.active.as_deref(), Some("820367"));
        let v = &s.list[0];
        assert_eq!(
            (v.vin.as_str(), v.tab, v.manual),
            ("3FMCR9D97PRD31969", Tab::ServiceManual, ManualTab::Workshop)
        );
        let a = v.assigned();
        assert_eq!(
            (a.year.as_str(), a.make.as_str(), a.model.as_str()),
            ("2023", "Ford", "Bronco Sport")
        );
        assert_eq!((s.list[1].ro.as_str(), s.list[1].tab), ("820400", Tab::XtimeView));
    }

    #[test]
    fn writes_them_back() {
        let root: Value = serde_json::from_str(FILE).unwrap();
        let saved = parse(&root);
        let mut open: Vec<Workspace> = saved.list.iter().map(|v| Workspace::new(v.assigned())).collect();
        open[0].tab = Tab::ServiceManual;
        open[0].manual = ManualTab::Tsbs;
        open.remove(1); // closed
        let mut extra = saved.list[0].clone();
        extra.ro = "830000".into();
        extra.ymm = "2024 Ford Maverick".into();
        open.push(Workspace::new(extra.assigned())); // opened here
        let refs: Vec<&Workspace> = open.iter().collect();
        let out = update(root, &refs, Some("830000"));
        assert_eq!(out["activeRO"], "830000");
        assert_eq!(out["other"], "kept");
        let list = out["list"].as_array().unwrap();
        assert_eq!(list.len(), 2);
        // its place: its tab and Service Manual tab, and its Labor Times list; the older layout's parts dropped
        assert_eq!((&list[0]["rs"]["tab"], &list[0]["rs"]["manual"]), (&json!("service"), &json!("tsb")));
        assert!(list[0]["rs"]["labor"].is_object());
        assert!(list[0].get("tabs").is_none() && list[0].get("layout").is_none());
        assert_eq!(list[1]["ymm"], "2024 Ford Maverick");
        // and read back as it was left
        let again = parse(&out);
        assert_eq!((again.list[0].tab, again.list[0].manual), (Tab::ServiceManual, ManualTab::Tsbs));
        assert_eq!(again.active.as_deref(), Some("830000"));
    }
}