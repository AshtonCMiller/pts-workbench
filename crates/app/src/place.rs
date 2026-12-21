//! Where you are on a vehicle, as a description that can go with a bug report and be opened again later on another
//! computer: the vehicle's tab, the Service Manual's tab, and what's open in it (a Workshop Manual procedure, a
//! wiring page, a bulletin, one of Ford's documents, a Diagnostics search). Never the VIN: an address that has it
//! in is left out, and the computer opening it finds the vehicle from the RO itself (in its Xtime).
//!
//!   {"label":"Service Manual › Wiring › 151-3 Location views","tab":"service","manual":"wiring",
//!    "wiring":{"cell":"151","page":3,"item":"C250","title":"…"}}

use serde_json::{Value, json};

use crate::workspace::{ManualTab, Tab, Workspace};

/// What's open, to open again
#[derive(Debug, Clone, PartialEq)]
pub enum Go {
    Procedure {
        url: String,
        title: String,
    },
    Wiring(ford_ui::wiring::At),
    Bulletin {
        kind: String,
        id: String,
        title: String,
        url: String,
    },
    Doc {
        kind: String,
        id: String,
        title: String,
        url: String,
    },
    Diagnostics(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub tab: Tab,
    pub manual: ManualTab,
    pub go: Option<Go>,
    /// Said plainly ("Service Manual › Wiring › 151-3")
    pub label: String,
}

fn tab_name(t: Tab) -> &'static str {
    match t {
        Tab::Maintenance => "maint",
        Tab::XtimeView => "xview",
        Tab::XtimeSite => "xtime",
        Tab::ServiceManual => "service",
        Tab::PtsSite => "pts",
        Tab::ProDemand => "prodemand",
    }
}

fn tab_of(s: &str) -> Tab {
    match s {
        "maint" => Tab::Maintenance,
        "xtime" => Tab::XtimeSite,
        "service" => Tab::ServiceManual,
        "pts" => Tab::PtsSite,
        "prodemand" => Tab::ProDemand,
        _ => Tab::XtimeView,
    }
}

fn manual_name(m: ManualTab) -> &'static str {
    match m {
        ManualTab::Oasis => "oasis",
        ManualTab::ConnectedVehicle => "connected",
        ManualTab::Diagnostics => "diagnostics",
        ManualTab::History => "history",
        ManualTab::Software => "software",
        ManualTab::Tsbs => "tsbs",
        ManualTab::Workshop => "workshop",
        ManualTab::Wiring => "wiring",
        ManualTab::Labor => "labor",
        ManualTab::Doc(_) => "doc",
    }
}

fn manual_of(s: &str) -> ManualTab {
    match s {
        "connected" => ManualTab::ConnectedVehicle,
        "diagnostics" => ManualTab::Diagnostics,
        "history" => ManualTab::History,
        "software" => ManualTab::Software,
        "tsbs" => ManualTab::Tsbs,
        "workshop" => ManualTab::Workshop,
        "wiring" => ManualTab::Wiring,
        "labor" => ManualTab::Labor,
        // (a document's tab is opened again from its "doc")
        _ => ManualTab::Oasis,
    }
}

impl Place {
    /// Where a vehicle's workspace is
    pub fn of(ws: &Workspace) -> Place {
        let mut label = ws.tab.label().to_string();
        let mut go = None;
        if ws.tab == Tab::ServiceManual {
            label = format!("Service Manual › {}", ws.manual.label());
            match ws.manual {
                ManualTab::Workshop => {
                    if let Some(d) = ws.wsm.active.as_ref().and_then(|k| ws.wsm.docs.iter().find(|d| &d.key == k)) {
                        label = format!("{label} › {}", d.title);
                        go = Some(Go::Procedure {
                            url: d.link.to_url(),
                            title: d.title.clone(),
                        });
                    }
                }
                ManualTab::Wiring => {
                    if let Some(at) = &ws.wiring.at {
                        label = format!("{label} › {}-{} {}", at.cell, at.page, at.title);
                        go = Some(Go::Wiring(at.clone()));
                    }
                }
                ManualTab::Tsbs => {
                    if let (Some(a), true) = (&ws.tsb.article, ws.tsb.open) {
                        label = format!("{label} › {} {}", a.kind, a.id);
                        go = Some(Go::Bulletin {
                            kind: a.kind.clone(),
                            id: a.id.clone(),
                            title: a.summary.clone(),
                            url: a.url.clone(),
                        });
                    }
                }
                ManualTab::Doc(key) => {
                    if let Some(d) = ws.docs.iter().find(|d| d.key == key) {
                        label = format!("Service Manual › {} {}", d.kind, d.id);
                        go = Some(Go::Doc {
                            kind: d.kind.clone(),
                            id: d.id.clone(),
                            title: d.title.clone(),
                            url: d.url.clone(),
                        });
                    }
                }
                ManualTab::Diagnostics if !ws.diag.query.trim().is_empty() => {
                    label = format!("{label} › “{}”", ws.diag.query.trim());
                    go = Some(Go::Diagnostics(ws.diag.query.trim().to_string()));
                }
                _ => {}
            }
        }
        Place {
            tab: ws.tab,
            manual: ws.manual,
            go,
            label,
        }
    }

    /// As it goes with a report: anything with the VIN in it is left out
    pub fn to_json(&self, vin: &str) -> Value {
        let vin = vin.trim().to_uppercase();
        let clean = |s: &str| {
            if vin.len() >= 11 && s.to_uppercase().contains(&vin) {
                String::new()
            } else {
                s.to_string()
            }
        };
        let mut v = json!({
            "label": clean(&self.label),
            "tab": tab_name(self.tab),
            "manual": manual_name(self.manual),
        });
        match &self.go {
            Some(Go::Procedure { url, title }) => v["proc"] = json!({ "url": clean(url), "title": clean(title) }),
            Some(Go::Wiring(at)) => {
                v["wiring"] = json!({ "cell": at.cell, "page": at.page, "item": clean(&at.item), "title": clean(&at.title) })
            }
            Some(Go::Bulletin { kind, id, title, url }) => {
                v["bulletin"] = json!({ "kind": kind, "id": clean(id), "title": clean(title), "url": clean(url) })
            }
            Some(Go::Doc { kind, id, title, url }) => {
                v["doc"] = json!({ "kind": kind, "id": clean(id), "title": clean(title), "url": clean(url) })
            }
            Some(Go::Diagnostics(q)) => v["diag"] = json!(clean(q)),
            None => {}
        }
        v
    }

    /// Read back (from a report, or a workbench:// link)
    pub fn from_json(v: &Value) -> Place {
        let s = |v: &Value| v.as_str().unwrap_or("").trim().to_string();
        let go = if let Some(p) = v.get("proc").filter(|p| !s(&p["url"]).is_empty()) {
            Some(Go::Procedure {
                url: s(&p["url"]),
                title: s(&p["title"]),
            })
        } else if let Some(w) = v.get("wiring").filter(|w| !s(&w["cell"]).is_empty()) {
            Some(Go::Wiring(ford_ui::wiring::At {
                cell: s(&w["cell"]),
                page: w["page"].as_u64().unwrap_or(1) as u32,
                item: s(&w["item"]),
                title: s(&w["title"]),
            }))
        } else if let Some(b) = v.get("bulletin").filter(|b| !s(&b["id"]).is_empty()) {
            Some(Go::Bulletin {
                kind: s(&b["kind"]),
                id: s(&b["id"]),
                title: s(&b["title"]),
                url: s(&b["url"]),
            })
        } else if let Some(d) = v.get("doc").filter(|d| !s(&d["url"]).is_empty()) {
            Some(Go::Doc {
                kind: s(&d["kind"]),
                id: s(&d["id"]),
                title: s(&d["title"]),
                url: s(&d["url"]),
            })
        } else {
            Some(s(&v["diag"])).filter(|q| !q.is_empty()).map(Go::Diagnostics)
        };
        Place {
            tab: tab_of(&s(&v["tab"])),
            manual: manual_of(&s(&v["manual"])),
            go,
            label: s(&v["label"]),
        }
    }

    /// What opens it in the Service Manual (none: only the tabs are set)
    pub fn out(&self) -> Option<ford_ui::Out> {
        Some(match self.go.clone()? {
            Go::Procedure { url, title } => ford_ui::Out::OpenProcedure {
                link: ford::doc::ProcLink::from_url(&url)?,
                title,
            },
            Go::Wiring(at) => ford_ui::Out::OpenWiring(at),
            Go::Bulletin { kind, id, title, url } => ford_ui::Out::OpenBulletin { kind, id, title, url },
            Go::Doc { kind, id, title, url } => ford_ui::Out::OpenDoc { kind, id, title, url },
            Go::Diagnostics(q) => ford_ui::Out::SearchDiagnostics(q),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_and_comes_back_without_the_vin() {
        let p = Place {
            tab: Tab::ServiceManual,
            manual: ManualTab::Wiring,
            go: Some(Go::Wiring(ford_ui::wiring::At {
                cell: "151".into(),
                page: 3,
                item: "C250".into(),
                title: "Location views".into(),
            })),
            label: "Service Manual › Wiring › 151-3 Location views".into(),
        };
        let v = p.to_json("3FMCR9B69NRD12345");
        assert_eq!(Place::from_json(&v), p);
        let doc = Place {
            tab: Tab::ServiceManual,
            manual: ManualTab::Doc(4),
            go: Some(Go::Doc {
                kind: "FSA".into(),
                id: "22S48".into(),
                title: "Rear view camera".into(),
                url: "https://x/fsa?vin=3FMCR9B69NRD12345".into(),
            }),
            label: "Service Manual › FSA 22S48".into(),
        };
        let v = doc.to_json("3fmcr9b69nrd12345");
        assert!(!v.to_string().contains("3FMCR9B69NRD12345"), "{v}");
        // (its address had the VIN: without one it can't be opened again, so only the tab comes back)
        assert_eq!(Place::from_json(&v).go, None);
        let proc = Place {
            tab: Tab::ServiceManual,
            manual: ManualTab::Workshop,
            go: Some(Go::Procedure {
                url: "proc:sn=G123&uid=G456&type=Procedure&hash=&ppt=".into(),
                title: "Brake pads".into(),
            }),
            label: "x".into(),
        };
        assert!(matches!(
            Place::from_json(&proc.to_json("")).out(),
            Some(ford_ui::Out::OpenProcedure { .. })
        ));
    }
}