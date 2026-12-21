//! Mitchell 1 ProDemand for non-Ford vehicles: fluid capacities, common specs and labor times. Asked the way
//! ProDemand's own pages ask (its JSON API under `/Api/` on www1/www2.prodemand.com), with the tech's own sign-in
//! (the sign-in window: Mitchell 1's sign-in page at aui.mitchell1.com, then back on ProDemand).
//!
//! Only what the tech opens is asked for, for the vehicle in front of them, and nothing is kept but which ProDemand
//! vehicle a VIN is (on this computer).
//!
//! A vehicle is picked the way ProDemand's Vehicle Selection does: year, make, model, engine, submodel, then the
//! options (fuel type, engine code, body, drive, transfer case, transmission). Each step's choices come from
//! `/api/Qualifier/GetQualifiers?…&type=<step>`; [`resolve`] takes each step's only choice, or the one the RO says
//! (the year, make and model from Xtime; the engine from the VIN's 8th character, which ProDemand's engine choices
//! end with: "2.5 1"), and stops at the first it can't tell, for the tech to pick. Then `/api/vehicles/m1VehicleId`
//! gives the vehicle's ID, which every other request carries along with the choices.
//!
//!   Fluids         /Api/HtmlContent/FluidsData?<vehicle>&articleGuid=fluids     { html: <table> }
//!   Common specs   /Api/QuickLookups/QuickLookupArticleCategories?<vehicle>      the "Common Specs" article's ID
//!                  /Api/Content/ArticleHeadings/<article>                        its sections, as a tree
//!                  /Api/Content?infoObjectId=<section>&includeSubobjects=true   a section's tables
//!   Labor          /Api/PartsAndLabor/CategoryList?searchterms=…&…<vehicle>     groups › subgroups (› matches)
//!                  /Api/PartsAndLabor/LaborOperations?group=…&subgroup=…         a subgroup's operations
//!                  /Api/PartsAndLabor/LaborItemDetail?…&component=…&operation=…  its times and combinations

use serde::Deserialize;
use serde_json::Value;
use workbench_net::{Http, Method, NetError, Url};

/// Where the sign-in window starts (Mitchell 1's sign-in for ProDemand: straight back to it once signed in)
pub const SIGNIN_START: &str =
    "https://aui.mitchell1.com/Login?y=tusc1&exitUrl=https://www.prodemand.com&rememberPassword=True&autoLogin=True";
/// Signed in once the window is on one of these (ProDemand's own pages)
pub const DONE_HOSTS: &[&str] = &["www1.prodemand.com", "www2.prodemand.com"];
/// The sign-in's cookies: ProDemand's, and Mitchell 1's sign-in (so it's remembered)
pub const COOKIE_DOMAINS: &[&str] = &["prodemand.com", "mitchell1.com"];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Not signed in (or the sign-in ran out): ProDemand sent the request to its sign-in page
    #[error("Sign in to ProDemand")]
    NeedsLogin,
    #[error("ProDemand returned an error ({0})")]
    Status(u16),
    #[error(transparent)]
    Net(#[from] NetError),
    #[error("{0}")]
    Format(String),
}

pub type Result<T> = std::result::Result<T, Error>;

// ---------- the vehicle ----------

/// The steps of picking a vehicle, in order: their names in ProDemand's requests, and what they're called
pub const STEPS: [(&str, &str); 12] = [
    ("year", "Year"),
    ("make", "Make"),
    ("model", "Model"),
    ("engine", "Engine"),
    ("submodel", "Submodel"),
    ("fuelType", "Fuel type"),
    ("engineCode", "Engine code"),
    ("bodyStyle", "Body style"),
    ("driveType", "Drive type"),
    ("transferCaseType", "Transfer case"),
    ("transmissionControlType", "Transmission"),
    ("transmissionCode", "Transmission code"),
];

/// A ProDemand vehicle: each step's choice (empty: not picked yet), and its ID once every step is picked
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, Deserialize)]
pub struct Vehicle {
    /// By step (as [`STEPS`])
    pub picks: Vec<String>,
    #[serde(default)]
    pub id: String,
}

impl Vehicle {
    pub fn new() -> Self {
        Vehicle {
            picks: vec![String::new(); STEPS.len()],
            id: String::new(),
        }
    }

    pub fn get(&self, step: usize) -> &str {
        self.picks.get(step).map(String::as_str).unwrap_or("")
    }

    pub fn set(&mut self, step: usize, value: &str) {
        if self.picks.len() < STEPS.len() {
            self.picks.resize(STEPS.len(), String::new());
        }
        self.picks[step] = value.to_string();
        // (a later step's choice may not fit this one)
        for p in self.picks.iter_mut().skip(step + 1) {
            p.clear();
        }
        self.id.clear();
    }

    /// The first step not picked yet (none: all are)
    pub fn next_step(&self) -> Option<usize> {
        (0..STEPS.len()).find(|&i| self.get(i).is_empty())
    }

    /// "2020 Toyota Camry 2.5L XLE"
    pub fn label(&self) -> String {
        let engine = engine_label(self.get(3));
        [self.get(0), self.get(1), self.get(2), engine.as_str(), self.get(4)]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The query every vehicle request carries, in the order ProDemand's pages send it
    pub fn query(&self) -> String {
        let mut q = String::new();
        for (i, (name, _)) in STEPS.iter().enumerate() {
            q.push_str(&format!("{name}={}&", enc(self.get(i))));
        }
        let unit = if self.id.is_empty() && self.get(STEPS.len() - 1).is_empty() { "" } else { "mi" };
        q.push_str(&format!(
            "odometer=&odometerUnit={unit}&m1VehicleId={}&license=&state=&vin=&unitNumber=",
            enc(&self.id)
        ));
        q
    }

    /// The query for a step's choices: the steps before it (and none after)
    fn query_for(&self, step: usize) -> String {
        let mut v = self.clone();
        for p in v.picks.iter_mut().skip(step) {
            p.clear();
        }
        v.id.clear();
        // (the first five steps alone, as ProDemand's page asks for them; the options with the full query)
        if step <= 4 {
            let mut q = String::new();
            for (i, (name, _)) in STEPS.iter().enumerate().take(step) {
                q.push_str(&format!("{name}={}&", enc(v.get(i))));
            }
            q.push_str(&format!("type={}", STEPS[step].0));
            q
        } else {
            format!("{}&type={}", v.query(), STEPS[step].0)
        }
    }
}

/// "2.5 1" → "2.5L VIN 1" (as ProDemand shows its engine choices)
pub fn engine_label(value: &str) -> String {
    match value.split_once(' ') {
        Some((size, code)) if size.parse::<f32>().is_ok() => format!("{size}L VIN {code}"),
        _ if value.parse::<f32>().is_ok() => format!("{value}L"),
        _ => value.to_string(),
    }
}

/// A choice as it's shown (an engine as ProDemand shows it, the rest as they are)
pub fn choice_label(step: usize, value: &str) -> String {
    if step == 3 { engine_label(value) } else { value.to_string() }
}

fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// What the RO says about the vehicle: its year, make, model (Xtime's) and VIN (stays on this computer: only its
/// 8th character, the engine, is used)
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Known {
    pub year: String,
    pub make: String,
    pub model: String,
    pub vin: String,
}

impl Known {
    /// The model year: the RO's, else from the VIN's 10th character (2010–2039)
    pub fn year(&self) -> String {
        if self.year.trim().len() == 4 {
            return self.year.trim().to_string();
        }
        let c = self.vin.trim().to_ascii_uppercase().chars().nth(9).unwrap_or(' ');
        const CODES: &str = "ABCDEFGHJKLMNPRSTVWXY123456789";
        CODES.find(c).map(|i| (2010 + i).to_string()).unwrap_or_default()
    }

    /// The VIN's engine character
    pub fn engine_code(&self) -> Option<char> {
        let v = self.vin.trim().to_ascii_uppercase();
        (v.len() == 17).then(|| v.chars().nth(7)).flatten()
    }
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase()
}

/// Which of a step's choices the RO says it is (none: it can't tell)
pub fn known_choice(step: usize, choices: &[String], known: &Known) -> Option<String> {
    if choices.len() == 1 {
        return Some(choices[0].clone());
    }
    let exact = |want: &str| choices.iter().find(|c| norm(c) == norm(want)).cloned();
    match step {
        0 => exact(&known.year()),
        1 => {
            let m = known.make.trim();
            // "CHEVROLET" / "Chevrolet", "MERCEDES-BENZ" / "Mercedes-Benz"
            exact(m).or_else(|| {
                let first = norm(m.split_whitespace().next().unwrap_or(""));
                let hits: Vec<&String> = choices.iter().filter(|c| !first.is_empty() && norm(c).starts_with(&first)).collect();
                (hits.len() == 1).then(|| hits[0].clone())
            })
        }
        2 => {
            let m = known.model.trim();
            if m.is_empty() {
                return None;
            }
            exact(m).or_else(|| {
                // "RAV4 Hybrid" / "RAV4", "Silverado 1500 LTD" / "Silverado 1500": the longest that starts it
                let want = norm(m);
                let mut hits: Vec<&String> = choices.iter().filter(|c| want.starts_with(&norm(c)) && !norm(c).is_empty()).collect();
                hits.sort_by_key(|c| std::cmp::Reverse(norm(c).len()));
                if let Some(best) = hits.first() {
                    let longest = norm(best).len();
                    if hits.iter().filter(|c| norm(c).len() == longest).count() == 1 {
                        return Some((*best).clone());
                    }
                }
                None
            })
        }
        // "2.5 1": the VIN's engine character
        3 => {
            let code = known.engine_code()?;
            let hits: Vec<&String> = choices
                .iter()
                .filter(|c| c.rsplit(' ').next().is_some_and(|last| last.len() == 1 && last.eq_ignore_ascii_case(&code.to_string())))
                .collect();
            (hits.len() == 1).then(|| hits[0].clone())
        }
        _ => None,
    }
}

/// Where picking a vehicle got to
#[derive(Debug, Clone, PartialEq)]
pub enum Resolved {
    /// Every step picked, and its ID
    Done(Vehicle),
    /// A step the tech has to pick: which, its choices, and the vehicle so far
    Ask { step: usize, choices: Vec<String>, vehicle: Vehicle },
}

// ---------- what's read ----------

/// One row of the fluid capacities
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fluid {
    /// "Engine Oil"
    pub kind: String,
    /// "2.5L Eng · w/Filter"
    pub application: String,
    /// "4.80 QTS."
    pub standard: String,
    /// "4.54 L"
    pub metric: String,
    /// "SAE 0W-16 …"
    pub spec: String,
    pub note: String,
}

/// A table from one of ProDemand's articles: its title row (if any), and the rest
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub title: String,
    pub rows: Vec<Vec<String>>,
}

/// One section of the Common Specs (and the sections under it)
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Heading {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub items: Vec<Heading>,
}

/// A group of labor (Brakes) and its subgroups (Mechanical - Hydraulic), with the operations that matched a search
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaborGroup {
    pub name: String,
    pub subgroups: Vec<LaborSubgroup>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaborSubgroup {
    pub name: String,
    /// A search's matches in it (empty when browsing: [`ProDemand::labor_operations`] lists them)
    pub operations: Vec<Operation>,
}

/// An operation: what (BRAKE SHOES &/OR PADS) and what's done (Remove & Replace)
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Operation {
    #[serde(alias = "name")]
    pub component: String,
    #[serde(default)]
    pub operation: String,
}

/// One time: what it applies to ("Gas · Front or Rear, Both Sides"), and the hours
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaborTime {
    pub applies: String,
    pub note: String,
    pub hours: String,
    pub warranty: String,
}

/// An operation's times: the notes ("Includes: …"), its times, and the times of jobs done with it
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaborDetail {
    pub note: String,
    pub skill: String,
    pub times: Vec<LaborTime>,
    /// Done with it: the component, what's done, and its times
    pub combinations: Vec<(String, String, Vec<LaborTime>)>,
}

// ---------- reading ProDemand's answers ----------

/// The tables in some of ProDemand's HTML: each row's cells (text only), a lone wide first cell as its title
pub fn tables(html: &str) -> Vec<Table> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(s) = lower[from..].find("<table").map(|i| i + from) {
        let e = lower[s..].find("</table>").map(|i| i + s).unwrap_or(lower.len());
        let mut t = Table::default();
        let mut at = s;
        while let Some(r) = lower[at..e].find("<tr").map(|i| i + at) {
            let re = lower[r..e].find("</tr>").map(|i| i + r).unwrap_or(e);
            let mut cells = Vec::new();
            let mut c_at = r;
            loop {
                let td = lower[c_at..re].find("<td").map(|i| i + c_at);
                let th = lower[c_at..re].find("<th").map(|i| i + c_at);
                let Some(c) = [td, th].into_iter().flatten().min() else { break };
                let open_end = lower[c..re].find('>').map(|i| i + c + 1).unwrap_or(re);
                let close = lower[open_end..re]
                    .find("</t")
                    .map(|i| i + open_end)
                    .unwrap_or(re);
                cells.push(text(&html[open_end..close]));
                c_at = close + 3;
                if c_at >= re {
                    break;
                }
            }
            // a row of one cell, before any other: the table's title
            if cells.len() == 1 && t.rows.is_empty() && t.title.is_empty() {
                t.title = cells.remove(0);
            } else if cells.iter().any(|c| !c.is_empty()) {
                t.rows.push(cells);
            }
            at = re + 5;
        }
        if !t.rows.is_empty() || !t.title.is_empty() {
            out.push(t);
        }
        from = e + 8;
    }
    out
}

/// HTML's text: tags out (a <br> a new line), entities read, spaces tidied (new lines kept)
pub fn text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let tag_end = rest[i..].find('>').map(|e| e + i + 1).unwrap_or(rest.len());
        let tag = rest[i..tag_end].to_ascii_lowercase();
        if tag.starts_with("<br") || tag.starts_with("</p") || tag.starts_with("</li") || tag.starts_with("</div") {
            out.push('\n');
        }
        rest = &rest[tag_end..];
    }
    out.push_str(rest);
    let out = decode(&out);
    out.lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn decode(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let end = after.find(';').filter(|e| *e <= 8);
        let ch = end.and_then(|e| {
            let name = &after[..e];
            if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                return u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
            }
            if let Some(d) = name.strip_prefix('#') {
                return d.parse::<u32>().ok().and_then(char::from_u32);
            }
            Some(match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                "deg" => '°',
                "frac12" => '½',
                _ => return None,
            })
        });
        match (ch, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &after[e + 1..];
            }
            _ => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The fluid capacities, from FluidsData's table (Fluid Type, Application, (qualifier), Standard, Metric, Fluid Spec,
/// Note, S/H)
pub fn read_fluids(html: &str) -> Vec<Fluid> {
    let mut out = Vec::new();
    for t in tables(html) {
        let mut cols: Option<Vec<String>> = None;
        for row in t.rows {
            if cols.is_none() && row.iter().any(|c| c.eq_ignore_ascii_case("Fluid Type")) {
                cols = Some(row.iter().map(|c| c.to_ascii_lowercase()).collect());
                continue;
            }
            let Some(names) = &cols else { continue };
            let at = |name: &str| names.iter().position(|c| c == name).and_then(|i| row.get(i)).cloned().unwrap_or_default();
            // the unnamed column after Application: "w/Filter"
            let extra = names
                .iter()
                .position(|c| c == "application")
                .and_then(|i| (names.get(i + 1).is_some_and(|n| n.is_empty())).then(|| row.get(i + 1)).flatten())
                .cloned()
                .unwrap_or_default();
            let application = [at("application"), extra]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let kind = at("fluid type");
            if kind.is_empty() {
                continue;
            }
            let na = |s: String| if s.eq_ignore_ascii_case("N/A") { String::new() } else { s };
            out.push(Fluid {
                kind,
                application,
                standard: na(at("standard")),
                metric: na(at("metric")),
                spec: at("fluid spec"),
                note: at("note"),
            });
        }
    }
    out
}

fn s(v: &Value) -> String {
    match v {
        Value::String(x) => x.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// A step's choices, from `[{ "value": "Toyota" }, …]`
pub fn read_choices(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().map(|c| s(&c["value"])).filter(|x| !x.is_empty()).collect())
        .unwrap_or_default()
}

/// The Common Specs article's ID, from the quick lookups (`Common Specs & Procedures`)
pub fn read_specs_article(v: &Value) -> Option<String> {
    let cats = v["items"].as_array()?;
    cats.iter()
        .find(|c| s(&c["categoryKey"]).contains("Specifications") || s(&c["name"]).to_ascii_lowercase().contains("common specs"))
        .and_then(|c| c["items"].as_array()?.first().map(|i| s(&i["id"])))
        .filter(|id| !id.is_empty())
}

/// Labor's groups › subgroups (and a search's matches in them)
pub fn read_labor_groups(v: &Value) -> Vec<LaborGroup> {
    v.as_array()
        .map(|groups| {
            groups
                .iter()
                .filter(|g| g["types"].as_array().is_none_or(|t| t.iter().any(|x| x == "labor")))
                .map(|g| LaborGroup {
                    name: s(&g["name"]),
                    subgroups: g["items"]
                        .as_array()
                        .map(|items| {
                            items
                                .iter()
                                .filter(|i| i["types"].as_array().is_none_or(|t| t.iter().any(|x| x == "labor")))
                                .map(|i| LaborSubgroup {
                                    name: s(&i["name"]),
                                    operations: serde_json::from_value(i["laborComponents"].clone()).unwrap_or_default(),
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .filter(|g| !g.subgroups.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn read_times(items: &Value) -> Vec<LaborTime> {
    items
        .as_array()
        .map(|a| {
            a.iter()
                .map(|i| {
                    let applies = [s(&i["vehicleApplication"]), s(&i["additionalApplication"]).replace(',', ", ")]
                        .into_iter()
                        .filter(|x| !x.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    LaborTime {
                        applies: if applies.is_empty() { "All".into() } else { applies },
                        note: s(&i["applicationNote"]),
                        hours: s(&i["standardTime"]),
                        warranty: s(&i["warrantyTime"]),
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// An operation's times (LaborItemDetail)
pub fn read_labor_detail(v: &Value) -> LaborDetail {
    let mut d = LaborDetail::default();
    for g in v["applicationGroups"].as_array().into_iter().flatten() {
        if d.note.is_empty() {
            d.note = s(&g["procedureNote"]);
        }
        d.times.extend(read_times(&g["items"]));
        for c in g["combinationProcedures"].as_array().into_iter().flatten() {
            for p in c["noteProcedures"].as_array().into_iter().flatten() {
                if d.skill.is_empty() {
                    d.skill = s(&p["skillLevel"]);
                }
                let mut times = read_times(&p["items"]);
                let note = s(&p["procedureNote"]);
                if !note.is_empty() {
                    for t in &mut times {
                        if t.note.is_empty() {
                            t.note = note.clone();
                        }
                    }
                }
                d.combinations.push((s(&p["component"]), s(&p["operation"]), times));
            }
        }
    }
    d
}

// ---------- asking ProDemand ----------

/// ProDemand, with the app's sign-in cookies
#[derive(Clone)]
pub struct ProDemand {
    http: Http,
}

impl ProDemand {
    pub fn new(http: Http) -> Self {
        ProDemand { http }
    }

    /// The ProDemand host the sign-in is for (its cookies are kept for one of them)
    fn base(&self) -> Url {
        for h in DONE_HOSTS {
            let u = Url::parse(&format!("https://{h}/")).expect("ProDemand's address");
            if self.http.has_cookies(&u) {
                return u;
            }
        }
        Url::parse("https://www1.prodemand.com/").expect("ProDemand's address")
    }

    /// Whether there's a sign-in for ProDemand (as far as the cookies say)
    pub fn signed_in(&self) -> bool {
        DONE_HOSTS
            .iter()
            .any(|h| self.http.has_cookies(&Url::parse(&format!("https://{h}/")).expect("ProDemand's address")))
    }

    async fn get(&self, path_and_query: &str) -> Result<Value> {
        let url = workbench_net::join(&self.base(), path_and_query)?;
        let req = Http::request(Method::GET, url)
            .header("Accept", "application/json, text/javascript, */*; q=0.01")
            .header("X-Requested-With", "XMLHttpRequest");
        let res = self.http.send(req).await?;
        let host = res.url.host_str().unwrap_or("").to_ascii_lowercase();
        let path = res.url.path().to_ascii_lowercase();
        if res.redirected && (host.contains("mitchell1.com") || path.contains("login"))
            || res.status.as_u16() == 401
            || res.status.as_u16() == 403
        {
            return Err(Error::NeedsLogin);
        }
        if !res.ok() {
            return Err(Error::Status(res.status.as_u16()));
        }
        // (an HTML page instead of an answer: its sign-in page)
        if !res.is_json() && res.body.trim_start().starts_with('<') {
            return Err(Error::NeedsLogin);
        }
        serde_json::from_str(&res.body).map_err(|e| Error::Format(format!("an answer from ProDemand couldn't be read ({e})")))
    }

    /// A step's choices, for the vehicle so far
    pub async fn choices(&self, v: &Vehicle, step: usize) -> Result<Vec<String>> {
        Ok(read_choices(&self.get(&format!("/api/Qualifier/GetQualifiers?{}", v.query_for(step))).await?))
    }

    /// Picks the vehicle as far as the RO says, from where `v` is; then its ID
    pub async fn resolve(&self, mut v: Vehicle, known: &Known) -> Result<Resolved> {
        while let Some(step) = v.next_step() {
            let choices = self.choices(&v, step).await?;
            if choices.is_empty() {
                // a step this vehicle doesn't have (some have no options): the rest are left out
                if step >= 5 {
                    break;
                }
                return Err(Error::Format(format!("ProDemand has no {} for this vehicle", STEPS[step].1.to_lowercase())));
            }
            match known_choice(step, &choices, known) {
                Some(c) => v.set(step, &c),
                None => return Ok(Resolved::Ask { step, choices, vehicle: v }),
            }
        }
        let a = self.get(&format!("/api/vehicles/m1VehicleId?{}", v.query())).await?;
        v.id = s(&a["m1VehicleId"]);
        if v.id.is_empty() {
            return Err(Error::Format("ProDemand didn't know this vehicle".into()));
        }
        Ok(Resolved::Done(v))
    }

    pub async fn fluids(&self, v: &Vehicle) -> Result<Vec<Fluid>> {
        let a = self.get(&format!("/Api/HtmlContent/FluidsData?{}&articleGuid=fluids", v.query())).await?;
        Ok(read_fluids(&s(&a["html"])))
    }

    /// The Common Specs' sections
    pub async fn specs(&self, v: &Vehicle) -> Result<Vec<Heading>> {
        let cats = self.get(&format!("/Api/QuickLookups/QuickLookupArticleCategories?{}", v.query())).await?;
        let Some(article) = read_specs_article(&cats) else { return Ok(Vec::new()) };
        let h = self.get(&format!("/Api/Content/ArticleHeadings/{}", enc(&article))).await?;
        let list: Vec<Heading> = serde_json::from_value(h).unwrap_or_default();
        // (the article itself is the one top heading: its sections are what's shown)
        Ok(match list.as_slice() {
            [one] if !one.items.is_empty() => one.items.clone(),
            _ => list,
        })
    }

    /// A Common Specs section's tables
    pub async fn section(&self, v: &Vehicle, id: &str) -> Result<Vec<Table>> {
        // (ProDemand keeps the vehicle picked for the content it serves: asked for its ID again first, as its page does)
        let _ = self.get(&format!("/api/vehicles/m1VehicleId?{}", v.query())).await;
        let a = self.get(&format!("/Api/Content?infoObjectId={}&includeSubobjects=true", enc(id))).await?;
        let html: String = a.as_array().into_iter().flatten().map(|x| s(&x["html"])).collect();
        Ok(tables(&html))
    }

    /// Labor's groups and subgroups, or a search's matches
    pub async fn labor(&self, v: &Vehicle, search: &str) -> Result<Vec<LaborGroup>> {
        let a = self
            .get(&format!(
                "/Api/PartsAndLabor/CategoryList?searchterms={}&exact=false&searchMode=&itemType=partsandlabor&{}",
                enc(search.trim()),
                v.query()
            ))
            .await?;
        Ok(read_labor_groups(&a))
    }

    pub async fn labor_operations(&self, v: &Vehicle, group: &str, subgroup: &str) -> Result<Vec<Operation>> {
        let a = self
            .get(&format!(
                "/Api/PartsAndLabor/LaborOperations?group={}&subgroup={}&{}",
                enc(group),
                enc(subgroup),
                v.query()
            ))
            .await?;
        Ok(serde_json::from_value(a["components"].clone()).unwrap_or_default())
    }

    pub async fn labor_detail(&self, v: &Vehicle, group: &str, subgroup: &str, op: &Operation) -> Result<LaborDetail> {
        let a = self
            .get(&format!(
                "/Api/PartsAndLabor/LaborItemDetail?group={}&subgroup={}&component={}&operation={}&{}",
                enc(group),
                enc(subgroup),
                enc(&op.component),
                enc(&op.operation),
                v.query()
            ))
            .await?;
        Ok(read_labor_detail(&a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // (made-up figures, in the shape ProDemand's answers have)
    const FLUIDS: &str = r#"<div id="fluid001"><table cellspacing="0" class="clsArticleTable"><thead>
      <tr><th colspan="8" class="clsCellNormal">FLUID CAPACITIES</th></tr>
      <tr><th>Fluid Type</th><th>Application</th><th></th><th>Standard</th><th>Metric</th><th>Fluid Spec</th><th>Note</th><th>S/H</th></tr>
      </thead><tbody>
      <tr><td>Brake Fluid</td><td></td><td></td><td>N/A</td><td>N/A</td><td>DOT 3</td><td></td><td>S</td></tr>
      <tr><td>Engine Oil</td><td>2.0L Eng</td><td>w/Filter</td><td>5.00 QTS.</td><td>4.73 L</td><td>SAE 0W-20</td><td>Check the level
      after a few minutes.</td><td>S</td></tr>
      </tbody></table></div>"#;

    #[test]
    fn reads_fluids() {
        let f = read_fluids(FLUIDS);
        assert_eq!(f.len(), 2);
        assert_eq!((f[0].kind.as_str(), f[0].standard.as_str(), f[0].spec.as_str()), ("Brake Fluid", "", "DOT 3"));
        assert_eq!(f[1].application, "2.0L Eng · w/Filter");
        assert_eq!((f[1].standard.as_str(), f[1].metric.as_str()), ("5.00 QTS.", "4.73 L"));
        // (its line breaks kept: ProDemand puts one between separate notes)
        assert_eq!(f[1].note, "Check the level\nafter a few minutes.");
    }

    #[test]
    fn reads_a_spec_table() {
        let html = r#"<table><tbody><tr><td colspan="3">2.0</td></tr><tr><td>Item</td><td>Minimum Torque Spec</td>
          <td>Unit Of Measurement</td></tr><tr><td>Drain Plug</td><td>25.000</td><td>ft-lb</td></tr></tbody></table>"#;
        let t = tables(html);
        assert_eq!(t[0].title, "2.0");
        assert_eq!(t[0].rows[1], vec!["Drain Plug", "25.000", "ft-lb"]);
    }

    #[test]
    fn picks_what_the_ro_says() {
        let known = Known {
            year: "2021".into(),
            make: "HONDA".into(),
            model: "CR-V".into(),
            vin: "2HKRW2H5XMH000000".into(),
        };
        let c = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(known_choice(0, &c(&["2022", "2021"]), &known).as_deref(), Some("2021"));
        assert_eq!(known_choice(1, &c(&["Honda", "Hyundai"]), &known).as_deref(), Some("Honda"));
        assert_eq!(known_choice(2, &c(&["Civic", "CR-V", "CR-V Hybrid"]), &known).as_deref(), Some("CR-V"));
        // the VIN's 8th character: 5
        assert_eq!(known_choice(3, &c(&["1.5 5", "2.0 3"]), &known).as_deref(), Some("1.5 5"));
        assert_eq!(known_choice(4, &c(&["EX", "LX"]), &known), None);
        assert_eq!(known_choice(4, &c(&["EX"]), &known).as_deref(), Some("EX"));
        // a year from the VIN when Xtime has none (M: 2021)
        assert_eq!(Known { year: String::new(), ..known.clone() }.year(), "2021");
        assert_eq!(engine_label("2.5 1"), "2.5L VIN 1");
    }

    #[test]
    fn builds_the_queries_as_prodemand_does() {
        let mut v = Vehicle::new();
        v.set(0, "2020");
        v.set(1, "Toyota");
        v.set(2, "Camry");
        v.set(3, "2.5 1");
        assert_eq!(v.query_for(3), "year=2020&make=Toyota&model=Camry&type=engine");
        assert_eq!(v.query_for(4), "year=2020&make=Toyota&model=Camry&engine=2.5%201&type=submodel");
        v.set(4, "XLE");
        assert!(v.query_for(5).starts_with("year=2020&make=Toyota&model=Camry&engine=2.5%201&submodel=XLE&fuelType=&"));
        assert!(v.query_for(5).ends_with("&unitNumber=&type=fuelType"));
        assert_eq!(v.next_step(), Some(5));
        assert_eq!(v.label(), "2020 Toyota Camry 2.5L VIN 1 XLE");
        // a step changed: the ones after it go
        v.set(2, "Corolla");
        assert_eq!((v.get(3), v.next_step()), ("", Some(3)));
    }

    #[test]
    fn reads_labor() {
        let groups = read_labor_groups(&json!([{ "name": "Brakes", "types": ["part", "labor"], "items": [
            { "name": "Mechanical - Hydraulic", "types": ["part", "labor"], "partsComponents": [],
              "laborComponents": [{ "name": "CALIPER", "operation": "Remove & Replace" }] },
            { "name": "Tune-Up", "types": ["part"], "partsComponents": [], "laborComponents": [] }]}]));
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].subgroups.len(), 1);
        assert_eq!(groups[0].subgroups[0].operations[0].component, "CALIPER");
        let d = read_labor_detail(&json!({ "applicationGroups": [{ "procedureNote": "Includes: Bleed Brakes.",
            "items": [{ "vehicleApplication": "Gas", "additionalApplication": "Front or Rear,Both Sides", "standardTime": "1.1" }],
            "combinationProcedures": [{ "component": "DISC ROTOR", "noteProcedures": [{ "component": "DISC ROTOR",
              "operation": "Replace", "skillLevel": "B", "procedureNote": null,
              "items": [{ "vehicleApplication": null, "additionalApplication": "Each", "standardTime": "0.3" }] }] }] }] }));
        assert_eq!(d.note, "Includes: Bleed Brakes.");
        assert_eq!((d.times[0].applies.as_str(), d.times[0].hours.as_str()), ("Gas · Front or Rear, Both Sides", "1.1"));
        assert_eq!(d.combinations[0].0, "DISC ROTOR");
        assert_eq!(d.combinations[0].2[0].hours, "0.3");
    }

    #[test]
    fn finds_the_specs_article() {
        let v = json!({ "items": [{ "name": "Common Specs & Procedures", "categoryKey": "General Information|Specifications Index",
            "items": [{ "name": "COMMON SPECS", "id": "A123" }] }, { "name": "Fluids", "categoryKey": "", "items": [] }] });
        assert_eq!(read_specs_article(&v).as_deref(), Some("A123"));
    }
}