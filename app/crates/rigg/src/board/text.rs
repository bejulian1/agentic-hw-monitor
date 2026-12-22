//! Hva komponentene heter, hva de gjør og hvordan de kjennes igjen.

use super::parts::{Comp, Family, Kind, Net};
use crate::lys3d::layout::Role;
use rigg_core::{tr, trf};

pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Gpu => tr!("GPU-brikke"),
        Kind::Memory => tr!("Minnebrikke"),
        Kind::Coil => tr!("Spole"),
        Kind::PowerStage => tr!("MOSFET-trinn"),
        Kind::PolyCap => tr!("Polymerkondensator"),
        Kind::Mlcc => tr!("Keramisk kondensator"),
        Kind::Resistor => tr!("Motstand"),
        Kind::Shunt => tr!("Målemotstand"),
        Kind::Fuse => tr!("Sikring"),
        Kind::Controller => tr!("Fasestyring"),
        Kind::Flash => tr!("BIOS-brikke"),
        Kind::Crystal => tr!("Krystall"),
        Kind::Regulator => tr!("Spenningsomformer"),
        Kind::Monitor => tr!("Effektmåler"),
        Kind::LedDriver => tr!("Lysdriver"),
        Kind::UsbPd => tr!("USB-C-styring"),
        Kind::PowerPlug => tr!("Strømkontakt"),
        Kind::EdgePlug => tr!("PCIe-kontakt"),
        Kind::VideoPort => tr!("Skjermutgang"),
        Kind::Header => tr!("Pinnekontakt"),
        Kind::TestPad => tr!("Målepunkt"),
        Kind::MotorDriver => tr!("Motordriver"),
        Kind::Hall => tr!("Hall-sensor"),
        Kind::Winding => tr!("Motorvikling"),
        Kind::Magnet => tr!("Magnetring"),
        Kind::Bearing => tr!("Lager og aksel"),
        Kind::Rotor => tr!("Rotor med blader"),
    }
}

pub fn name(c: &Comp) -> &'static str {
    kind_name(c.kind)
}

/// Hva akkurat denne komponenten gjør.
pub fn purpose(c: &Comp) -> String {
    if let Some(role) = c.role {
        return small(role, c.kind == Kind::Resistor);
    }
    let core = c.nets.contains(&Net::Vcore) || c.nets.iter().any(|n| matches!(n, Net::Switch(p) if *p <= 8));
    match c.kind {
        Kind::Gpu => tr!("Regner ut bildet. Brikken bruker over hundre ampere ved rundt én volt, og derfor sitter strømfasene tett inntil den.").into(),
        Kind::Memory => tr!("Holder teksturer og bilder. Lederne inn til GPU-en er like lange, så signalene kommer fram samtidig.").into(),
        Kind::Coil if c.id == "L11" => tr!("Lagrer energi i den lille omformeren som lager hjelpespenningene.").into(),
        Kind::Coil if core => tr!("Gjør pulsene fra MOSFET-trinnet om til jevn strøm. Strømmen kan ikke endre seg brått gjennom spolen.").into(),
        Kind::Coil => tr!("Jevner ut strømmen til minnet, på samme måte som spolene for GPU-kjernen.").into(),
        Kind::PowerStage => tr!("To transistorer som slår 12 V av og på flere hundre tusen ganger i sekundet. Hvor lenge de er på, bestemmer spenningen ut.").into(),
        Kind::PolyCap if c.nets.contains(&Net::V12) => tr!("Lager et forråd av 12 V tett ved fasene, så strømtoppene ikke når kabelen.").into(),
        Kind::PolyCap if core => tr!("Holder kjernespenningen jevn når GPU-en plutselig trenger mer strøm.").into(),
        Kind::PolyCap => tr!("Holder minnespenningen jevn.").into(),
        Kind::Shunt => tr!("Slipper all strømmen gjennom en svært liten, kjent motstand. Spenningen over den viser hvor mye strøm kortet trekker.").into(),
        Kind::Fuse => tr!("Bryter kretsen hvis noe kortslutter, før kabelen eller kortet tar skade.").into(),
        Kind::Controller => tr!("Bestemmer når hvert MOSFET-trinn skal slå på. Fasene går i tur og orden, så strømmen blir jevnere.").into(),
        Kind::Flash => tr!("Lagrer oppstartskoden og grensene for effekt, klokke og vifte.").into(),
        Kind::Crystal => tr!("Svinger 27 millioner ganger i sekundet. Alle klokkene på kortet utledes fra den.").into(),
        Kind::Regulator => tr!("Lager de små spenningene som BIOS, lys og styring trenger.").into(),
        Kind::Monitor => tr!("Leser målemotstandene og regner ut effekten som driveren viser.").into(),
        Kind::LedDriver => tr!("Styrer strømmen til de røde, grønne og blå lysdiodene.").into(),
        Kind::UsbPd => tr!("Avtaler retning og strøm med det som kobles til USB-C.").into(),
        Kind::PowerPlug => tr!("Tar imot 12 V fra strømforsyningen. Her starter strømveien til GPU-en.").into(),
        Kind::EdgePlug => tr!("Kobler kortet til hovedkortet: 16 datalinjer, og 12 V som her mater minnet.").into(),
        Kind::VideoPort => tr!("Sender bildet til skjermen.").into(),
        Kind::Header if c.motor => tr!("Fire ledninger: jord, 12 V, turtall tilbake og fartssignalet inn.").into(),
        Kind::Header if c.nets.contains(&Net::FanTach) => tr!("Gir viftene 12 V og fartssignal, og leser turtallet tilbake.").into(),
        Kind::Header => tr!("Fører strøm og farge til lysene i dekselet.").into(),
        Kind::TestPad => trf!("Bart metall der {nett} kan måles med et instrument.", nett = c.nets[0].name()),
        Kind::MotorDriver => tr!("Sender strøm gjennom to faser om gangen og flytter magnetfeltet rundt.").into(),
        Kind::Hall => tr!("Merker når en magnetpol passerer. Slik vet driveren hvor rotoren er, og hvor fort den går.").into(),
        Kind::Winding => tr!("Kobbertråd rundt en stålpol. Med strøm i blir den en magnet som drar rotoren videre.").into(),
        Kind::Magnet => tr!("Permanentmagneter med vekslende poler. De følger feltet fra viklingene.").into(),
        Kind::Bearing => tr!("Holder akselen på plass med lite friksjon.").into(),
        Kind::Rotor => tr!("Delen som går rundt. Stålkoppen leder magnetfeltet, og bladene flytter luften.").into(),
        Kind::Mlcc => tr!("Filtrerer raske forstyrrelser tett ved driveren.").into(),
        Kind::Resistor => String::new(),
    }
}

fn small(role: Role, resistor: bool) -> String {
    match role {
        Role::Gpu if resistor => tr!("Setter et fast nivå på et styresignal ved GPU-en.").into(),
        Role::Gpu => tr!("Et lite forråd av strøm rett ved GPU-en. Den svarer på nanosekunder, lenge før fasene rekker det.").into(),
        Role::Memory(n) => trf!("Holder spenningen ren for minnebrikke M{nr}.", nr = n),
        Role::PhaseIn(n) => trf!("Tar strømpulsene på inngangen til fase {nr}.", nr = n),
        Role::PhaseOut(n) => trf!("Fjerner den siste rippelen etter spolen i fase {nr}.", nr = n),
        Role::PhaseGate(n) => trf!("Hjelper transistorene i fase {nr} å slå raskt og rent på og av.", nr = n),
        Role::Lane(n) => trf!("Sitter i serie med PCIe-linje {nr}. Den slipper data gjennom, men stopper likespenning.", nr = n - 1),
        Role::Video(n) => trf!("Sitter i serie med signalet til skjermutgang J{nr}. Den stopper likespenning.", nr = n + 10),
        Role::Support(i) => trf!("Støtter {krets} med filtrering og faste nivåer.", krets = crate::lys3d::layout::ICS[i as usize].reference),
        Role::Crystal => tr!("Finjusterer frekvensen til krystallen.").into(),
        Role::Bulk => tr!("Demper støy på 12 V før den når fasene.").into(),
    }
}

/// Hvordan komponenten kjennes igjen på et ekte kort.
pub fn looks(c: &Comp) -> &'static str {
    match c.kind {
        Kind::Gpu => tr!("Den største brikken, midt på kortet, med en blank silisiumflate."),
        Kind::Memory => tr!("Like, matte brikker i en ring rundt GPU-en."),
        Kind::Coil => tr!("Grå, firkantet blokk merket med verdien, for eksempel R22 for 0,22 µH."),
        Kind::PowerStage | Kind::Regulator | Kind::Controller | Kind::Monitor | Kind::LedDriver | Kind::UsbPd | Kind::MotorDriver => tr!("Liten, flat, sort brikke med loddede bein langs kantene og en prikk ved pinne 1."),
        Kind::Flash => tr!("Sort brikke med fire bøyde bein på hver side."),
        Kind::PolyCap => tr!("Rund metallboks. Det mørke feltet på toppen viser minussiden."),
        Kind::Mlcc => tr!("Lite, brunt korn med metall i begge ender, nesten alltid uten merking."),
        Kind::Resistor => tr!("Lite, sort korn med metall i begge ender."),
        Kind::Shunt => tr!("Bred, sort motstand merket R005, som betyr 5 mΩ."),
        Kind::Fuse => tr!("Lys brikke i serie med strømkontakten, ofte merket med ampere."),
        Kind::Crystal => tr!("Liten metallboks nær GPU-en, merket med frekvensen."),
        Kind::PowerPlug | Kind::EdgePlug | Kind::VideoPort | Kind::Header | Kind::TestPad => tr!("Sitter ved kanten eller åpent på kortet, med blottlagt metall."),
        Kind::Hall => tr!("Liten brikke med tre bein, rett under magnetringen."),
        Kind::Winding => tr!("Tettviklet, blank kobbertråd rundt hver pol."),
        Kind::Magnet => tr!("Mørk ring på innsiden av rotoren."),
        Kind::Bearing => tr!("Rør og kuleringer i midten av motoren."),
        Kind::Rotor => tr!("Nav og blader i ett stykke."),
    }
}

pub fn family_name(f: Family) -> &'static str {
    match f {
        Family::Input => tr!("12 V inn"),
        Family::Core => tr!("Kjernespenning"),
        Family::Memory => tr!("Minnespenning"),
        Family::Aux => tr!("Hjelpespenning"),
        Family::Data => tr!("Data"),
        Family::Control => tr!("Styring"),
        Family::Ground => tr!("Jord"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::parts;

    #[test]
    fn alle_komponentene_har_forklaring() {
        for c in parts::all() {
            assert!(!purpose(c).is_empty(), "{}", c.id);
            assert!(!looks(c).is_empty() && !name(c).is_empty(), "{}", c.id);
        }
    }
}
