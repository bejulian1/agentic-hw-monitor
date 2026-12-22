//! PC-oppsettet på PC-visning (`ui.json › pcView`): kabinettet, kjølingen,
//! skjermkortformen, strømforsyningen og diskene slik brukeren har satt dem.
//!
//! Dette er brukerens beskrivelse av maskinen, ikke målinger. Appen leser
//! ingen av feltene fra maskinvaren uten at det står «auto», og siden merker
//! alt herfra som brukeroppsett. Felt for felt: et ukjent felt hoppes over, og
//! et ugyldig felt får standardverdien uten å ta med seg de andre
//! (`settings::lenient`).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const FORMS: [&str; 3] = ["atx", "matx", "itx"];
pub const RAMS: [u8; 3] = [1, 2, 4];
pub const COOLERS: [&str; 3] = ["aio-push-pull", "aio-single", "air"];
pub const RADIATORS: [u16; 4] = [120, 240, 280, 360];
pub const PLACEMENTS: [&str; 3] = ["top", "front", "rear"];
pub const GPUS: [&str; 4] = ["auto", "none", "2", "3"];
pub const DISK_MODES: [&str; 2] = ["auto", "manual"];
pub const COLORS: [&str; 3] = ["graphite", "black", "white"];
pub const LIGHTS: [&str; 4] = ["off", "white", "rgb", "accent"];
pub const PCBS: [&str; 2] = ["black", "green"];
pub const VIEWS: [&str; 3] = ["auto", "3d", "2d"];

pub const PSU_NAME_MAX: usize = 40;
pub const PSU_W: (u16, u16) = (100, 3000);
/// Flest disker av hver type i modellen (NVMe, 2,5" SSD, 3,5" HDD).
pub const DISK_MAX: [u8; 3] = [4, 6, 6];

/// Kjente strømforsyninger som hurtigvalg: navn og nominell effekt.
pub const PSU_CHOICES: [(&str, u16); 6] = [
    ("Corsair CS650M", 650),
    ("Corsair RM750x", 750),
    ("Corsair RM850x", 850),
    ("Seasonic Focus GX-750", 750),
    ("be quiet! Pure Power 12 M", 650),
    ("Corsair SF750", 750),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PcView {
    /// Hovedkort- og kabinettformat.
    pub form: String,
    /// Antall RAM-brikker som tegnes.
    pub ram: u8,
    pub cooler: String,
    pub radiator: u16,
    pub placement: String,
    /// Skjermkortet: «auto» følger kortet som er funnet.
    pub gpu: String,
    pub psu_name: String,
    pub psu_w: u16,
    /// Deksel over strømforsyningen.
    pub shroud: bool,
    /// «auto» følger diskene som er funnet; «manual» bruker antallene under.
    pub disks: String,
    pub nvme: u8,
    pub ssd: u8,
    pub hdd: u8,
    pub color: String,
    pub light: String,
    /// Loddemasken på hovedkortet og skjermkortet.
    pub pcb: String,
    /// «auto» viser 3D når det kan tegnes.
    pub view: String,
    /// Fargelegg delene etter målt temperatur.
    pub thermal: bool,
    /// Vis luftstrømmen gjennom kabinettet.
    pub airflow: bool,
}

impl Default for PcView {
    fn default() -> Self {
        PcView {
            form: "atx".into(),
            ram: 4,
            cooler: "aio-push-pull".into(),
            radiator: 360,
            placement: "top".into(),
            gpu: "auto".into(),
            psu_name: "Corsair CS650M".into(),
            psu_w: 650,
            shroud: true,
            disks: "auto".into(),
            nvme: 1,
            ssd: 1,
            hdd: 0,
            color: "graphite".into(),
            light: "white".into(),
            pcb: "black".into(),
            view: "auto".into(),
            thermal: false,
            airflow: false,
        }
    }
}

/// Det som kan leses av maskinen, til «Auto fra denne PC-en».
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub board: Option<String>,
    /// Antall minnebrikker (SPD), når de kan telles.
    pub sticks: Option<usize>,
}

pub const PRESETS: [&str; 4] = ["atx-aio", "air", "matx", "auto"];

/// Formatet ut fra modellnavnet på hovedkortet: «…ITX»/«B650I» er Mini-ITX,
/// «B550M» er mATX, ellers ATX. Uten navn kan det ikke avgjøres.
pub fn guess_form(board: &str) -> Option<&'static str> {
    let up = board.to_uppercase();
    if up.trim().is_empty() {
        return None;
    }
    let words: Vec<&str> = up.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if words.contains(&"ITX") {
        return Some("itx");
    }
    if up.contains("MICRO-ATX") || words.contains(&"MATX") {
        return Some("matx");
    }
    // Brikkesettet (bokstav, tre sifre og eventuelt E) etterfulgt av M eller I,
    // rett etter eller som eget ledd («B650E-I»).
    for (i, w) in words.iter().enumerate() {
        let b = w.as_bytes();
        if b.len() < 4 || !b[0].is_ascii_alphabetic() || !b[1..4].iter().all(u8::is_ascii_digit) {
            continue;
        }
        let rest = w[4..].strip_prefix('E').unwrap_or(&w[4..]);
        let next = if rest.is_empty() { words.get(i + 1).copied().unwrap_or("") } else { rest };
        match (rest.is_empty(), next) {
            (_, "I") => return Some("itx"),
            (_, "M") => return Some("matx"),
            (false, r) if r.starts_with('M') => return Some("matx"),
            _ => {}
        }
    }
    Some("atx")
}

impl PcView {
    /// Oppsettet i en forhåndsprofil. Navnet på strømforsyningen, fargene og
    /// valgt visning beholdes: de er brukerens egne og hører ikke til profilen.
    pub fn preset(&self, id: &str, found: &Found) -> PcView {
        let base = PcView {
            psu_name: self.psu_name.clone(),
            psu_w: self.psu_w,
            color: self.color.clone(),
            light: self.light.clone(),
            pcb: self.pcb.clone(),
            view: self.view.clone(),
            thermal: self.thermal,
            airflow: self.airflow,
            ..PcView::default()
        };
        match id {
            "air" => PcView { cooler: "air".into(), ..base },
            "matx" => PcView { form: "matx".into(), ram: 2, cooler: "aio-single".into(), radiator: 240, ..base },
            "auto" => {
                let form = found.board.as_deref().and_then(guess_form).unwrap_or(self.form.as_str()).to_string();
                let ram = match found.sticks {
                    Some(0) | None => self.ram,
                    Some(1) => 1,
                    Some(2 | 3) => 2,
                    Some(_) => 4,
                };
                PcView { form, ram, cooler: self.cooler.clone(), radiator: self.radiator, placement: self.placement.clone(), shroud: self.shroud, ..base }
            }
            _ => base,
        }
    }

    /// Profilen som gir nøyaktig dette oppsettet.
    pub fn matching_preset(&self) -> Option<&'static str> {
        PRESETS[..3].iter().copied().find(|id| self.preset(id, &Found::default()) == *self)
    }

    /// RAM-brikkene som får plass (Mini-ITX har to spor).
    pub fn ram_fit(&self) -> u8 {
        if self.form == "itx" { self.ram.min(2) } else { self.ram }
    }

    /// Radiatoren som får plass i kabinettet.
    pub fn radiator_fit(&self) -> u16 {
        if self.placement == "rear" {
            return 120;
        }
        match self.form.as_str() {
            "itx" => self.radiator.min(240),
            "matx" => self.radiator.min(280),
            _ => self.radiator,
        }
    }

    pub fn aio(&self) -> bool {
        self.cooler != "air"
    }

    /// Fletter inn en delvis `pcView`-endring.
    pub fn merge(&self, p: &Value) -> Result<PcView, String> {
        let Some(o) = p.as_object() else { return Err(crate::tr!("pcView må være et objekt").into()) };
        let mut s = self.clone();
        for (k, v) in o {
            let bad = || crate::trf!("Ugyldig verdi for {felt} i PC-oppsettet", felt = k);
            let pick = |list: &[&str]| v.as_str().filter(|x| list.contains(x)).map(String::from).ok_or_else(bad);
            let int = || v.as_f64().filter(|n| n.is_finite() && *n >= 0.0).map(|n| n.round()).ok_or_else(bad);
            match k.as_str() {
                "form" => s.form = pick(&FORMS)?,
                "ram" => s.ram = RAMS.into_iter().find(|n| v.as_u64() == Some(u64::from(*n))).ok_or_else(bad)?,
                "cooler" => s.cooler = pick(&COOLERS)?,
                "radiator" => s.radiator = RADIATORS.into_iter().find(|n| v.as_u64() == Some(u64::from(*n))).ok_or_else(bad)?,
                "placement" => s.placement = pick(&PLACEMENTS)?,
                "gpu" => s.gpu = pick(&GPUS)?,
                "psuName" => {
                    let t = v.as_str().ok_or_else(bad)?.trim();
                    if t.chars().count() > PSU_NAME_MAX || t.chars().any(char::is_control) {
                        return Err(crate::trf!("Navnet på strømforsyningen kan ha høyst {antall} tegn", antall = PSU_NAME_MAX));
                    }
                    s.psu_name = t.to_string();
                }
                "psuW" => s.psu_w = int()?.clamp(f64::from(PSU_W.0), f64::from(PSU_W.1)) as u16,
                "shroud" => s.shroud = v.as_bool().ok_or_else(bad)?,
                "disks" => s.disks = pick(&DISK_MODES)?,
                "nvme" => s.nvme = int()?.min(f64::from(DISK_MAX[0])) as u8,
                "ssd" => s.ssd = int()?.min(f64::from(DISK_MAX[1])) as u8,
                "hdd" => s.hdd = int()?.min(f64::from(DISK_MAX[2])) as u8,
                "color" => s.color = pick(&COLORS)?,
                "light" => s.light = pick(&LIGHTS)?,
                "pcb" => s.pcb = pick(&PCBS)?,
                "view" => s.view = pick(&VIEWS)?,
                "thermal" => s.thermal = v.as_bool().ok_or_else(bad)?,
                "airflow" => s.airflow = v.as_bool().ok_or_else(bad)?,
                _ => {}
            }
        }
        Ok(s)
    }

    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| json!({}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standarden_er_atx_med_push_pull_og_fire_brikker() {
        let d = PcView::default();
        assert_eq!((d.form.as_str(), d.ram, d.cooler.as_str(), d.radiator), ("atx", 4, "aio-push-pull", 360));
        assert_eq!((d.psu_name.as_str(), d.psu_w), ("Corsair CS650M", 650));
        assert_eq!(PSU_CHOICES[0], ("Corsair CS650M", 650));
        assert_eq!(d.matching_preset(), Some("atx-aio"));
        assert_eq!(PcView::default().merge(&d.to_value()).unwrap(), d, "rundtur");
    }

    #[test]
    fn delvis_endring_og_ugyldige_verdier() {
        let d = PcView::default();
        let s = d.merge(&json!({"pcb": "green", "ram": 2, "psuName": "  Seasonic Focus ", "psuW": 99999, "hdd": 40, "ukjent": 1})).unwrap();
        assert_eq!((s.pcb.as_str(), s.ram, s.psu_name.as_str(), s.psu_w, s.hdd), ("green", 2, "Seasonic Focus", 3000, 6));
        assert_eq!(s.form, "atx", "resten beholdes");
        for bad in [json!({"ram": 3}), json!({"pcb": "rød"}), json!({"radiator": 480}), json!({"psuName": "x".repeat(41)}), json!({"psuName": "a\nb"}), json!({"psuW": "mye"}), json!([]), json!({"shroud": 1})] {
            assert!(d.merge(&bad).is_err(), "{bad}");
        }
        assert_eq!(d.merge(&json!({"psuName": ""})).unwrap().psu_name, "", "tomt navn er lov");
    }

    #[test]
    fn varme_og_luftstroem_er_et_visningsvalg() {
        let d = PcView::default();
        assert!(!d.thermal && !d.airflow, "vanlig visning er standard");
        let s = d.merge(&json!({"thermal": true, "airflow": true})).unwrap();
        assert!(s.thermal && s.airflow);
        assert_eq!(s.matching_preset(), Some("atx-aio"), "visningen endrer ikke profilen");
        assert!(s.preset("air", &Found::default()).thermal, "en ny profil beholder visningen");
        assert!(d.merge(&json!({"thermal": "ja"})).is_err());
        assert_eq!(d.merge(&s.to_value()).unwrap(), s, "rundtur");
    }

    #[test]
    fn formatet_leses_av_modellnavnet() {
        for (name, form) in [
            ("ROG STRIX B550-F GAMING", "atx"),
            ("B550M AORUS ELITE", "matx"),
            ("PRIME B650M-A II", "matx"),
            ("ROG STRIX B650E-I GAMING WIFI", "itx"),
            ("B650I AORUS ULTRA", "itx"),
            ("X570 Phantom Gaming-ITX/TB3", "itx"),
            ("MAG B650 TOMAHAWK", "atx"),
        ] {
            assert_eq!(guess_form(name), Some(form), "{name}");
        }
        assert_eq!(guess_form("  "), None);
    }

    #[test]
    fn profilene_beholder_brukerens_egne_valg() {
        let own = PcView { psu_name: "Min PSU".into(), psu_w: 1000, pcb: "green".into(), view: "2d".into(), ..Default::default() };
        for id in PRESETS {
            let p = own.preset(id, &Found::default());
            assert_eq!((p.psu_name.as_str(), p.psu_w, p.pcb.as_str(), p.view.as_str()), ("Min PSU", 1000, "green", "2d"), "{id}");
            assert_eq!(PcView::default().merge(&p.to_value()).unwrap(), p, "{id} er gyldig");
        }
        let auto = own.preset("auto", &Found { board: Some("B550M PRO".into()), sticks: Some(2) });
        assert_eq!((auto.form.as_str(), auto.ram, auto.disks.as_str(), auto.gpu.as_str()), ("matx", 2, "auto", "auto"));
        let unknown = own.preset("auto", &Found::default());
        assert_eq!((unknown.form.as_str(), unknown.ram), ("atx", 4), "det som ikke kan leses, står som før");
        assert_eq!(own.preset("air", &Found::default()).matching_preset(), Some("air"));
    }

    #[test]
    fn bakfestet_har_en_viftebredde_og_husker_toppvalget() {
        let rear = PcView::default().merge(&json!({"placement": "rear"})).unwrap();
        assert_eq!(rear.radiator_fit(), 120);
        assert_eq!(rear.merge(&json!({"placement": "top"})).unwrap().radiator_fit(), 360);
        let small = rear.merge(&json!({"form": "itx", "radiator": 120, "placement": "front"})).unwrap();
        assert_eq!(small.radiator_fit(), 120);
        assert_eq!(PcView::default().merge(&small.to_value()).unwrap(), small);
    }

    #[test]
    fn kabinettet_begrenser_ram_og_radiator() {
        let itx = PcView { form: "itx".into(), ..Default::default() };
        assert_eq!((itx.ram_fit(), itx.radiator_fit()), (2, 240));
        let matx = PcView { form: "matx".into(), ..Default::default() };
        assert_eq!((matx.ram_fit(), matx.radiator_fit()), (4, 280));
        assert_eq!(PcView::default().radiator_fit(), 360);
    }
}
