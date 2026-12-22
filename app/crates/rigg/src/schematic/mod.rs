//! Skjema: PC-en som et teknisk blokkskjema, med levende målinger eller
//! historikken fra tjenesten (siden `pages/skjema.rs`).
//!
//! ```text
//! model      maskinen (hva som finnes) og et øyeblikk (målte verdier)
//! topology   blokkene, bussene, plasseringen, utsnittet og treff med musa
//! thermal    fargeskalaen for målte temperaturer
//! replay     historikken fra get_history: øyeblikk, topper og avspilling
//! text       det som står i blokkene, på bussene og i detaljpanelet
//! canvas     tegneflata (panorer, zoom, hover og klikk)
//! timeline   tidslinja med graf, markører og avspillingshode
//! ```
//!
//! Alt unntatt `canvas` og `timeline` er rene funksjoner uten GTK, så de kan
//! testes for seg. Skjemaet viser aldri en verdi uten kilde: estimater har
//! «≈», og deler uten sensor er grå i det termiske laget.

pub mod canvas;
pub mod model;
pub mod replay;
pub mod text;
pub mod thermal;
pub mod timeline;
pub mod topology;
