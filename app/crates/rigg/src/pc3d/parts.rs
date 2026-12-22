//! Delene som kan velges i PC-modellen: navn, kategori, forklaring og siden
//! de hører til. Samme liste brukes av 3D, 2D, komponentlisten og
//! detaljpanelet.

use rigg_core::tr;

/// Rekkefølgen er rekkefølgen i listen. Nummeret brukes også til plukking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Comp {
    Cpu,
    Gpu,
    Ram,
    Board,
    Psu,
    Nvme,
    Ssd,
    Hdd,
    Pump,
    Hoses,
    Radiator,
    Push,
    Pull,
    AirCooler,
    Fans,
    Socket,
    Vrm,
    Power,
    Chipset,
    DimmSlots,
    Pcie,
    M2,
    Sata,
    Atx24,
    Eps,
    Battery,
    Audio,
    Bios,
    Headers,
    Io,
    Cables,
    Case,
    Glass,
    Front,
    Top,
    Shroud,
}

pub const COMPS: [Comp; 36] = [
    Comp::Cpu,
    Comp::Gpu,
    Comp::Ram,
    Comp::Board,
    Comp::Psu,
    Comp::Nvme,
    Comp::Ssd,
    Comp::Hdd,
    Comp::Pump,
    Comp::Hoses,
    Comp::Radiator,
    Comp::Push,
    Comp::Pull,
    Comp::AirCooler,
    Comp::Fans,
    Comp::Socket,
    Comp::Vrm,
    Comp::Power,
    Comp::Chipset,
    Comp::DimmSlots,
    Comp::Pcie,
    Comp::M2,
    Comp::Sata,
    Comp::Atx24,
    Comp::Eps,
    Comp::Battery,
    Comp::Audio,
    Comp::Bios,
    Comp::Headers,
    Comp::Io,
    Comp::Cables,
    Comp::Case,
    Comp::Glass,
    Comp::Front,
    Comp::Top,
    Comp::Shroud,
];

/// Gruppene i komponentlisten.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Main,
    Storage,
    Cooling,
    Board,
    Case,
}

pub const GROUPS: [Group; 5] = [Group::Main, Group::Storage, Group::Cooling, Group::Board, Group::Case];

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Main => tr!("Hovedkomponenter"),
            Group::Storage => tr!("Lagring"),
            Group::Cooling => tr!("Kjøling"),
            Group::Board => tr!("På hovedkortet"),
            Group::Case => tr!("Kabinett og kabler"),
        }
    }
}

impl Comp {
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(i: usize) -> Option<Comp> {
        COMPS.get(i).copied()
    }

    /// Den faste ID-en (skjermbilder og tester).
    pub fn id(self) -> &'static str {
        match self {
            Comp::Cpu => "cpu",
            Comp::Gpu => "gpu",
            Comp::Ram => "ram",
            Comp::Board => "board",
            Comp::Psu => "psu",
            Comp::Nvme => "nvme",
            Comp::Ssd => "ssd",
            Comp::Hdd => "hdd",
            Comp::Pump => "pump",
            Comp::Hoses => "hoses",
            Comp::Radiator => "radiator",
            Comp::Push => "push",
            Comp::Pull => "pull",
            Comp::AirCooler => "air",
            Comp::Fans => "fans",
            Comp::Socket => "socket",
            Comp::Vrm => "vrm",
            Comp::Power => "power",
            Comp::Chipset => "chipset",
            Comp::DimmSlots => "dimm",
            Comp::Pcie => "pcie",
            Comp::M2 => "m2",
            Comp::Sata => "sata",
            Comp::Atx24 => "atx24",
            Comp::Eps => "eps",
            Comp::Battery => "battery",
            Comp::Audio => "audio",
            Comp::Bios => "bios",
            Comp::Headers => "headers",
            Comp::Io => "io",
            Comp::Cables => "cables",
            Comp::Case => "case",
            Comp::Glass => "glass",
            Comp::Front => "front",
            Comp::Top => "top",
            Comp::Shroud => "shroud",
        }
    }

    pub fn from_id(id: &str) -> Option<Comp> {
        COMPS.into_iter().find(|c| c.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Comp::Cpu => tr!("Prosessor"),
            Comp::Gpu => tr!("Skjermkort"),
            Comp::Ram => tr!("Minne (RAM)"),
            Comp::Board => tr!("Hovedkort"),
            Comp::Psu => tr!("Strømforsyning"),
            Comp::Nvme => tr!("NVMe-disk"),
            Comp::Ssd => tr!("2,5\" SSD"),
            Comp::Hdd => tr!("3,5\" harddisk"),
            Comp::Pump => tr!("Pumpeblokk"),
            Comp::Hoses => tr!("Kjøleslanger"),
            Comp::Radiator => tr!("Radiator"),
            Comp::Push => tr!("Push-vifter"),
            Comp::Pull => tr!("Pull-vifter"),
            Comp::AirCooler => tr!("Luftkjøler"),
            Comp::Fans => tr!("Kabinettvifter"),
            Comp::Socket => tr!("CPU-sokkel"),
            Comp::Vrm => tr!("VRM-kjølere"),
            Comp::Power => tr!("Spoler og kondensatorer"),
            Comp::Chipset => tr!("Brikkesett"),
            Comp::DimmSlots => tr!("DIMM-spor"),
            Comp::Pcie => tr!("PCIe-spor"),
            Comp::M2 => tr!("M.2-spor"),
            Comp::Sata => tr!("SATA-porter"),
            Comp::Atx24 => tr!("24-pins ATX-kontakt"),
            Comp::Eps => tr!("8-pins EPS-kontakt"),
            Comp::Battery => tr!("CMOS-batteri"),
            Comp::Audio => tr!("Lydkrets"),
            Comp::Bios => tr!("BIOS-brikke"),
            Comp::Headers => tr!("Kontakter for vifter og USB"),
            Comp::Io => tr!("Bakpanel (I/O)"),
            Comp::Cables => tr!("Strømkabler"),
            Comp::Case => tr!("Kabinett"),
            Comp::Glass => tr!("Sideglass"),
            Comp::Front => tr!("Frontpanel"),
            Comp::Top => tr!("Toppfilter"),
            Comp::Shroud => tr!("PSU-deksel"),
        }
    }

    pub fn group(self) -> Group {
        match self {
            Comp::Cpu | Comp::Gpu | Comp::Ram | Comp::Board | Comp::Psu => Group::Main,
            Comp::Nvme | Comp::Ssd | Comp::Hdd => Group::Storage,
            Comp::Pump | Comp::Hoses | Comp::Radiator | Comp::Push | Comp::Pull | Comp::AirCooler | Comp::Fans => Group::Cooling,
            Comp::Cables | Comp::Case | Comp::Glass | Comp::Front | Comp::Top | Comp::Shroud => Group::Case,
            _ => Group::Board,
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Comp::Cpu | Comp::Socket => "cpu",
            Comp::Gpu | Comp::Pcie => "gpu",
            Comp::Ram | Comp::DimmSlots => "memory-stick",
            Comp::Psu | Comp::Power | Comp::Vrm | Comp::Atx24 | Comp::Eps | Comp::Cables | Comp::Battery => "zap",
            Comp::Nvme | Comp::Ssd | Comp::Hdd | Comp::M2 | Comp::Sata => "hard-drive",
            Comp::Pump | Comp::Hoses | Comp::Radiator => "droplet",
            Comp::Push | Comp::Pull | Comp::AirCooler | Comp::Fans => "fan",
            Comp::Case | Comp::Glass | Comp::Front | Comp::Top | Comp::Shroud => "pc-case",
            _ => "circuit-board",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            Comp::Cpu => tr!("Regner ut instruksjonene i alle programmer. Varmesprederen av forniklet kobber fører varmen fra brikken til kjøleren. I eksplodert visning løftes kjøleren så den synes."),
            Comp::Gpu => tr!("Står i det øverste PCIe x16-sporet og har egen grafikkprosessor, eget minne og egne vifter. Viftene i modellen følger den målte viftefarten."),
            Comp::Ram => tr!("Arbeidsminnet til prosessoren. To eller fire like brikker går i dobbel kanal, som gir dobbelt så bred databuss som én brikke."),
            Comp::Board => tr!("Kobler alt sammen. Kobberbanene mellom prosessoren, minnet og det øverste PCIe-sporet er korte og like lange, så signalene kommer fram samtidig."),
            Comp::Psu => tr!("Gjør vekselstrømmen fra veggen om til 12, 5 og 3,3 V. Den har ingen sensor appen kan lese, så navn og effekt settes av deg og belastningen er beregnet i Wattmåler."),
            Comp::Nvme => tr!("Lagring rett på PCIe-bussen, uten kabler. Kontrolleren blir varm under lange overføringer, derfor ligger det en kjøleplate over."),
            Comp::Ssd => tr!("Lagring på SATA-bussen uten bevegelige deler. Begrenset av SATA til omtrent 550 MB/s."),
            Comp::Hdd => tr!("Magnetplater som snurrer, med stor plass og lang aksesstid. Monteres i skuffer nederst i kabinettet."),
            Comp::Pump => tr!("Presser kjølevæsken gjennom en kobberplate på prosessoren og ut i radiatoren. Skjermen i modellen viser den målte prosessortemperaturen."),
            Comp::Hoses => tr!("Den ene slangen fører varm væske til radiatoren, den andre avkjølt væske tilbake til pumpen."),
            Comp::Radiator => tr!("Væsken går gjennom flate rør mellom tynne lameller, og luften som trekkes gjennom tar med seg varmen."),
            Comp::Push => tr!("Står på innsugsiden og presser luften gjennom lamellene i radiatoren."),
            Comp::Pull => tr!("Står på utblåssiden og trekker luften ut. Med vifter på begge sider holdes luftstrømmen oppe ved lavere turtall."),
            Comp::AirCooler => tr!("Varmerørene flytter varmen fra foten og opp i lamellene, og viften blåser den mot bakviften."),
            Comp::Fans => tr!("Trekker kald luft inn foran og varm luft ut bak. Farten i modellen er bare en illustrasjon."),
            Comp::Socket => tr!("Holder prosessoren på plass med en låseramme og har én kontakt for hver leder ned i kortet."),
            Comp::Vrm => tr!("Aluminium over transistorene som lager prosessorspenningen. De blir varmest når prosessoren er fullt belastet."),
            Comp::Power => tr!("Hver strømfase har en spole og transistorer. Kondensatorene jevner ut spenningen til prosessoren, som er på rundt én volt."),
            Comp::Chipset => tr!("Knutepunktet for SATA, USB, nettverk, lyd og de nederste PCIe-sporene. Koblet til prosessoren med en egen buss."),
            Comp::DimmSlots => tr!("Sporene for minnet. To og to deler kanal, så to brikker står vanligvis i spor to og fire fra prosessoren."),
            Comp::Pcie => tr!("Det øverste x16-sporet går rett til prosessoren og er forsterket med stål for tunge skjermkort. De andre går som regel gjennom brikkesettet."),
            Comp::M2 => tr!("Plass til NVMe-disker rett på kortet. Kjøleplaten skrus over disken."),
            Comp::Sata => tr!("Kontakter for 2,5\" SSD-er og 3,5\" harddisker."),
            Comp::Atx24 => tr!("Hovedstrømmen til kortet fra strømforsyningen: 12, 5 og 3,3 V."),
            Comp::Eps => tr!("Egen 12 V-forsyning til prosessorens strømfaser."),
            Comp::Battery => tr!("En CR2032-knappcelle på 3 V som holder klokken og BIOS-innstillingene når strømmen er av. Varer vanligvis i flere år."),
            Comp::Audio => tr!("Lydbrikken og kondensatorene ligger i et eget område, skilt fra resten av kortet så støy ikke høres i utgangen."),
            Comp::Bios => tr!("Flash-brikken med fastvaren som starter maskinen før operativsystemet tar over."),
            Comp::Headers => tr!("Pinnerader for kabinettvifter, USB foran og knappene på fronten."),
            Comp::Io => tr!("Portene bak: USB, nettverk, skjerm og lyd, under et deksel."),
            Comp::Cables => tr!("Modulære kabler fra strømforsyningen: 24-pins til hovedkortet, 8-pins til prosessoren og egne kabler til skjermkortet. De går bak hovedkortet."),
            Comp::Case => tr!("Rammen alt er skrudd fast i, med åpninger for luft foran, over og bak."),
            Comp::Glass => tr!("Herdet glass som skrus av når du skal inn i maskinen."),
            Comp::Front => tr!("Perforert stål som slipper inn luft til viftene foran."),
            Comp::Top => tr!("Finmasket støvfilter som løftes av og skylles."),
            Comp::Shroud => tr!("Skiller strømforsyningen, harddiskene og kablene fra resten av luftstrømmen."),
        }
    }

    /// Fagsiden: side-ID og teksten på knappen.
    pub fn page(self) -> (&'static str, &'static str) {
        match self {
            Comp::Cpu | Comp::Socket | Comp::Pump | Comp::Hoses | Comp::Radiator | Comp::Push | Comp::Pull | Comp::AirCooler => ("prosessor", tr!("Åpne Prosessor")),
            Comp::Gpu | Comp::Pcie => ("grafikkort", tr!("Åpne Grafikkort")),
            Comp::Nvme | Comp::Ssd | Comp::Hdd | Comp::M2 | Comp::Sata => ("disker", tr!("Åpne Disker")),
            Comp::Psu | Comp::Cables | Comp::Atx24 | Comp::Eps | Comp::Vrm | Comp::Power => ("wattmaler", tr!("Åpne Wattmåler")),
            Comp::Fans => ("sensorer", tr!("Åpne Sensorer")),
            _ => ("system", tr!("Åpne System")),
        }
    }

    /// Hører til «Bare hovedkort».
    pub fn on_board(self) -> bool {
        self.group() == Group::Board || matches!(self, Comp::Board | Comp::Cpu | Comp::Ram | Comp::Nvme)
    }
}

/// Ligger `c` foran delen `f` når den ses i nærbilde?
pub fn covers(c: Comp, f: Comp) -> bool {
    use Comp as C;
    if c == f {
        return false;
    }
    let cooling = matches!(c, C::Pump | C::Hoses | C::AirCooler | C::Gpu | C::Cables);
    match (f, c) {
        (C::Case | C::Shroud, C::Glass) => false,
        (_, C::Glass) => true,
        (C::Cpu | C::Board | C::Ram | C::Nvme, _) if cooling => true,
        (f, _) if cooling && f.group() == Group::Board => true,
        (C::Socket, C::Cpu | C::Ram) | (C::Vrm | C::Power, C::Cpu | C::Ram) | (C::DimmSlots, C::Ram) | (C::Cpu, C::Ram) | (C::Nvme, C::M2) => true,
        (C::Gpu | C::Pump | C::AirCooler, C::Cables) => true,
        (C::Psu, C::Fans | C::Shroud | C::Gpu) | (C::Cables, C::Shroud) => true,
        (C::Ssd | C::Hdd, C::Shroud | C::Gpu | C::Cables) => true,
        (C::Radiator | C::Push | C::Pull, C::Top | C::Front) | (C::Fans, C::Front) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delene_har_unike_id_er_og_gyldige_sider() {
        for (i, c) in COMPS.into_iter().enumerate() {
            assert_eq!(c.index(), i, "{c:?} står på sin plass");
            assert_eq!(Comp::from_index(i), Some(c));
            assert_eq!(Comp::from_id(c.id()), Some(c));
            assert_eq!(COMPS.iter().filter(|o| o.id() == c.id() || o.name() == c.name()).count(), 1, "{c:?}");
            assert!(rigg_core::settings::PAGES.iter().any(|p| p.0 == c.page().0), "{c:?}");
            assert!(!c.desc().is_empty());
        }
        assert!(COMPS.len() < 255, "nummeret får plass i én fargekanal");
        assert_eq!(Comp::from_index(COMPS.len()), None);
        for f in COMPS {
            assert!(!covers(f, f), "{f:?} skjuler ikke seg selv");
        }
        assert!(covers(Comp::Pump, Comp::Cpu) && covers(Comp::Shroud, Comp::Psu) && !covers(Comp::Board, Comp::Cpu));
    }
}
