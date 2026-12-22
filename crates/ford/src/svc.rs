//! Software validation codes (SVC) for field service actions: the same two requests Ford's "FSA Software
//! Verification Form" makes.
//!
//!   1. `/FSASoftwareVerification?vin=…&vid=…&modelYear=…`: the form's page. It lists the FSAs that need an SVC for
//!      this VIN (its dropdown; "**" after one: some vehicles in the FSA don't need it), and two lists in its script:
//!      `IDS_array` (FSAs checked with IDS's records) and `JV_FSA_array` (checked another way: only on Ford's form).
//!   2. `/FSASoftwareVerification/FsaVerificationFunc?vin=…&data=<FSA>&vid=…&modelYear=…&language=EN&dealerCode=…
//!      &idsFlag=…`: `[true, …, …, …, "<code>"]` when the updates are done, `[false, "<modules>", "<status>"]` when
//!      they aren't, otherwise an error (its message in the 2nd and 3rd places).
//!
//! The form is kept ten minutes per VIN. Codes retrieved are kept on this computer (`svc.json` in the manual's
//! cache folder, half a year), so they show straight away next time.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::Value;
use workbench_net::{Http, Method};

use crate::vehicle::enc;
use crate::{Error, Ford, Result};

const KEEP_FORM: Duration = Duration::from_secs(10 * 60);
const KEEP_CODES: i64 = 180 * 24 * 3600 * 1000;

/// One FSA on the form: its number, and whether only some vehicles in it need an SVC ("**")
#[derive(Debug, Clone, PartialEq)]
pub struct SvcFsa {
    pub number: String,
    pub some: bool,
}

/// The form, read
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SvcForm {
    pub url: String,
    pub fsas: Vec<SvcFsa>,
    /// Checked with IDS's records (`idsFlag=true`)
    pub ids: Vec<String>,
    /// Checked another way: Ford's own form only
    pub jv: Vec<String>,
}

impl SvcForm {
    pub fn get(&self, fsa: &str) -> Option<&SvcFsa> {
        let fsa = tidy(fsa);
        self.fsas.iter().find(|f| f.number == fsa)
    }
}

/// What Ford said about an FSA's code
#[derive(Debug, Clone, PartialEq)]
pub enum Svc {
    /// The updates are done: the code
    Code(String),
    /// Not yet: which modules, and their status (Ford's words)
    Incomplete { modules: String, detail: String },
    /// Checked another way: on Ford's own form (its address)
    UsePts(String),
    /// Ford's own error
    Failed(String),
}

/// An FSA number as the form has it ("24s10**" → "24S10")
pub fn tidy(fsa: &str) -> String {
    fsa.trim()
        .trim_end_matches('*')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(12)
        .collect::<String>()
        .to_uppercase()
}

/// `var NAME = ["a", "b"]` in a page's script, upper case
fn script_list(html: &str, name: &str) -> Vec<String> {
    let Some(at) = html.find(&format!("var {name}")).or_else(|| html.find(&format!("var  {name}"))) else {
        return Vec::new();
    };
    let rest = &html[at..];
    let (Some(open), Some(close)) = (rest.find('['), rest.find(']')) else { return Vec::new() };
    if close < open || rest[..open].contains(';') {
        return Vec::new();
    }
    rest[open + 1..close]
        .split(',')
        .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\'').trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// The form's page read: its FSAs (`<li class="… custom-dropdown-item …" data-value="24S10**">`) and lists
pub fn read_form(html: &str, url: &str) -> SvcForm {
    let mut form = SvcForm {
        url: url.to_string(),
        ids: script_list(html, "IDS_array"),
        jv: script_list(html, "JV_FSA_array"),
        ..Default::default()
    };
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find("<li").map(|x| x + from) {
        let tag_end = lower[i..].find('>').map(|x| x + i).unwrap_or(lower.len());
        let tag = &html[i..tag_end];
        let close = lower[tag_end..].find("</li>").map(|x| x + tag_end).unwrap_or(lower.len());
        from = close.max(i + 3);
        if !tag.to_ascii_lowercase().contains("custom-dropdown-item") {
            continue;
        }
        let value = attr(tag, "data-value").unwrap_or_default();
        let inner = crate::html::clean(&strip_tags(&html[(tag_end + 1).min(close)..close]));
        let raw = if value.trim().is_empty() { inner } else { value };
        let number = tidy(&raw);
        if !number.is_empty() && !form.fsas.iter().any(|f| f.number == number) {
            form.fsas.push(SvcFsa {
                number,
                some: raw.trim().ends_with("**"),
            });
        }
    }
    form
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let at = lower.find(&format!("{name}="))? + name.len() + 1;
    let rest = &tag[at..];
    let q = rest.chars().next()?;
    if q == '"' || q == '\'' {
        rest[1..].find(q).map(|e| rest[1..1 + e].to_string())
    } else {
        Some(rest.split([' ', '>']).next().unwrap_or("").to_string())
    }
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in s.chars() {
        match c {
            '<' => inside = true,
            '>' => {
                inside = false;
                out.push(' ');
            }
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out
}

/// FsaVerificationFunc's answer read
pub fn read_answer(body: &str) -> Result<Svc> {
    let d: Value = serde_json::from_str(body.trim()).map_err(|_| Error::Format("Ford's answer couldn't be read".into()))?;
    let Some(a) = d.as_array() else {
        return Err(Error::Format("Ford's answer couldn't be read".into()));
    };
    let s = |i: usize| match a.get(i) {
        Some(Value::String(x)) => x.trim().to_string(),
        Some(Value::Null) | None => String::new(),
        Some(v) => v.to_string(),
    };
    let flag = |v: Option<&Value>| match v {
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::String(x)) if x.eq_ignore_ascii_case("true") => Some(true),
        Some(Value::String(x)) if x.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    };
    Ok(match flag(a.first()) {
        Some(true) => {
            let code = s(4);
            if code.is_empty() || code == "null" || code == "undefined" {
                Svc::Failed("Ford said the updates are done but sent no code".into())
            } else {
                Svc::Code(code)
            }
        }
        Some(false) => Svc::Incomplete {
            modules: s(1),
            detail: s(2),
        },
        None => {
            let said: Vec<String> = [s(1), s(2)].into_iter().filter(|x| !x.is_empty() && x != "null").collect();
            Svc::Failed(if said.is_empty() { "Ford returned an error".into() } else { said.join(" — ") })
        }
    })
}

impl Ford {
    fn svc_file(&self) -> Option<std::path::PathBuf> {
        self.cache.as_ref().map(|c| c.join("svc.json"))
    }

    fn read_svc_file(&self) -> BTreeMap<String, (String, i64)> {
        let Some(f) = self.svc_file() else { return BTreeMap::new() };
        let Ok(text) = std::fs::read_to_string(f) else { return BTreeMap::new() };
        let v: Value = serde_json::from_str(&text).unwrap_or_default();
        v.as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| Some((k.clone(), (v["code"].as_str()?.to_string(), v["at"].as_i64().unwrap_or(0)))))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The codes already retrieved for a VIN: FSA → (code, when, ms since 1970)
    pub fn svc_saved(&self, vin: &str) -> BTreeMap<String, (String, i64)> {
        let prefix = format!("{}|", vin.trim().to_uppercase());
        self.read_svc_file()
            .into_iter()
            .filter_map(|(k, v)| k.strip_prefix(&prefix).map(|f| (f.to_string(), v)))
            .collect()
    }

    fn save_svc(&self, vin: &str, fsa: &str, code: &str) {
        let Some(f) = self.svc_file() else { return };
        let now = now_ms();
        let mut all = self.read_svc_file();
        all.retain(|_, (_, at)| now - *at < KEEP_CODES);
        all.insert(format!("{}|{}", vin.trim().to_uppercase(), tidy(fsa)), (code.to_string(), now));
        let out: serde_json::Map<String, Value> = all
            .into_iter()
            .map(|(k, (code, at))| (k, serde_json::json!({ "code": code, "at": at })))
            .collect();
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, Value::Object(out).to_string());
    }

    /// The year and vehicle ID the form wants
    async fn svc_vehicle(&self, vin: &str) -> Result<(String, String, String)> {
        let book = self.book(vin).await?;
        let year = if book.vehicle.year.is_empty() {
            book.param("modelYear").to_string()
        } else {
            book.vehicle.year.clone()
        };
        Ok((book.vin.clone(), book.param("vehicleId").to_string(), year))
    }

    /// Which FSAs need an SVC for this VIN (the form, kept ten minutes)
    pub async fn svc_form(&self, vin: &str) -> Result<SvcForm> {
        let key = vin.trim().to_uppercase();
        if let Some((at, f)) = self.svc_forms.lock().expect("svc lock").get(&key) {
            if at.elapsed() < KEEP_FORM {
                return Ok(f.clone());
            }
        }
        let (vin, vid, year) = self.svc_vehicle(vin).await?;
        let url = format!(
            "{}/FSASoftwareVerification?vin={}&vid={}&modelYear={}",
            crate::paths::PTS,
            enc(&vin),
            enc(&vid),
            enc(&year)
        );
        let html = self.text(self.url(&url)?).await?;
        let form = read_form(&html, &url);
        self.log(&format!(
            "   SVC form: {}",
            if form.fsas.is_empty() {
                "no FSAs need an SVC".to_string()
            } else {
                form.fsas
                    .iter()
                    .map(|f| format!("{}{}", f.number, if f.some { "**" } else { "" }))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        ));
        self.svc_forms.lock().expect("svc lock").insert(key, (Instant::now(), form.clone()));
        Ok(form)
    }

    /// Asks Ford for an FSA's SVC (with the dealer code from Settings); a code is kept
    pub async fn svc(&self, vin: &str, fsa: &str) -> Result<Svc> {
        let fsa = tidy(fsa);
        let dealer = self.dealer_code.trim().to_string();
        if dealer.is_empty() {
            return Ok(Svc::Failed("Set your dealer code in Settings first".into()));
        }
        let form = self.svc_form(vin).await?;
        if form.jv.contains(&fsa) {
            return Ok(Svc::UsePts(form.url.clone()));
        }
        let (vin, vid, year) = self.svc_vehicle(vin).await?;
        let url = format!(
            "{}/FSASoftwareVerification/FsaVerificationFunc?vin={}&data={}&vid={}&modelYear={}&language=EN&dealerCode={}&idsFlag={}",
            crate::paths::PTS,
            enc(&vin),
            enc(&fsa),
            enc(&vid),
            enc(&year),
            enc(&dealer),
            if form.ids.contains(&fsa) { "true" } else { "false" }
        );
        let req = Http::request(Method::GET, self.url(&url)?)
            .header("Accept", "application/json, text/javascript, */*; q=0.01")
            .header("X-Requested-With", "XMLHttpRequest")
            .header("Referer", &form.url);
        let res = self.fetch(req).await?;
        // (whether it worked, and its length: the code itself isn't written down)
        let answer = read_answer(&res.body);
        self.log(&format!(
            "   SVC {fsa}: {}",
            match &answer {
                Ok(Svc::Code(_)) => "a code".to_string(),
                Ok(Svc::Incomplete { .. }) => "conditions not met".to_string(),
                Ok(Svc::UsePts(_)) => "use PTS's form".to_string(),
                Ok(Svc::Failed(m)) => format!("error: {}", m.chars().take(200).collect::<String>()),
                Err(_) => format!("unreadable ({} characters)", res.body.len()),
            }
        ));
        match answer {
            Ok(Svc::Code(c)) => {
                self.save_svc(&vin, &fsa, &c);
                Ok(Svc::Code(c))
            }
            Ok(other) => Ok(other),
            Err(e) => {
                if crate::looks_like_sign_in(&res.body) {
                    return Err(Error::NeedsLogin);
                }
                Err(e)
            }
        }
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_form() {
        let html = r#"<script>var IDS_array = ["24S10", '23s55'];
            var JV_FSA_array = [];</script>
            <ul class="custom-dropdown"><li class="custom-dropdown-item" data-value="24S10">24S10</li>
            <li class="x custom-dropdown-item" data-value="23S55**"><span>23S55**</span></li>
            <li class="other">nope</li><li class="custom-dropdown-item">25C01</li></ul>"#;
        let f = read_form(html, "u");
        assert_eq!(
            f.fsas,
            vec![
                SvcFsa { number: "24S10".into(), some: false },
                SvcFsa { number: "23S55".into(), some: true },
                SvcFsa { number: "25C01".into(), some: false },
            ]
        );
        assert_eq!(f.ids, ["24S10", "23S55"]);
        assert!(f.jv.is_empty());
        assert!(f.get("23s55**").is_some());
    }

    #[test]
    fn reads_fords_answers() {
        assert_eq!(read_answer(r#"[true, "", "", null, "A1B2C3"]"#).unwrap(), Svc::Code("A1B2C3".into()));
        assert_eq!(read_answer(r#"["true", "", "", "", 12345]"#).unwrap(), Svc::Code("12345".into()));
        assert_eq!(
            read_answer(r#"[false, "PCM, BCM", "Not updated"]"#).unwrap(),
            Svc::Incomplete { modules: "PCM, BCM".into(), detail: "Not updated".into() }
        );
        assert_eq!(read_answer(r#"[true, "", "", "", null]"#).unwrap(), Svc::Failed("Ford said the updates are done but sent no code".into()));
        assert_eq!(read_answer(r#"["error", "Invalid dealer", null]"#).unwrap(), Svc::Failed("Invalid dealer".into()));
        assert!(read_answer("<html>").is_err());
    }
}