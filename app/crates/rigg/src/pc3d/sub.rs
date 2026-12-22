//! Smådelene inni komponentene: navn, forklaring og hvilken del de hører til.
//! En komponent kan åpnes ([`Comp::inside`]); da er det smådelene som kan
//! velges. Forklaringene er allmenn kunnskap om delen, ikke noe som er lest
//! av maskinen.

use super::parts::Comp;
use rigg_core::tr;

macro_rules! subs {
    ($($v:ident, $id:literal, $icon:literal, $name:expr, $desc:expr;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Sub { $($v),* }

        #[cfg(test)]
        pub const SUBS: &[Sub] = &[$(Sub::$v),*];

        impl Sub {
            /// Den faste ID-en (skjermbilder og tester).
            pub fn id(self) -> &'static str {
                match self { $(Sub::$v => $id),* }
            }
            pub fn icon(self) -> &'static str {
                match self { $(Sub::$v => $icon),* }
            }
            pub fn name(self) -> &'static str {
                match self { $(Sub::$v => $name),* }
            }
            pub fn desc(self) -> &'static str {
                match self { $(Sub::$v => $desc),* }
            }
        }
    };
}

subs! {
    // ---- Strømforsyningen ----
    PsuBulk, "psu-bulk", "zap", tr!("Primære bulk-kondensatorer"), tr!("To store elektrolyttkondensatorer for 400\u{202f}V. De glatter den likerettede nettspenningen og holder maskinen i gang noen millisekunder når spenningen faller bort (hold-up-tid).");
    PsuTrafo, "psu-trafo", "zap", tr!("Hovedtransformator"), tr!("Fører energien over som et magnetfelt. Det gir galvanisk skille mellom nettspenningen og 12\u{202f}V-siden. Fordi svitsjefrekvensen er høy, rundt 100\u{202f}kHz, kan den være så liten.");
    PsuStandby, "psu-standby", "zap", tr!("Standby-transformator"), tr!("Lager 5\u{202f}V standby også når PC-en er av, så strømknappen, USB-lading og vekking over nettverk virker.");
    PsuPfc, "psu-pfc", "zap", tr!("APFC-spole"), tr!("Lagrer energi mellom hver svitsjing, så strømmen følger formen på nettspenningen. Det gir en effektfaktor nær 1 og løfter spenningen til rundt 380\u{202f}V likestrøm.");
    PsuPrimSink, "psu-sink1", "zap", tr!("Primær kjøleribbe"), tr!("Kjøler likeretterbroen, APFC-transistoren og svitsjetransistorene på nettsiden.");
    PsuSecSink, "psu-sink2", "zap", tr!("Sekundær kjøleribbe"), tr!("Kjøler transistorene som likeretter 12\u{202f}V etter transformatoren. Transistorer taper mindre enn dioder, og det gir høyere virkningsgrad.");
    PsuEmi, "psu-emi", "zap", tr!("EMI-filter"), tr!("X- og Y-kondensatorer og spoler med to viklinger stopper høyfrekvent støy begge veier: fra PC-en ut på nettet og fra nettet inn.");
    PsuInlet, "psu-inlet", "zap", tr!("Nettinntak og jord"), tr!("Her kommer nettspenningen inn. Den grønne og gule jordledningen er skrudd rett i kassen, så en feil løser ut sikringen i stedet for å gjøre kassen farlig å ta på.");
    PsuDcDc, "psu-dcdc", "zap", tr!("DC-DC-datterkort"), tr!("Lager 3,3\u{202f}V og 5\u{202f}V fra 12\u{202f}V-skinnen. Da kan nesten hele effekten tas ut på 12\u{202f}V, der prosessoren og skjermkortet henter sin.");
    PsuCoils, "psu-coils", "zap", tr!("Utgangsspoler"), tr!("Kobberviklede ringer som glatter strømmen fra DC-DC-omformerne før den går ut på 3,3\u{202f}V og 5\u{202f}V.");
    PsuCaps, "psu-caps", "zap", tr!("Sekundære filterkondensatorer"), tr!("Demper rippelen på 12, 5 og 3,3\u{202f}V. Polymertypen tåler varme og raske pulser best, elektrolytten lagrer mest.");
    PsuPwm, "psu-pwm", "circuit-board", tr!("Styrebrikker"), tr!("Styrer APFC og svitsjing, og slår av ved overlast, overspenning, kortslutning eller for høy temperatur.");
    PsuModular, "psu-modular", "zap", tr!("Modulært utgangskort"), tr!("Fordeler 12, 5 og 3,3\u{202f}V til kontaktene for de avtagbare kablene. Kabler fra en annen modell kan ha andre pinner og må aldri brukes her.");
    PsuWires, "psu-wires", "zap", tr!("Interne ledninger"), tr!("Gul er 12\u{202f}V, rød 5\u{202f}V, oransje 3,3\u{202f}V og svart jord. Lilla er 5\u{202f}V standby.");
    PsuFan, "psu-fan", "fan", tr!("120\u{202f}mm-vifte"), tr!("Trekker luft ned over kjøleribbene og presser den ut gjennom nettet bak. Mange modeller lar den stå stille ved lav last.");
    PsuCover, "psu-cover", "zap", tr!("Toppdeksel"), tr!("Dekselet med gitteret over viften. Åpne aldri en ekte strømforsyning: kondensatorene kan holde livsfarlig spenning lenge etter at støpselet er trukket ut.");
    PsuPcb, "psu-pcb", "circuit-board", tr!("Hovedkretskort"), tr!("Nettsiden og lavspenningssiden er skilt av et felt uten kobber. Bare transformatorene og de optiske koblerne krysser det.");
    PsuCase, "psu-case", "zap", tr!("Stålkasse"), tr!("Kassen er jordet. Den skjermer mot elektrisk støy og holder nettspenningen utilgjengelig.");

    // ---- Hovedkortet ----
    VrmCaps, "vrm-caps", "zap", tr!("VRM-kondensatorer"), tr!("Polymerkondensatorer som glatter spenningspulsene fra effekttrinnene og leverer lynrask toppstrøm når lasten på prosessoren spretter opp.");
    VrmChokes, "vrm-chokes", "zap", tr!("VRM-spoler"), tr!("Ferrittspoler som lagrer energi i magnetfeltet og jevner ut strømmen til kjernene. Det er vanligvis én spole for hver strømfase.");
    VrmFets, "vrm-fets", "zap", tr!("MOSFET-effekttrinn"), tr!("Slår 12\u{202f}V av og på flere hundre tusen ganger i sekundet. Hvor stor del av tiden de er på, bestemmer kjernespenningen, vanligvis mellom 1,0 og 1,4\u{202f}V.");
    VrmPwm, "vrm-pwm", "circuit-board", tr!("VRM-kontroller"), tr!("En PWM-krets som fordeler lasten på strømfasene og regulerer spenningen etter det prosessoren ber om.");
    VrmSink, "vrm-sink", "zap", Comp::Vrm.name(), Comp::Vrm.desc();
    BrdSocket, "socket", "cpu", Comp::Socket.name(), Comp::Socket.desc();
    BrdCpu, "brd-cpu", "cpu", Comp::Cpu.name(), Comp::Cpu.desc();
    BrdRam, "brd-ram", "memory-stick", Comp::Ram.name(), Comp::Ram.desc();
    BrdDimm, "dimm", "memory-stick", Comp::DimmSlots.name(), Comp::DimmSlots.desc();
    BrdX16, "x16", "gpu", tr!("Forsterket PCIe x16-spor"), tr!("Seksten baner rett til prosessoren. Stålmantelen er loddet fast i kortet og tar vekten av tunge skjermkort.");
    BrdPcie, "pcie", "gpu", tr!("Andre PCIe-spor"), tr!("Plass til utvidelseskort som nettverk, lyd og lagring. De går som regel gjennom brikkesettet og har færre baner.");
    M2Shield, "m2-shield", "hard-drive", tr!("M.2-kjøleskjold"), tr!("Aluminium med en varmeledende pute mot NVMe-disken. Skjoldet hindrer at disken må senke farten under lange overføringer.");
    BrdM2, "m2", "hard-drive", Comp::M2.name(), Comp::M2.desc();
    BrdNvme, "brd-nvme", "hard-drive", Comp::Nvme.name(), Comp::Nvme.desc();
    PchSink, "pch-sink", "circuit-board", tr!("Brikkesettkjøler"), tr!("En passiv kjøler med karbonmønster. Brikkesettet avgir bare noen få watt, så det trenger sjelden egen vifte.");
    PchDie, "pch-die", "circuit-board", tr!("Brikkesett-silisium"), tr!("Selve brikken under kjøleren. Den samler SATA, USB og de nederste PCIe-sporene på én buss til prosessoren.");
    BrdBattery, "battery", "zap", Comp::Battery.name(), Comp::Battery.desc();
    BrdBios, "bios", "circuit-board", tr!("BIOS/UEFI-flashbrikke"), Comp::Bios.desc();
    SuperIo, "superio", "circuit-board", tr!("Super I/O-brikke"), tr!("Måler spenninger, temperaturer og viftefart, og styrer viftene. Mange av tallene på siden Sensorer kommer herfra.");
    BrdLan, "lan", "circuit-board", tr!("Nettverksbrikke"), tr!("Kontrolleren for nettverksporten bak. Den tar imot og sender pakkene og avlaster prosessoren for sjekksummer.");
    AudioChip, "audio-chip", "circuit-board", tr!("Lydbrikke"), tr!("Gjør digital lyd om til analog og omvendt. Metallskjermen holder elektrisk støy fra resten av kortet ute.");
    AudioCaps, "audio-caps", "circuit-board", tr!("Lydkondensatorer"), tr!("Gullfargede kondensatorer laget for lyd. De stopper likestrøm og gir hodetelefonutgangen rolig strøm.");
    DebugLed, "debug-led", "circuit-board", tr!("Feilsøkingslys (EZ Debug)"), tr!("Fire lysdioder merket CPU, DRAM, VGA og BOOT. Den som blir stående og lyse, viser hvor oppstarten stoppet.");
    BrdAtx24, "atx24", "zap", Comp::Atx24.name(), Comp::Atx24.desc();
    BrdEps, "eps", "zap", Comp::Eps.name(), Comp::Eps.desc();
    BrdSata, "sata", "hard-drive", Comp::Sata.name(), Comp::Sata.desc();
    BrdHeaders, "headers", "circuit-board", Comp::Headers.name(), Comp::Headers.desc();
    BrdIo, "io", "circuit-board", Comp::Io.name(), Comp::Io.desc();
    BrdPcb, "brd-pcb", "circuit-board", tr!("Kretskort (PCB)"), tr!("Glassfiber med flere lag kobber. De ytterste lagene bærer signaler, de innerste jord og strøm.");

    // ---- Prosessoren ----
    CpuIhs, "cpu-ihs", "cpu", tr!("Varmespreder (IHS)"), tr!("Forniklet kobber som fordeler varmen fra de små brikkene over en større flate og beskytter silisiumet mot trykket fra kjøleren.");
    CpuTim, "cpu-tim", "cpu", tr!("Varmeledende lag"), tr!("Loddemetall eller varmepasta mellom silisiumet og varmesprederen. Det fyller luftspalter som ellers ville isolert.");
    CpuCcd, "cpu-ccd", "cpu", tr!("Kjernebrikke (CCD)"), tr!("Her sitter kjernene og L3-cachen, samlet i grupper som kalles CCX. Kjerner i samme gruppe deler cache og når hverandre raskest.");
    CpuIod, "cpu-iod", "cpu", tr!("I/O-brikke"), tr!("Minnekontrolleren, PCIe og forbindelsen til brikkesettet. Den lages i en eldre og rimeligere prosess enn kjernene, fordi den har mindre å vinne på små transistorer.");
    CpuDie, "cpu-die", "cpu", tr!("Silisiumbrikke"), tr!("Kjernene og L3-cachen, med milliarder av transistorer. På mange prosessorer ligger også minnekontrolleren og PCIe på den samme brikken.");
    CpuCache, "cpu-cache", "cpu", tr!("3D V-Cache"), tr!("Ekstra L3-cache stablet på kjernebrikken. Data som får plass her, slipper turen ut til minnet.");
    CpuMlcc, "cpu-mlcc", "cpu", tr!("Avkoblingskondensatorer (MLCC)"), tr!("Små keramiske kondensatorer tett på silisiumet. De holder spenningen stabil de nanosekundene det tar før hovedkortet rekker å svare.");
    CpuSubstrate, "cpu-substrate", "cpu", tr!("Underlag (substrat)"), tr!("Et lite kretskort i mange lag som sprer de tette kontaktene på silisiumet ut til kontaktene i sokkelen.");

    // ---- Minnebrikken ----
    RamSink, "ram-sink", "memory-stick", tr!("Kjølespreder"), tr!("Aluminium limt til brikkene med varmepute. DRAM blir ikke svært varmt, men minne som går over standardfarten har nytte av den.");
    RamDram, "ram-dram", "memory-stick", tr!("DRAM-brikker"), tr!("Hver bit ligger som ladning i en ørliten kondensator. Ladningen lekker, så alle radene leses og skrives på nytt mange ganger i sekundet.");
    RamSpd, "ram-spd", "memory-stick", tr!("SPD-brikke"), tr!("Et lite minne med produsent, størrelse, hastigheter og XMP- eller EXPO-profiler. Hovedkortet leser det før minnet tas i bruk.");
    RamSmd, "ram-smd", "memory-stick", tr!("Småkondensatorer og motstander"), tr!("Kondensatorene jevner ut strømmen til hver brikke. Motstandene demper refleksjoner på de raske datalinjene.");
    RamPins, "ram-pins", "memory-stick", tr!("Kontaktrekke"), tr!("Gullbelagte kontakter mot minnesporet. Hakket sitter forskjellig i DDR4 og DDR5, så feil type ikke kan settes i.");
    RamPcb, "ram-pcb", "memory-stick", tr!("Kretskortet i minnebrikken"), tr!("Lederne fra kontaktene til hver DRAM-brikke er tilpasset i lengde, så alle bitene kommer fram samtidig.");
    RamLight, "ram-light", "memory-stick", tr!("Lyslist"), tr!("En matt diffusor over en rad med lysdioder.");

    // ---- Skjermkortet ----
    GpuDie, "gpu-die", "gpu", tr!("GPU-silisiumbrikke"), tr!("Grafikkprosessoren har tusenvis av små regneenheter som jobber med hver sin piksel eller verdi samtidig. Det er her det meste av varmen oppstår.");
    GpuMem, "gpu-mem", "gpu", tr!("GDDR-minnebrikker"), tr!("Videominnet står tett rundt GPU-en fordi hver ledning går i svært høy fart. Teksturer, bilder og modeller ligger her.");
    GpuFets, "gpu-fets", "gpu", tr!("GPU-effekttrinn"), tr!("Transistorene som gjør 12\u{202f}V om til rundt én volt til GPU-en. Ved full last går det flere hundre ampere gjennom dem.");
    GpuCoils, "gpu-coils", "gpu", tr!("GPU-spoler"), tr!("Jevner ut strømmen fra effekttrinnene. Den summelyden noen kort lager ved høy bildefrekvens, kommer fra vibrasjoner her.");
    GpuCaps, "gpu-caps", "gpu", tr!("GPU-kondensatorer"), tr!("Tar toppene når lasten endrer seg på mikrosekunder, så spenningen til GPU-en ikke dupper.");
    GpuPower, "gpu-power", "zap", tr!("Strømkontakter"), tr!("PCIe-sporet gir høyst 75\u{202f}W. Resten kommer rett fra strømforsyningen gjennom disse kontaktene.");
    GpuEdge, "gpu-edge", "gpu", tr!("PCIe-kontakt"), tr!("Seksten baner mot hovedkortet. Den korte delen foran hakket fører strøm, den lange fører data.");
    GpuPorts, "gpu-ports", "gpu", tr!("Skjermutganger"), tr!("DisplayPort og HDMI, festet i braketten som skrus i kabinettet.");
    GpuPcb, "gpu-pcb", "gpu", tr!("Kretskortet i skjermkortet"), tr!("Mange kobberlag som bærer både stor strøm til GPU-en og raske signaler til minnet.");
    GpuShroud, "gpu-shroud", "gpu", tr!("Viftedeksel"), tr!("Styrer luften ned i kjøleribben, så den ikke slipper ut på sidene.");
    GpuFans, "gpu-fans", "fan", tr!("Skjermkortvifter"), tr!("Presser luft gjennom kjøleribben. I modellen snurrer de etter den målte viftefarten.");
    GpuBack, "gpu-back", "gpu", tr!("Bakplate"), tr!("Stiver av kortet og beskytter loddepunktene på baksiden. På noen kort kjøler den også minnet.");
    Fins, "fins", "fan", tr!("Kjøleribbe"), tr!("Tynne aluminiumslameller med stor samlet overflate. Luften som går mellom dem, tar med seg varmen.");
    Pipes, "pipes", "droplet", tr!("Varmerør og kobberplate"), tr!("Rørene er lukkede og inneholder litt væske. Den fordamper over brikken, kondenserer ute i lamellene og trekkes tilbake langs rørveggen.");

    // ---- Pumpe, radiator og luftkjøler ----
    PumpTop, "pump-top", "droplet", tr!("Topplokk med skjerm"), tr!("Skjermen i modellen viser den målte prosessortemperaturen når den finnes.");
    PumpMotor, "pump-motor", "droplet", tr!("Motorspoler"), tr!("Spolene lager et roterende magnetfelt som drar pumpehjulet rundt gjennom veggen. Da trengs ingen aksel som kan lekke.");
    PumpWheel, "pump-wheel", "droplet", tr!("Pumpehjul"), tr!("Slynger kjølevæsken utover og videre i kretsen. Hjulet er magnetisk og flyter i væsken, som også smører lageret.");
    PumpHouse, "pump-house", "droplet", tr!("Pumpehus"), tr!("Skiller kald og varm væske og leder den kalde rett ned på midten av kobberplaten.");
    PumpFins, "pump-fins", "droplet", tr!("Mikrofinner"), tr!("Spor på brøkdelen av en millimeter, skåret i kobberet. De gir væsken mange ganger større flate å hente varme fra.");
    PumpPlate, "pump-plate", "droplet", tr!("Kobberplate (coldplate)"), tr!("Ligger mot varmesprederen på prosessoren med kjølepasta imellom. Kobber leder varme nesten dobbelt så godt som aluminium.");
    PumpPorts, "pump-ports", "droplet", tr!("Slangetilkoblinger"), tr!("Én inn og én ut. Koblingene kan dreies, så slangene ikke står i spenn.");
    Mount, "mount", "droplet", tr!("Festebøyle"), tr!("Fire fjærskruer gir jevnt trykk mot prosessoren. For løst gir dårlig kontakt, for hardt kan bøye sokkelen.");
    RadFins, "rad-fins", "droplet", tr!("Kjølelameller"), tr!("Tynne, bølgete lameller mellom væskekanalene. Tette lameller kjøler best, men krever vifter med høyt trykk.");
    RadTubes, "rad-tubes", "droplet", tr!("Væskekanaler"), tr!("Flate rør der væsken renner i et tynt lag, så varmen har kort vei ut til lamellene.");
    RadTanks, "rad-tanks", "droplet", tr!("Endekamre"), tr!("Fordeler væsken på kanalene. I det ene kammeret snur den og går tilbake gjennom den andre halvdelen.");
    RadPorts, "rad-ports", "droplet", tr!("Slangestusser"), tr!("Varm væske inn fra pumpen og avkjølt væske ut igjen.");
    RadPush, "rad-push", "fan", Comp::Push.name(), Comp::Push.desc();
    RadPull, "rad-pull", "fan", Comp::Pull.name(), Comp::Pull.desc();
    AirFan, "air-fan", "fan", tr!("Tårnvifte"), tr!("Blåser gjennom lamellene mot bakviften. Hovedkortet styrer farten etter prosessortemperaturen.");
    AirBase, "air-base", "cpu", tr!("Kobberfot"), tr!("Ligger mot prosessoren og fører varmen inn i varmerørene.");

    // ---- Diskene ----
    HddLid, "hdd-lid", "hard-drive", tr!("Topplokk"), tr!("Holder støv ute. Hodet svever så lavt at ett støvkorn kan ødelegge platen, så lokket åpnes bare i renrom.");
    HddPlatters, "hdd-platters", "hard-drive", tr!("Magnetplater"), tr!("Blanke skiver av glass eller aluminium med et tynt magnetisk lag. Dataene ligger i spor som er smalere enn en bølgelengde lys.");
    HddSpindle, "hdd-spindle", "hard-drive", tr!("Spindelmotor"), tr!("Holder platene i jevn fart, vanligvis 5400 eller 7200 omdreininger i minuttet. Å få dem i gang krever mest strøm.");
    HddArm, "hdd-arm", "hard-drive", tr!("Lesearm (aktuator)"), tr!("Svinger hodene ut til riktig spor på noen millisekunder. Den bevegelsen er grunnen til at harddisker er trege på små filer.");
    HddHead, "hdd-head", "hard-drive", tr!("Lese- og skrivehode"), tr!("Svever noen få nanometer over platen på luften den drar med seg. Når disken stopper, parkeres hodet på en rampe.");
    HddCoil, "hdd-coil", "hard-drive", tr!("Svingspole og magneter"), tr!("Strøm gjennom spolen mellom to sterke magneter flytter armen, etter samme prinsipp som i en høyttaler.");
    HddPcb, "hdd-pcb", "hard-drive", tr!("Styrekort"), tr!("Kretskortet på undersiden. Det inneholder kalibreringsdata for akkurat denne disken og kan sjelden byttes uten videre.");
    HddCtrl, "hdd-ctrl", "hard-drive", tr!("Diskkontroller"), tr!("Styrer motor og arm, retter lesefeil og oversetter mellom SATA og signalet fra hodene.");
    HddBody, "hdd-body", "hard-drive", tr!("Støpt ramme"), tr!("Stiv aluminium som holder motor og arm i nøyaktig posisjon og leder varmen ut.");
    CacheDram, "drive-dram", "memory-stick", tr!("DRAM-cache"), tr!("Raskt mellomlager for data og for tabellen over hvor alt ligger. Enkelte rimelige disker mangler den og bruker litt av PC-ens minne i stedet.");
    DriveConn, "drive-conn", "hard-drive", tr!("SATA-kontakt"), tr!("Den korte delen fører data, den lange fører strøm.");
    SsdCover, "ssd-cover", "hard-drive", tr!("Deksel"), tr!("Tynt aluminium eller plast. Kretskortet inni fyller ofte bare en del av kassen.");
    SsdBase, "ssd-base", "hard-drive", tr!("Bunnramme"), tr!("Holder kretskortet og gir disken 2,5\"-målene med skruehull.");
    Nand, "nand", "hard-drive", tr!("NAND-flashbrikker"), tr!("Her ligger dataene, som ladning fanget i celler stablet i mange lag. Cellene slites litt hver gang de skrives.");
    FlashCtrl, "flash-ctrl", "cpu", tr!("SSD-kontroller"), tr!("En liten prosessor som fordeler skrivingen jevnt på cellene, retter feil og flytter data. På NVMe-disker er det den som blir varmest.");
    FlashCaps, "flash-caps", "zap", tr!("Kondensatorer og strømkrets"), tr!("Lager spenningene brikkene trenger og jevner ut toppene. På noen disker holder de strøm lenge nok til å fullføre skrivingen ved strømbrudd.");
    FlashPcb, "flash-pcb", "circuit-board", tr!("Kretskortet i disken"), tr!("Kobler kontrolleren til flashbrikkene over flere kanaler. Flere kanaler gir høyere fart.");
    M2Edge, "m2-edge", "hard-drive", tr!("M.2-kontakt"), tr!("Gullbelagte kontakter med fire PCIe-baner rett inn i M.2-sporet.");
}

/// Det som kan pekes på: en del av maskinen (med nummer for disker og
/// minnebrikker), eller en smådel inni den delen som er åpnet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub comp: Comp,
    pub unit: u8,
    pub sub: Option<Sub>,
}

impl From<Comp> for Target {
    fn from(comp: Comp) -> Target {
        Target::new(comp, 0)
    }
}

impl Target {
    pub const fn new(comp: Comp, unit: u8) -> Target {
        Target { comp, unit, sub: None }
    }
    pub fn with(self, sub: Sub) -> Target {
        Target { sub: Some(sub), ..self }
    }
    /// Komponenten smådelen sitter i.
    pub fn outer(self) -> Target {
        Target { sub: None, ..self }
    }
    pub fn icon(self) -> &'static str {
        self.sub.map_or(self.comp.icon(), Sub::icon)
    }
    pub fn desc(self) -> &'static str {
        self.sub.map_or(self.comp.desc(), Sub::desc)
    }

    /// Komponenten som åpnes herfra, og smådelen som da er valgt. Det som sitter
    /// på hovedkortet, åpner hovedkortet; viftene åpner radiatoren.
    pub fn inside(self) -> Option<Target> {
        if let Some(s) = self.sub {
            return match s {
                Sub::BrdCpu => Some(Comp::Cpu.into()),
                Sub::BrdRam => Some(Comp::Ram.into()),
                Sub::BrdNvme => Some(Comp::Nvme.into()),
                _ => None,
            };
        }
        let on_board = |s: Sub| Some(Target::from(Comp::Board).with(s));
        match self.comp {
            Comp::Psu | Comp::Board | Comp::Cpu | Comp::Ram | Comp::Gpu | Comp::Nvme | Comp::Ssd | Comp::Hdd | Comp::Pump | Comp::Radiator | Comp::AirCooler => Some(self),
            Comp::Push => Some(Target::from(Comp::Radiator).with(Sub::RadPush)),
            Comp::Pull => Some(Target::from(Comp::Radiator).with(Sub::RadPull)),
            Comp::Vrm => on_board(Sub::VrmSink),
            Comp::Power => on_board(Sub::VrmCaps),
            Comp::Chipset => on_board(Sub::PchDie),
            Comp::Socket => on_board(Sub::BrdSocket),
            Comp::DimmSlots => on_board(Sub::BrdDimm),
            Comp::Pcie => on_board(Sub::BrdX16),
            Comp::M2 => on_board(Sub::M2Shield),
            Comp::Audio => on_board(Sub::AudioChip),
            Comp::Bios => on_board(Sub::BrdBios),
            _ => None,
        }
    }

    /// Hører biten til det som er åpnet, og skal byttes ut med innsiden?
    pub fn replaces(self, comp: Comp, unit: u8) -> bool {
        match self.comp {
            Comp::Board => comp.on_board(),
            Comp::Radiator => matches!(comp, Comp::Radiator | Comp::Push | Comp::Pull),
            c => c == comp && self.unit == unit,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc3d::parts::COMPS;

    #[test]
    fn smaadelene_har_unike_id_er_og_forklaringer() {
        for (i, s) in SUBS.iter().enumerate() {
            assert!(!s.name().is_empty() && !s.desc().is_empty() && s.name() != s.desc(), "{s:?}");
            assert!(SUBS[..i].iter().all(|o| o.id() != s.id() && o.name() != s.name()), "{s:?}");
        }
        assert!(SUBS.len() > 80);
    }

    #[test]
    fn det_som_kan_aapnes_er_alltid_en_hel_komponent() {
        for c in COMPS {
            let Some(t) = Target::from(c).inside() else { continue };
            assert_eq!(t.outer().inside(), Some(t.outer()), "{c:?} åpner {t:?}");
        }
        assert_eq!(Target::from(Comp::Glass).inside(), None);
        assert_eq!(Target::new(Comp::Hdd, 2).inside(), Some(Target::new(Comp::Hdd, 2)), "akkurat den disken");
        let board = Target::from(Comp::Board);
        assert!(board.replaces(Comp::Battery, 0) && board.replaces(Comp::Ram, 3) && !board.replaces(Comp::Gpu, 0));
        assert!(Target::new(Comp::Hdd, 1).replaces(Comp::Hdd, 1) && !Target::new(Comp::Hdd, 1).replaces(Comp::Hdd, 0));
    }
}
