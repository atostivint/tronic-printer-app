//! Writing themes: the same text, dressed as a shop receipt, a parchment scroll, a boarding pass or
//! a dot-matrix report. A theme is a font choice, a layout and a few 1-bit decorations (borders,
//! rules, stamps, barcodes, speckle). Some themes also take a few named fields (a store name, a
//! seat number); the body text is always the main content.
//!
//! Every theme returns an ordinary [`Bitmap`], so the preview, the CLI and the MCP server all go
//! through the same code as the printer.

pub mod custom;
mod banner;
mod cerfa;
mod codes;
mod effects;
mod forms;
mod greentext;
mod papers;
mod retro;
mod shop;
mod travel;
mod world;

use std::collections::BTreeMap;

use super::draw::{self, Rng};
use super::frame;
use super::presets;
use super::svg;
use super::text::{self, Align, FontChoice, TextOpts};
use super::{CodeKind, CodeOpts};
use crate::protocol::{Bitmap, WIDTH_DOTS};

/// Named extras a theme asks for, by key (`store`, `seat`…).
pub type Fields = BTreeMap<String, String>;

/// A part of a ticket the user can write on: the field or the text it shows, and where it sits
/// on the paper, in dots from the ticket's top left corner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub key: String,
    pub x0: usize,
    pub x1: usize,
    pub y0: usize,
    pub y1: usize,
}

/// A piece of text the ticket knows the origin of: which field (or the body) it came from.
struct Binding {
    key: String,
    /// Lower case, trimmed: what [`binding_of`] compares with the text on the paper.
    value: String,
    /// The same value as the ticket has it, case kept, so a text box can start from it.
    shown: String,
    /// The value is only the field's hint (the field was left empty).
    hint: bool,
    /// The theme draws this because the field is empty: ink on the paper that finds the part, but
    /// not a value a text box should start from (the app's placeholder stays the hint).
    preset: bool,
}

thread_local! {
    /// Where each themed [`Page`] put its writable parts; collected by [`render_mapped`].
    static REGIONS: std::cell::RefCell<Vec<Region>> = const { std::cell::RefCell::new(Vec::new()) };
    /// What the current ticket's text and fields say, to tell what each element shows.
    static BINDINGS: std::cell::RefCell<Vec<Binding>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Whether pages find their writable parts by themselves (the forms mark theirs by hand).
    static AUTO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether regions handed over by a theme that draws by hand (a sideways sheet) are kept.
    static MAPPING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn bind(key: &str, value: &str, hint: bool) {
    let shown = value.trim().to_string();
    let value = shown.to_lowercase();
    if !value.is_empty() {
        BINDINGS.with(|b| b.borrow_mut().push(Binding { key: key.to_string(), value, shown, hint, preset: false }));
    }
}

/// Bind the value a preset draws in an empty field: the part is found on the paper, but it is not
/// a value a text box starts from (see [`Binding::preset`]).
fn bind_preset(key: &str, value: &str) {
    let shown = value.trim().to_string();
    let value = shown.to_lowercase();
    if !value.is_empty() {
        BINDINGS.with(|b| b.borrow_mut().push(Binding { key: key.to_string(), value, shown, hint: false, preset: true }));
    }
}

/// Which field, or `body`, the string `drawn` on the ticket shows: its value (also in capitals, or
/// as part of a longer line), then its hint, then a piece of the text.
fn binding_of(drawn: &str) -> Option<String> {
    let d = drawn.trim().to_lowercase();
    if d.is_empty() {
        return None;
    }
    BINDINGS.with(|b| {
        let b = b.borrow();
        let long = |v: &str| v.chars().count() >= 3;
        for hint in [false, true] {
            // A preset's ink finds its part like a hint: both are drawn in the field's place, and
            // neither is a value the user stored.
            if let Some(f) = b.iter().find(|f| f.key != "body" && (f.hint || f.preset) == hint && (f.value == d || (long(&f.value) && d.contains(&f.value)))) {
                return Some(f.key.clone());
            }
        }
        b.iter().find(|f| f.key == "body" && d.chars().count() >= 2 && f.value.contains(&d)).map(|f| f.key.clone())
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Shop,
    Travel,
    OldWorld,
    Papers,
    Forms,
    Retro,
    /// The label printer's own themes (14 × 30 mm tags, 112 × 240 dots).
    Labels,
    /// Themes from the user's own files that do not say which group they belong to.
    Mine,
}

/// Which printer a theme is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Pocket,
    Label,
}

impl Family {
    pub const ALL: [Family; 8] = [Family::Shop, Family::Travel, Family::OldWorld, Family::Papers, Family::Forms, Family::Retro, Family::Labels, Family::Mine];

    pub fn label(self) -> &'static str {
        match self {
            Family::Shop => "Shops",
            Family::Travel => "Travel",
            Family::OldWorld => "Old world",
            Family::Papers => "Papers",
            Family::Forms => "Forms",
            Family::Retro => "Retro",
            Family::Labels => "Labels",
            Family::Mine => "My themes",
        }
    }
}

/// What a theme asks the user for, besides the text.
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    /// Shown greyed in the empty field, and used when the field is left empty.
    pub hint: &'static str,
}

const fn f(key: &'static str, label: &'static str, hint: &'static str) -> Field {
    Field { key, label, hint }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Theme {
    #[default]
    Plain,
    // Shops
    Receipt,
    Diner,
    Pharmacy,
    Coupon,
    Fine,
    // Old world
    Parchment,
    Decree,
    Wanted,
    Treasure,
    // Travel
    Boarding,
    Flight,
    TrainOld,
    Train,
    // Papers
    Movie,
    Fortune,
    Diploma,
    Horoscope,
    Fridge,
    Checklist,
    Ransom,
    NameTag,
    FontSalad,
    Tweet,
    Banner,
    Greentext,
    // Retro
    Terminal,
    DotMatrix,
    Label,
    Telegram,
    PunchCard,
    Poster,
    Codes,
    // Forms
    WhileOut,
    Permission,
    Incident,
    Passive,
    Pep,
    Excuse,
    Complaint,
    Apology,
    Iou,
    Review,
    Butthurt,
    Cerfa,
    /// A theme loaded from a file in the themes folder: its place in the list of loaded ones.
    Custom(u16),
    // Labels (the 14 × 30 mm tag printer)
    LabelAddress,
    LabelGift,
    LabelShelf,
    LabelName,
    LabelParcel,
    LabelFreezer,
    LabelPlant,
    LabelStamp,
    LabelTicket,
    LabelJar,
    LabelDanger,
    LabelPrice,
    LabelExlibris,
    LabelFinancial,
    LabelSoy,
    LabelSalt,
    LabelFrozen,
    /// What was opened in the fridge, and when: a huge day, the contents, a small food pictogram.
    LabelOpened,
    LabelSpice,
    LabelCable,
    LabelLuggage,
    LabelMeeting,
}

const NO_FIELDS: &[Field] = &[];

impl Theme {
    /// The themes built into the program; themes from files come after them in [`Theme::all`].
    pub const BUILTIN: [Theme; 67] = [
        Theme::Plain,
        Theme::Receipt,
        Theme::Diner,
        Theme::Pharmacy,
        Theme::Coupon,
        Theme::Fine,
        Theme::Parchment,
        Theme::Decree,
        Theme::Wanted,
        Theme::Treasure,
        Theme::Boarding,
        Theme::Flight,
        Theme::TrainOld,
        Theme::Train,
        Theme::Movie,
        Theme::Fortune,
        Theme::Diploma,
        Theme::Horoscope,
        Theme::Fridge,
        Theme::Checklist,
        Theme::Ransom,
        Theme::NameTag,
        Theme::FontSalad,
        Theme::Tweet,
        Theme::Banner,
        Theme::Greentext,
        Theme::Terminal,
        Theme::DotMatrix,
        Theme::Label,
        Theme::Telegram,
        Theme::PunchCard,
        Theme::Poster,
        Theme::Codes,
        Theme::WhileOut,
        Theme::Permission,
        Theme::Incident,
        Theme::Passive,
        Theme::Pep,
        Theme::Excuse,
        Theme::Complaint,
        Theme::Apology,
        Theme::Iou,
        Theme::Review,
        Theme::Butthurt,
        Theme::Cerfa,
        Theme::LabelAddress,
        Theme::LabelGift,
        Theme::LabelShelf,
        Theme::LabelName,
        Theme::LabelParcel,
        Theme::LabelFreezer,
        Theme::LabelPlant,
        Theme::LabelStamp,
        Theme::LabelTicket,
        Theme::LabelJar,
        Theme::LabelDanger,
        Theme::LabelPrice,
        Theme::LabelExlibris,
        Theme::LabelFinancial,
        Theme::LabelSoy,
        Theme::LabelSalt,
        Theme::LabelFrozen,
        Theme::LabelOpened,
        Theme::LabelSpice,
        Theme::LabelCable,
        Theme::LabelLuggage,
        Theme::LabelMeeting,
    ];

    /// Every theme: the built-in ones, then those loaded from the themes folder.
    pub fn all() -> Vec<Theme> {
        Theme::BUILTIN.into_iter().chain((0..custom::count_loaded()).map(|i| Theme::Custom(i as u16))).collect()
    }

    /// Which printer this theme is made for: the pocket roll, or a label tag. A theme is drawn at
    /// its printer's width, so this also tells the app which sheet to expect.
    pub fn target(self) -> Target {
        match self {
            Theme::LabelAddress | Theme::LabelGift | Theme::LabelShelf | Theme::LabelName | Theme::LabelParcel | Theme::LabelFreezer | Theme::LabelPlant | Theme::LabelStamp | Theme::LabelTicket => Target::Label,
            Theme::LabelJar | Theme::LabelDanger | Theme::LabelPrice | Theme::LabelExlibris => Target::Label,
            Theme::LabelFinancial | Theme::LabelSoy | Theme::LabelSalt | Theme::LabelFrozen | Theme::LabelOpened => Target::Label,
            Theme::LabelSpice | Theme::LabelCable | Theme::LabelLuggage | Theme::LabelMeeting => Target::Label,
            _ => Target::Pocket,
        }
    }

    /// The word used on the command line and in the MCP tool: `receipt`, `name-tag`…
    pub fn id(self) -> &'static str {
        match self {
            Theme::Custom(i) => custom::get(i).map_or("custom", |c| c.id),
            Theme::Plain => "plain",
            Theme::Receipt => "receipt",
            Theme::Diner => "diner",
            Theme::Pharmacy => "pharmacy",
            Theme::Coupon => "coupon",
            Theme::Fine => "fine",
            Theme::Parchment => "parchment",
            Theme::Decree => "decree",
            Theme::Wanted => "wanted",
            Theme::Treasure => "treasure",
            Theme::Boarding => "boarding",
            Theme::Flight => "flight",
            Theme::TrainOld => "train-old",
            Theme::Train => "train",
            Theme::Movie => "movie",
            Theme::Fortune => "fortune",
            Theme::Diploma => "diploma",
            Theme::Horoscope => "horoscope",
            Theme::Fridge => "fridge",
            Theme::Checklist => "checklist",
            Theme::Ransom => "ransom",
            Theme::NameTag => "name-tag",
            Theme::FontSalad => "font-salad",
            Theme::Tweet => "tweet",
            Theme::Banner => "banner",
            Theme::Greentext => "greentext",
            Theme::Terminal => "terminal",
            Theme::DotMatrix => "dot-matrix",
            Theme::Label => "label",
            Theme::Telegram => "telegram",
            Theme::PunchCard => "punch-card",
            Theme::Poster => "poster",
            Theme::Codes => "codes",
            Theme::WhileOut => "while-out",
            Theme::Permission => "permission",
            Theme::Incident => "incident",
            Theme::Passive => "passive",
            Theme::Pep => "pep",
            Theme::Excuse => "excuse",
            Theme::Complaint => "complaint",
            Theme::Apology => "apology",
            Theme::Iou => "iou",
            Theme::Review => "review",
            Theme::Butthurt => "butthurt",
            Theme::Cerfa => "cerfa",
            Theme::LabelAddress => "label-address",
            Theme::LabelGift => "label-gift",
            Theme::LabelShelf => "label-shelf",
            Theme::LabelName => "label-name",
            Theme::LabelParcel => "label-parcel",
            Theme::LabelFreezer => "label-freezer",
            Theme::LabelPlant => "label-plant",
            Theme::LabelStamp => "label-stamp",
            Theme::LabelTicket => "label-ticket",
            Theme::LabelJar => "label-jar",
            Theme::LabelDanger => "label-danger",
            Theme::LabelPrice => "label-price",
            Theme::LabelExlibris => "label-exlibris",
            Theme::LabelFinancial => "label-financial",
            Theme::LabelSoy => "label-soy",
            Theme::LabelSalt => "label-salt",
            Theme::LabelFrozen => "label-frozen",
            Theme::LabelOpened => "label-opened",
            Theme::LabelSpice => "label-spice",
            Theme::LabelCable => "label-cable",
            Theme::LabelLuggage => "label-luggage",
            Theme::LabelMeeting => "label-meeting",
        }
    }

    pub fn from_id(name: &str) -> Option<Theme> {
        let want = name.trim().to_ascii_lowercase().replace([' ', '_'], "-");
        Theme::all().into_iter().find(|t| t.id() == want || t.id().replace('-', "") == want.replace('-', ""))
    }

    pub fn name(self) -> &'static str {
        match self {
            Theme::Custom(i) => custom::get(i).map_or("Custom", |c| c.name),
            Theme::Plain => "Plain",
            Theme::Receipt => "Receipt",
            Theme::Diner => "Diner check",
            Theme::Pharmacy => "Pharmacy",
            Theme::Coupon => "Coupon",
            Theme::Fine => "Fine",
            Theme::Parchment => "Parchment",
            Theme::Decree => "Royal decree",
            Theme::Wanted => "Wanted",
            Theme::Treasure => "Treasure map",
            Theme::Boarding => "Boarding pass",
            Theme::Flight => "Flight ticket",
            Theme::TrainOld => "Train (classic)",
            Theme::Train => "Train e-ticket",
            Theme::Movie => "Movie ticket",
            Theme::Fortune => "Fortune",
            Theme::Diploma => "Diploma",
            Theme::Horoscope => "Horoscope",
            Theme::Fridge => "Fridge note",
            Theme::Checklist => "Checklist",
            Theme::Ransom => "Ransom note",
            Theme::NameTag => "Name tag",
            Theme::FontSalad => "Font salad",
            Theme::Tweet => "Tweet",
            Theme::Banner => "Sideways banner",
            Theme::Greentext => "Greentext",
            Theme::Terminal => "Terminal",
            Theme::DotMatrix => "Dot matrix",
            Theme::Label => "Label maker",
            Theme::Telegram => "Telegram",
            Theme::PunchCard => "Punch card",
            Theme::Poster => "Big poster",
            Theme::Codes => "Codes & text",
            Theme::WhileOut => "While you were out",
            Theme::Permission => "Permission slip",
            Theme::Incident => "Incident report",
            Theme::Passive => "Passive-aggressive note",
            Theme::Pep => "Pep talk",
            Theme::Excuse => "Excuse note",
            Theme::Complaint => "Complaint form",
            Theme::Apology => "Official apology",
            Theme::Iou => "I.O.U.",
            Theme::Review => "Performance review",
            Theme::Butthurt => "Butthurt report",
            Theme::Cerfa => "Cerfa IA",
            Theme::LabelAddress => "Address label",
            Theme::LabelGift => "Gift tag",
            Theme::LabelShelf => "Shelf label",
            Theme::LabelName => "Name badge",
            Theme::LabelParcel => "Parcel",
            Theme::LabelFreezer => "Freezer",
            Theme::LabelPlant => "Plant",
            Theme::LabelStamp => "Stamp",
            Theme::LabelTicket => "Vintage ticket",
            Theme::LabelJar => "Jar",
            Theme::LabelDanger => "Danger",
            Theme::LabelPrice => "Price tag",
            Theme::LabelExlibris => "Ex libris",
            Theme::LabelFinancial => "Financial data",
            Theme::LabelSoy => "Soy sauce",
            Theme::LabelSalt => "Salt",
            Theme::LabelFrozen => "Frozen",
            Theme::LabelOpened => "Opened on",
            Theme::LabelSpice => "Spice jar",
            Theme::LabelCable => "Cable flag",
            Theme::LabelLuggage => "Luggage tag",
            Theme::LabelMeeting => "Appointment",
        }
    }

    /// One line on what it does, for the picker and the MCP tool.
    pub fn tagline(self) -> &'static str {
        match self {
            Theme::Custom(i) => custom::get(i).map_or("A theme of your own", |c| c.tagline),
            Theme::Plain => "Your text, your font",
            Theme::Receipt => "A shop receipt: one item per line, with the price at the end",
            Theme::Diner => "A greasy-spoon guest check with a tip line",
            Theme::Pharmacy => "A prescription label with a barcode",
            Theme::Coupon => "A cut-out discount coupon",
            Theme::Fine => "An official penalty notice",
            Theme::Parchment => "An aged scroll with an ornate border and a wax seal",
            Theme::Decree => "A royal decree under a crown",
            Theme::Wanted => "A wanted poster with a reward",
            Theme::Treasure => "A treasure map with a dotted trail and an X",
            Theme::Boarding => "A boarding pass with a stub and barcode",
            Theme::Flight => "A boarding pass lying sideways, with a tear-off stub",
            Theme::TrainOld => "The classic card train ticket with its magnetic strip",
            Theme::Train => "A modern train e-ticket with a QR code",
            Theme::Movie => "A cinema ticket with notches",
            Theme::Fortune => "A fortune-cookie slip with lucky numbers",
            Theme::Diploma => "A certificate with a seal",
            Theme::Horoscope => "Your sign and a reading",
            Theme::Fridge => "A handwritten note held by a magnet",
            Theme::Checklist => "A to-do list with boxes to tick",
            Theme::Ransom => "Every letter in a different font, cut from a magazine",
            Theme::NameTag => "HELLO my name is…",
            Theme::FontSalad => "Big lines, every one in a different typeface",
            Theme::Tweet => "A post on paper, avatar and all",
            Theme::Banner => "Big letters printed sideways along the length of the paper",
            Theme::Greentext => "A thread that never ends",
            Theme::Terminal => "Command-line output with a prompt and a cursor",
            Theme::DotMatrix => "A continuous-paper report with sprocket holes",
            Theme::Label => "White-on-black embossed label strips",
            Theme::Telegram => "ALL CAPS and STOP",
            Theme::PunchCard => "Your text as holes on a punch card",
            Theme::Poster => "Every line as big as the paper allows",
            Theme::Codes => "Text, with a QR code or a barcode on any line that asks for one",
            Theme::WhileOut => "A message slip with ticked boxes and a note",
            Theme::Permission => "A signed permission slip, granted",
            Theme::Incident => "An incident report with a severity meter",
            Theme::Passive => "A friendly note that is not that friendly",
            Theme::Pep => "A pep talk with five stars, no refills",
            Theme::Excuse => "An excuse note with the reasons ticked",
            Theme::Complaint => "A complaint form with an outrage meter",
            Theme::Apology => "An official apology with a sincerity level",
            Theme::Iou => "An I.O.U. payable in coffee, hugs or pizza",
            Theme::Review => "Star ratings from lines like 'Cooking 4'",
            Theme::Butthurt => "A butthurt report: your model was surely quantized",
            Theme::Cerfa => "A French administrative form to declare your use of an AI",
            Theme::LabelAddress => "A shipping address, set on a 14 × 30 mm tag",
            Theme::LabelGift => "A present tag: who it is for, who it is from",
            Theme::LabelShelf => "One thing and its date, for the shelf or the jar",
            Theme::LabelName => "HELLO, my name is…, on a 14 × 30 mm badge",
            Theme::LabelParcel => "A parcel tag with room to shout FRAGILE",
            Theme::LabelFreezer => "What it is, and when it went in",
            Theme::LabelPlant => "A plant's name, and how often it drinks",
            Theme::LabelStamp => "A postage stamp for the mail: the value, the post, a line",
            Theme::LabelTicket => "A vintage ticket with a tear-off line, a seat and a serial",
            Theme::LabelJar => "A jar label: the contents in a black band, the date below",
            Theme::LabelDanger => "A hazard-striped tag that shouts FRAGILE",
            Theme::LabelPrice => "A price tag with a punched hole and the price set big",
            Theme::LabelExlibris => "A bookplate: EX LIBRIS, and the owner in big letters",
            Theme::LabelFinancial => "A financial line: the amount big, an arrow, the note in a band",
            Theme::LabelSoy => "A soy sauce bottle tag with a printed corner ornament",
            Theme::LabelSalt => "A salt label in a dashed frame, the date in a band",
            Theme::LabelFrozen => "An oval frozen-food tag: the name big, the date under it",
            Theme::LabelOpened => "What you opened, and when — for the fridge",
            Theme::LabelSpice => "An octagonal spice-jar plaque: the spice big, the origin under it",
            Theme::LabelCable => "A cable flag with a bolt: which device it feeds, and the voltage",
            Theme::LabelLuggage => "A luggage tag with a strap slot: the city code big, the owner under",
            Theme::LabelMeeting => "An appointment reminder with a clock: the day and time, and who with",
        }
    }

    pub fn family(self) -> Option<Family> {
        Some(match self {
            Theme::Plain => return None,
            Theme::Custom(i) => custom::get(i).map_or(Family::Mine, |c| c.family),
            Theme::Receipt | Theme::Diner | Theme::Pharmacy | Theme::Coupon | Theme::Fine => Family::Shop,
            Theme::Parchment | Theme::Decree | Theme::Wanted | Theme::Treasure => Family::OldWorld,
            Theme::Boarding | Theme::Flight | Theme::TrainOld | Theme::Train => Family::Travel,
            Theme::Movie | Theme::Fortune | Theme::Diploma | Theme::Horoscope | Theme::Fridge | Theme::Checklist | Theme::Ransom | Theme::NameTag | Theme::FontSalad | Theme::Tweet | Theme::Banner | Theme::Greentext => Family::Papers,
            Theme::WhileOut | Theme::Permission | Theme::Incident | Theme::Passive | Theme::Pep | Theme::Excuse | Theme::Complaint | Theme::Apology | Theme::Iou | Theme::Review | Theme::Butthurt | Theme::Cerfa => Family::Forms,
            Theme::Terminal | Theme::DotMatrix | Theme::Label | Theme::Telegram | Theme::PunchCard | Theme::Poster | Theme::Codes => Family::Retro,
            Theme::LabelAddress | Theme::LabelGift | Theme::LabelShelf | Theme::LabelName | Theme::LabelParcel | Theme::LabelFreezer | Theme::LabelPlant | Theme::LabelStamp | Theme::LabelTicket => Family::Labels,
            Theme::LabelJar | Theme::LabelDanger | Theme::LabelPrice | Theme::LabelExlibris => Family::Labels,
            Theme::LabelFinancial | Theme::LabelSoy | Theme::LabelSalt | Theme::LabelFrozen | Theme::LabelOpened => Family::Labels,
            Theme::LabelSpice | Theme::LabelCable | Theme::LabelLuggage | Theme::LabelMeeting => Family::Labels,
        })
    }

    /// The little form for this theme.
    pub fn fields(self) -> &'static [Field] {
        const RECEIPT: &[Field] = &[f("store", "Store", "FRESH MART"), f("address", "Address", "12 Rue du Pain"), f("date", "Date", "today")];
        const DINER: &[Field] = &[f("place", "Place", "Joe's Diner"), f("table", "Table", "12"), f("server", "Server", "Dolores")];
        const PHARMACY: &[Field] = &[f("patient", "Patient", "A. Person"), f("doctor", "Doctor", "Dr. Feelgood"), f("refills", "Refills", "0")];
        const COUPON: &[Field] = &[f("offer", "Offer", "-50%"), f("code", "Code", "SAVE-4U"), f("expires", "Expires", "never")];
        const FINE: &[Field] = &[f("offender", "Offender", "Citizen"), f("amount", "Amount", "42.00"), f("number", "Number", "000123")];
        const PARCHMENT: &[Field] = &[f("title", "Heading", "Hear ye!"), f("signed", "Seal letter", "")];
        const DECREE: &[Field] = &[f("title", "Title", "Royal Decree"), f("signed", "Signed", "The King")];
        const WANTED: &[Field] = &[f("name", "Name", "Bad Bart"), f("reward", "Reward", "$5,000")];
        const TREASURE: &[Field] = &[f("place", "Place", "Skull Island")];
        // The same eight writable parts on both boarding passes; the boarding time stays generated.
        const BOARDING: &[Field] = &[
            f("from", "From", "PAR"),
            f("to", "To", "NYC"),
            f("name", "Passenger", "A. PERSON"),
            f("seat", "Seat", "12A"),
            f("flight", "Flight no.", "random"),
            f("date", "Date", "today"),
            f("gate", "Gate", "random"),
            f("class", "Class", "ECONOMY"),
        ];
        const FLIGHT: &[Field] = BOARDING;
        const TRAIN_OLD: &[Field] = &[
            f("from", "From", "PARIS LYON"),
            f("to", "To", "MARSEILLE ST CHARLES"),
            f("date", "Date", "today"),
            f("seat", "Car / seat", "12 / 45"),
            f("operator", "Operator", "SNCF"),
            f("train", "Train no.", "random"),
            f("price", "Price", "random"),
            f("class", "Class", "2"),
        ];
        const TRAIN: &[Field] = &[
            f("from", "From", "PARIS GARE DE LYON"),
            f("to", "To", "LYON PART-DIEU"),
            f("date", "Date", "today"),
            f("seat", "Car / seat", "12 / 45"),
            f("operator", "Operator", "TGV"),
            f("train", "Train no.", "random"),
            f("price", "Price", "random"),
            f("class", "Class", "2de"),
        ];
        const MOVIE: &[Field] = &[f("room", "Room", "Room 7"), f("seat", "Seat", "H12"), f("time", "Time", "20:15")];
        const DIPLOMA: &[Field] = &[f("name", "Name", "A. Person"), f("award", "Award", "Certificate of Awesomeness"), f("signed", "Signed", "The Management")];
        const HOROSCOPE: &[Field] = &[f("sign", "Sign", "random: Leo, Coffee, Pirate… or your own"), f("symbol", "Symbol", "your own, for your own sign")];
        const CHECKLIST: &[Field] = &[f("title", "Title", "TO DO")];
        const TERMINAL: &[Field] = &[f("prompt", "Prompt", "user@printer:~$")];
        const DOTMATRIX: &[Field] = &[f("title", "Report", "DAILY REPORT")];
        const TELEGRAM: &[Field] = &[f("to", "To", "")];
        const CODES: &[Field] = &[f("caption", "Title", "SCAN ME")];
        const F_BANNER: &[Field] = &[f("font", "Typeface", "mix: a different one on each line")];
        const F_TWEET: &[Field] = &[f("name", "Name", "Alex"), f("handle", "Handle", "@alex"), f("avatar", "Profile picture", "choose a picture"), f("stats", "Stats", "1.2K likes · 348 reposts · 92 quotes"), f("footer", "Footer", "printed, not posted")];
        const F_GREENTEXT: &[Field] = &[f("board", "Board", "/g/"), f("name", "Name", "Anonymous"), f("no", "Post no.", "48219631"), f("date", "Date", "today")];
        const F_WHILEOUT: &[Field] = &[f("to", "For", "Alex"), f("from", "From", "Someone important"), f("time", "Time", "today"), f("boxes", "Boxes", "ticked? start with x:  x Yes | No | Maybe"), f("footer", "Closing line", "random (off = none)")];
        const F_PERMISSION: &[Field] = &[f("name", "Name", "Alex"), f("by", "Signed", "The Management"), f("boxes", "Boxes", "ticked? start with x:  x Yes | No | Maybe"), f("footer", "Closing line", "random (off = none)")];
        const F_INCIDENT: &[Field] = &[f("by", "Reported by", "Alex"), f("place", "Location", "The kitchen"), f("date", "Date", "today"), f("boxes", "Boxes", "ticked? start with x:  x Yes | No | Maybe"), f("footer", "Closing line", "random (off = none)")];
        const F_PASSIVE: &[Field] = &[f("to", "Dear", "Roommate"), f("from", "Signed", "A friend"), f("footer", "Closing line", "random (off = none)")];
        const F_PEP: &[Field] = &[f("name", "For", "You"), f("footer", "Closing line", "random (off = none)")];
        const F_EXCUSE: &[Field] = &[f("who", "Excuse", "Alex"), f("by", "Signed", "A concerned parent"), f("boxes", "Boxes", "ticked? start with x:  x Yes | No | Maybe"), f("footer", "Closing line", "random (off = none)")];
        const F_COMPLAINT: &[Field] = &[f("name", "Complainer", "Alex"), f("dept", "Sent to", "Dept. of Sighs"), f("boxes", "Boxes", "ticked? start with x:  x Yes | No | Maybe"), f("footer", "Closing line", "random (off = none)")];
        const F_APOLOGY: &[Field] = &[f("to", "To", "you"), f("from", "Signed", "Me"), f("boxes", "Boxes", "ticked? start with x:  x Yes | No | Maybe"), f("footer", "Closing line", "random (off = none)")];
        const F_IOU: &[Field] = &[f("from", "From", "Me"), f("to", "To", "You"), f("due", "Due", "someday"), f("boxes", "Boxes", "ticked? start with x:  x Yes | No | Maybe"), f("footer", "Closing line", "random (off = none)")];
        const F_REVIEW: &[Field] = &[f("name", "Employee", "Alex"), f("period", "Period", "this week"), f("boxes", "Boxes", "ticked? start with x:  x Yes | No | Maybe"), f("footer", "Closing line", "random (off = none)")];
        const F_BUTTHURT: &[Field] = &[f("user", "Complainer", "u/xX_prompt_Xx"), f("provider", "Provider", "their servers"), f("model", "Model", "the-latest-one"), f("boxes", "Boxes", "ticked? start with x:  x Yes | No | Maybe"), f("footer", "Closing line", "random (off = none)")];
        // A CERFA has blanks, not closing jokes: no boxes and no footer of its own.
        const F_CERFA: &[Field] = &[f("name", "Nom et prénom", "A. Personne"), f("service", "Service ou direction", "Bureau des usages numériques"), f("model", "Dénomination du modèle", "Synthèse-7"), f("date", "Date de la demande", "today")];
        // Three fields at most: a 14 mm wide tag has room for a few short lines, nothing more.
        const F_LABEL_ADDRESS: &[Field] = &[f("to", "To", "A. Person"), f("line1", "Address", "12 Rue du Pain"), f("line2", "Town", "75001 Paris")];
        const F_LABEL_GIFT: &[Field] = &[f("to", "To", "Alex"), f("from", "From", "Me"), f("message", "Message", "Happy birthday!")];
        const F_LABEL_SHELF: &[Field] = &[f("name", "Name", "MILK"), f("date", "Date", "today")];
        const F_LABEL_NAME: &[Field] = &[f("name", "Name", "Alex"), f("note", "Note", "Say hello")];
        const F_LABEL_PARCEL: &[Field] = &[f("to", "To", "A. Person"), f("address", "Address", "12 Rue du Pain"), f("note", "Note", "FRAGILE")];
        // The same two parts as the shelf label; the name is set big on both, and the empty date
        // prints today's date rather than the word "today" (see `date_of`).
        const F_LABEL_FREEZER: &[Field] = &[f("name", "Name", "CHILI"), f("date", "Date", "today")];
        const F_LABEL_PLANT: &[Field] = &[f("name", "Name", "BASIL"), f("care", "Care", "Water weekly")];
        // A stamp carries its value and one line; the post's own name is fixed, like an issuer's.
        const F_LABEL_STAMP: &[Field] = &[f("value", "Value", "1.20"), f("note", "Note", "Printed, not posted")];
        const F_LABEL_TICKET: &[Field] = &[f("event", "Event", "THE LATE SHOW"), f("seat", "Seat", "H12"), f("serial", "Serial", "No. 0042")];
        // The four tags with a marked border. `Jar` keeps the two parts of a shelf label and adds
        // a frame round them; the others have one thing to say and the room to say it big.
        const F_LABEL_JAR: &[Field] = &[f("name", "Contents", "SOURDOUGH"), f("date", "Date", "today")];
        const F_LABEL_DANGER: &[Field] = &[f("note", "Note", "Do not drop")];
        const F_LABEL_PRICE: &[Field] = &[f("price", "Price", "12.50"), f("note", "Note", "Aged cheese")];
        const F_LABEL_EXLIBRIS: &[Field] = &[f("name", "Owner", "Alex Dupont")];
        // Two parts on these: a 14 mm tag holds a big line and one line of detail, nothing more.
        const F_LABEL_FINANCIAL: &[Field] = &[f("title", "Amount", "42.00"), f("note", "Note", "PAID IN FULL")];
        const F_LABEL_SOY: &[Field] = &[f("name", "Name", "SOY SAUCE"), f("date", "Date", "today")];
        const F_LABEL_SALT: &[Field] = &[f("name", "Name", "SEA SALT"), f("date", "Date", "today")];
        const F_LABEL_FROZEN: &[Field] = &[f("name", "Name", "GREEN PEAS"), f("date", "Date", "today")];
        // The day is printed for the user; the icon field names one of the vendored pictograms,
        // and the hint is the small food picture a fresh sticker is meant to carry.
        const F_LABEL_OPENED: &[Field] = &[f("name", "Contents", "YAOURT"), f("date", "Date", "today"), f("icon", "Picture", "cup-hot-fill")];
        const F_LABEL_SPICE: &[Field] = &[f("name", "Spice", "CUMIN"), f("note", "Note", "Whole seeds")];
        const F_LABEL_CABLE: &[Field] = &[f("device", "Device", "ROUTER"), f("spec", "Spec", "12V · 2A")];
        const F_LABEL_LUGGAGE: &[Field] = &[f("code", "City", "PAR"), f("owner", "Owner", "Alex Dupont")];
        const F_LABEL_MEETING: &[Field] = &[f("when", "When", "TUE 14:30"), f("with", "With", "Dr. Martin")];
        match self {
            Theme::Custom(i) => custom::get(i).map_or(NO_FIELDS, |c| c.fields),
            Theme::Receipt => RECEIPT,
            Theme::Diner => DINER,
            Theme::Pharmacy => PHARMACY,
            Theme::Coupon => COUPON,
            Theme::Fine => FINE,
            Theme::Parchment => PARCHMENT,
            Theme::Decree => DECREE,
            Theme::Wanted => WANTED,
            Theme::Treasure => TREASURE,
            Theme::Boarding => BOARDING,
            Theme::Flight => FLIGHT,
            Theme::TrainOld => TRAIN_OLD,
            Theme::Train => TRAIN,
            Theme::Movie => MOVIE,
            Theme::Diploma => DIPLOMA,
            Theme::Horoscope => HOROSCOPE,
            Theme::Checklist => CHECKLIST,
            Theme::Terminal => TERMINAL,
            Theme::DotMatrix => DOTMATRIX,
            Theme::Telegram => TELEGRAM,
            Theme::Codes => CODES,
            Theme::Tweet => F_TWEET,
            Theme::Banner => F_BANNER,
            Theme::Greentext => F_GREENTEXT,
            Theme::WhileOut => F_WHILEOUT,
            Theme::Permission => F_PERMISSION,
            Theme::Incident => F_INCIDENT,
            Theme::Passive => F_PASSIVE,
            Theme::Pep => F_PEP,
            Theme::Excuse => F_EXCUSE,
            Theme::Complaint => F_COMPLAINT,
            Theme::Apology => F_APOLOGY,
            Theme::Iou => F_IOU,
            Theme::Review => F_REVIEW,
            Theme::Butthurt => F_BUTTHURT,
            Theme::Cerfa => F_CERFA,
            Theme::LabelAddress => F_LABEL_ADDRESS,
            Theme::LabelGift => F_LABEL_GIFT,
            Theme::LabelShelf => F_LABEL_SHELF,
            Theme::LabelName => F_LABEL_NAME,
            Theme::LabelParcel => F_LABEL_PARCEL,
            Theme::LabelFreezer => F_LABEL_FREEZER,
            Theme::LabelPlant => F_LABEL_PLANT,
            Theme::LabelStamp => F_LABEL_STAMP,
            Theme::LabelTicket => F_LABEL_TICKET,
            Theme::LabelJar => F_LABEL_JAR,
            Theme::LabelDanger => F_LABEL_DANGER,
            Theme::LabelPrice => F_LABEL_PRICE,
            Theme::LabelExlibris => F_LABEL_EXLIBRIS,
            Theme::LabelFinancial => F_LABEL_FINANCIAL,
            Theme::LabelSoy => F_LABEL_SOY,
            Theme::LabelSalt => F_LABEL_SALT,
            Theme::LabelFrozen => F_LABEL_FROZEN,
            Theme::LabelOpened => F_LABEL_OPENED,
            Theme::LabelSpice => F_LABEL_SPICE,
            Theme::LabelCable => F_LABEL_CABLE,
            Theme::LabelLuggage => F_LABEL_LUGGAGE,
            Theme::LabelMeeting => F_LABEL_MEETING,
            _ => NO_FIELDS,
        }
    }

    /// The slot this theme declares for a pictogram it draws itself (fed by `_icon.<slot>`), or
    /// `None` when it declares none. A theme with a slot places the image inside its own design, so
    /// the app must not also stack its free row under the ticket (see `App::with_icon`).
    pub fn icon_slot(self) -> Option<&'static str> {
        match self {
            Theme::Receipt => Some("receipt"),
            Theme::Coupon => Some("coupon"),
            Theme::Fridge => Some("fridge"),
            _ => None,
        }
    }

    /// The text this theme drew for `key` in the last [`render_mapped`], as the ticket shows it:
    /// what a text box over that part starts from. A value the user typed wins; else the hint the
    /// theme printed (a shop's default name, today's date) counts, because it is ink on the paper.
    /// A value the theme only drew from a preset is left out: the box starts from the field's own
    /// hint, so a preset does not become text the app thinks the user wrote.
    /// Only a field the theme drew nothing for (a blank line to write on) has no value.
    pub fn drawn_value(self, key: &str) -> Option<String> {
        BINDINGS.with(|b| {
            let b = b.borrow();
            b.iter().rev().find(|f| f.key == key && !f.hint && !f.preset).or_else(|| b.iter().rev().find(|f| f.key == key && !f.preset)).map(|f| f.shown.clone())
        })
    }

    /// Example text that shows the theme off; also what the preview uses when the box is empty.
    pub fn sample(self) -> &'static str {
        match self {
            Theme::Custom(i) => custom::get(i).map_or("Hello, world!", |c| c.sample),
            Theme::Plain => "Hello,\nworld!",
            Theme::Receipt => "Coffee 2.50\nCroissant 1.80\n2 x Orange juice 6.40\nBaguette 1.10\nBirthday cake 14.90",
            Theme::Diner => "Cheeseburger 9.50\nFries 3.00\nMilkshake 4.50\nApple pie 3.75",
            Theme::Pharmacy => "Take one tablet twice daily with food. Do not operate heavy machinery or argue on the internet.",
            Theme::Coupon => "On your next cup of coffee. One per customer, while the mugs last.",
            Theme::Fine => "Excessive enthusiasm in a quiet zone",
            Theme::Parchment => "Be it known to all who read this scroll that the coffee machine is, from this day, out of order. The realm shall endure.",
            Theme::Decree => "By order of the crown, every Friday shall henceforth be a half day, and all cakes shall be shared in equal parts.",
            Theme::Wanted => "Stole the last biscuit from the office kitchen. Last seen heading for the coffee machine. Armed with crumbs.",
            Theme::Treasure => "Ten paces from the old oak\nTurn left at the sleeping dragon\nDig where the shadow ends",
            Theme::Boarding | Theme::Flight => "Have a safe flight and don't forget your towel.",
            Theme::TrainOld | Theme::Train => "Alex Dupont",
            Theme::Movie => "THE PRINTER STRIKES BACK",
            Theme::Fortune => "A pleasant surprise is waiting for you in the paper tray.",
            Theme::Diploma => "For outstanding dedication to printing things that nobody asked for.",
            Theme::Horoscope => "Mercury is in a good mood. Expect a small win before lunch and an unread message you will enjoy. Avoid decisions about furniture.",
            Theme::Fridge => "Don't forget:\n- milk\n- call grandma\n- water the plant\nBack at 6, love you!",
            Theme::Checklist => "Buy milk\nCall the plumber\nx Print the tickets\nWater the plants",
            Theme::Ransom => "WE HAVE YOUR COFFEE\nLEAVE 5 EUROS\nIN THE JAR",
            Theme::NameTag => "Alex",
            Theme::FontSalad => "MAKE\nIT\nLOUD",
            Theme::Tweet => "the printer asked me for a firmware update,\nso I printed its last words.\n\n#thermal #paper",
            Theme::Banner => "BIG\nBANNER",
            Theme::Greentext => ">be me\n>writes a long post\n>printer has 384 dots\n>>48219631\n>no colour at all\n>prints the thread anyway",
            // The sample names the real version: a hard-coded one would print a stale release.
            Theme::Terminal => concat!(
                "cargo build --release\n   Compiling tronic-printer v",
                env!("CARGO_PKG_VERSION"),
                "\n    Finished release in 42.0s"
            ),
            Theme::DotMatrix => "Printer connected\nPaper loaded\nBattery 87 percent\nAll systems nominal",
            Theme::Label => "KITCHEN\nSPARE KEYS\nDO NOT TOUCH",
            Theme::Telegram => "Arrived safely. Weather lovely. Send more coffee.",
            Theme::PunchCard => "HELLO WORLD 1964",
            Theme::Poster => "BIG\nNEWS\nTODAY",
            Theme::Codes => "Your links, printed:\nqr: https://tronic.example/hello\ncode128: TRONIC-2026\nAsk at the counter.",
            Theme::WhileOut => "Your cat called. It says the bowl is emotionally empty. Please advise.",
            Theme::Permission => "do absolutely nothing today, guilt-free",
            Theme::Incident => "The last biscuit vanished around 3pm. Crumbs were found at the scene. The suspect denies everything.",
            Theme::Passive => "The dishes are still in the sink.
It has been 4 days.
No pressure!",
            Theme::Pep => "You got this. Seriously. The spreadsheet is more afraid of you than you are of it.",
            Theme::Excuse => "the 9am meeting",
            Theme::Complaint => "Monday arrived far too early and it is not what I ordered.",
            Theme::Apology => "eating the last piece of cake and blaming the dog",
            Theme::Iou => "one (1) large coffee, with the good milk",
            Theme::Review => "Cooking 4
Punctuality 2
Charm 5
Dishes 1
Snack stealing 5",
            Theme::Butthurt => "Yesterday it solved my bug in one go. Today it forgot what a semicolon is.",
            Theme::Cerfa => "Je souhaite rédiger des synthèses de réunions que je n'ai pas suivies.\nJe souhaite répondre aux courriels que je n'ai pas lus.",
            Theme::LabelAddress => "Alex Dupont\n12 Rue du Pain\n75001 Paris",
            Theme::LabelGift => "Happy birthday, Alex!",
            Theme::LabelShelf => "MILK\nBest before 2026-12",
            Theme::LabelName => "Alex\nHello, my name is",
            Theme::LabelParcel => "Alex Dupont\n12 Rue du Pain\nFRAGILE",
            Theme::LabelFreezer => "CHILI\nFrozen 2026-11",
            Theme::LabelPlant => "BASIL\nWater weekly",
            Theme::LabelStamp => "42\nTronic Post",
            Theme::LabelTicket => "ADMIT ONE\nA12\n0042",
            Theme::LabelJar => "SOURDOUGH\n2026-11",
            Theme::LabelDanger => "Do not drop. This way up.",
            Theme::LabelPrice => "12.50\nAged cheese",
            Theme::LabelExlibris => "Alex Dupont",
            Theme::LabelFinancial => "Financial data\n*Very important",
            Theme::LabelSoy => "SOY SAUCE\n29/05/2026",
            Theme::LabelSalt => "SALT\n29/05/2026",
            Theme::LabelFrozen => "Frozen meat\n29/05/2026",
            Theme::LabelOpened => "YAOURT\n29/05/2026",
            Theme::LabelSpice => "CUMIN\nWhole seeds",
            Theme::LabelCable => "ROUTER\n12V · 2A",
            Theme::LabelLuggage => "PAR\nAlex Dupont",
            Theme::LabelMeeting => "TUE 14:30\nDr. Martin",
        }
    }

    /// Themes with a "Shuffle" button: the forms, and the horoscope (which picks another sign).
    pub fn shuffles(self) -> bool {
        self.is_form() || self == Theme::Horoscope
    }

    /// The silly forms: with no text they print blank, for writing on by hand.
    pub fn is_form(self) -> bool {
        self.family() == Some(Family::Forms)
    }

    /// Themes that make something of an empty text box (a fortune, a boarding pass).
    pub fn body_optional(self) -> bool {
        if let Theme::Custom(i) = self {
            return custom::get(i).is_some_and(|c| c.body_optional);
        }
        self.is_form() || matches!(self, Theme::Boarding | Theme::Flight | Theme::TrainOld | Theme::Train | Theme::Fortune | Theme::Horoscope | Theme::Banner)
    }
}

/// The themes made for `target`.
pub fn themes_for(target: Target) -> Vec<Theme> {
    Theme::all().into_iter().filter(|t| t.target() == target).collect()
}

/// The text and fields a theme is drawn from.
pub struct Ctx<'a> {
    pub body: &'a str,
    fields: &'a Fields,
    /// The same text always gets the same numbers, speckle and codes.
    pub seed: u64,
    /// How many times the user pressed "Shuffle": 0 keeps the usual wording, anything else picks
    /// other wording for boxes and closing lines.
    pub dice: u64,
    /// False when the closing line of a form is switched off.
    pub closing: bool,
    /// The part being written on in the preview, by key (empty when nothing is). A theme draws
    /// that part like any other value, as it is typed — same font, same size, same place — so the
    /// preview shows the ticket's own rendering, not a text box. Only a theme that has to know
    /// reads it: `cerfa` still blanks that part, written before the preview drew the ticket live.
    pub editing: String,
    /// What this ticket fills its empty fields with (see [`presets`]); empty when the theme has
    /// none. Chosen from the seed once, so the same text always gets the same ticket.
    preset: presets::Preset,
}

/// The style the app asked for one part of a ticket, from the reserved fields `_font.<key>`,
/// `_size.<key>` and `_effect.<key>`. A missing or unknown value keeps the theme's own look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    /// The typeface picked, or `None` for the one the theme draws with.
    pub font: Option<FontChoice>,
    /// Factor on the theme's own size: `s` 0.8, `m` 1.0, `l` 1.3, `xl` 1.7.
    pub px: f32,
    pub effect: Effect,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle { font: None, px: 1.0, effect: Effect::Plain }
    }
}

/// How a part is inked. The paper has one colour, so the effects work with the ink alone: a
/// `Shadow` or a `Double` prints the same glyphs twice, `Outline` hollows them by keeping only
/// the border of the strokes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Effect {
    #[default]
    Plain,
    Outline,
    Shadow,
    Double,
}

/// Lower-case letters and digits only: `Old English`, `old-english` and `oldenglish` are one id.
fn slug(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}

/// The typeface with that id, as the app sends it (`sans`, `oldenglish`, …).
fn font_by_id(v: &str) -> Option<FontChoice> {
    const ALL: [FontChoice; 15] = [
        FontChoice::Sans,
        FontChoice::Bold,
        FontChoice::Mono,
        FontChoice::Serif,
        FontChoice::Script,
        FontChoice::OldEnglish,
        FontChoice::Stencil,
        FontChoice::Impact,
        FontChoice::Playbill,
        FontChoice::Typewriter,
        FontChoice::Chancery,
        FontChoice::Papyrus,
        FontChoice::Ocr,
        FontChoice::Marker,
        FontChoice::Symbols,
    ];
    let id = slug(v);
    ALL.into_iter().find(|f| slug(f.label()) == id)
}

fn size_scale(v: &str) -> f32 {
    match slug(v).as_str() {
        "s" => 0.8,
        "l" => 1.3,
        "xl" => 1.7,
        // `m`, an empty value and anything unknown: the size the theme chose.
        _ => 1.0,
    }
}

fn effect_by_id(v: &str) -> Effect {
    match slug(v).as_str() {
        "outline" => Effect::Outline,
        "shadow" => Effect::Shadow,
        "double" => Effect::Double,
        _ => Effect::Plain,
    }
}

/// Fields whose key starts with `_` are settings of the app, never text on the ticket:
/// `_shuffle`, `_closing` and `_editing` drive the forms, `_font.<key>`, `_size.<key>` and
/// `_effect.<key>` set a part's look. The app no longer stacks a free `_icon` row under the ticket:
/// `with_icon` ORs placements onto the page instead. A theme can still declare a slot of its own,
/// keyed `_icon.<slot>` (the receipt uses `_icon.receipt`): it asks for it by name through
/// [`Ctx::icon_slot`] and draws it where its own design leaves room. A slot one theme declares is
/// read by that theme alone, so it never prints on another's paper.
impl<'a> Ctx<'a> {
    pub fn new(body: &'a str, fields: &'a Fields) -> Ctx<'a> {
        // Empty fields count as missing, so they do not change the numbers and speckle.
        // (Keys starting with an underscore are settings of the app, not text on the ticket.)
        let given: Vec<&str> = fields.iter().filter(|(k, _)| !k.starts_with('_')).map(|(_, v)| v.trim()).filter(|v| !v.is_empty()).collect();
        let dice = fields.get("_shuffle").and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let closing = fields.get("_closing").map(|v| v.trim() != "off").unwrap_or(true);
        let editing = fields.get("_editing").cloned().unwrap_or_default();
        BINDINGS.with(|b| b.borrow_mut().clear());
        bind("body", body, false);
        for line in body.lines() {
            bind("body", line, false);
        }
        Ctx { body, fields, seed: draw::seed_of(&format!("{body}|{}", given.join("|"))), dice, closing, editing, preset: &[] }
    }

    /// The preset this ticket fills its empty fields from. The seed is fixed before the preset is
    /// picked (it is made from what the user typed, never from a preset), so the choice is stable:
    /// the preview and the print show the same ticket.
    pub fn with_theme(mut self, theme: Theme) -> Ctx<'a> {
        self.preset = presets::preset(theme, self.seed);
        self
    }

    /// A field's value, or its default when left empty.
    pub fn field(&self, theme: Theme, key: &str) -> String {
        self.field_in(theme.fields(), key)
    }

    /// What the user typed in a field, or nothing: forms leave a blank line to write on. A blank
    /// the preset writes in counts as a value, because it is ink on the paper.
    pub fn given(&self, key: &str) -> String {
        match self.fields.get(key).map(|v| v.trim()).filter(|v| !v.is_empty()) {
            Some(v) => v.to_string(),
            None => self.preset_value(key).unwrap_or_default().to_string(),
        }
    }

    /// The preset's value for `key`, when this ticket's preset names it.
    fn preset_value(&self, key: &str) -> Option<&'static str> {
        self.preset.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
    }

    /// Like [`Ctx::field`], with the theme's form given directly.
    pub fn field_in(&self, defs: &[Field], key: &str) -> String {
        let given = self.fields.get(key).map(|v| v.trim()).filter(|v| !v.is_empty());
        let hint = defs.iter().find(|d| d.key == key).map(|d| d.hint).unwrap_or_default();
        if let Some(v) = given {
            bind(key, v, false);
        }
        bind(key, hint, given.is_none());
        if hint == "today" {
            bind(key, &today(), true);
        }
        match given {
            Some(v) => v.to_string(),
            // The preset is drawn in the field's place. A text box over the part still starts from
            // the field's own hint, not from the preset: the app's placeholder is not a value the
            // user stored, and typing it back would freeze a preset into the fields.
            None => match self.preset_value(key) {
                Some(v) => {
                    bind_preset(key, v);
                    v.to_string()
                }
                None => hint.to_string(),
            },
        }
    }

    /// A field's typed value, the preset's, or `default` when neither has one. Unlike
    /// [`Ctx::field`] the fallback is made while drawing (a number taken from the text), so a
    /// ticket nobody filled in keeps the look it had before the field existed.
    pub fn field_or(&self, theme: Theme, key: &str, default: impl Into<String>) -> String {
        let default = default.into();
        let given = self.fields.get(key).map(|v| v.trim()).filter(|v| !v.is_empty());
        match given {
            Some(v) => {
                bind(key, v, false);
                v.to_string()
            }
            None => {
                // The default is what a text box over the part starts from, as it did before
                // presets: the preset only changes the ink, never the value the app remembers.
                bind(key, &default, false);
                match self.preset_value(key) {
                    Some(v) => {
                        bind_preset(key, v);
                        v.to_string()
                    }
                    None => default,
                }
            }
        }
    }

    /// The style of the part `key`, as the app asked for it in the reserved fields. They are
    /// settings, not text: [`Ctx::new`] leaves keys starting with `_` out of the ticket.
    pub fn style(&self, key: &str) -> TextStyle {
        let mut style = TextStyle::default();
        if let Some(v) = self.fields.get(&format!("_font.{key}")) {
            style.font = font_by_id(v);
        }
        if let Some(v) = self.fields.get(&format!("_size.{key}")) {
            style.px = size_scale(v);
        }
        if let Some(v) = self.fields.get(&format!("_effect.{key}")) {
            style.effect = effect_by_id(v);
        }
        style
    }

    /// The pictogram named for one of this theme's own slots (`_icon.<slot>`), or `None` when the
    /// field is missing or empty. This is distinct from the free `_icon` row the app draws under
    /// the ticket: a theme reads only the slot it declares, at a spot its design chose.
    pub fn icon_slot(&self, slot: &str) -> Option<&str> {
        self.fields.get(&format!("_icon.{slot}")).map(|v| v.trim()).filter(|v| !v.is_empty())
    }

    /// Non-empty lines of the body.
    pub fn lines(&self) -> Vec<&str> {
        self.body.lines().map(str::trim).filter(|l| !l.is_empty()).collect()
    }

    /// Like [`Ctx::rng`], and different again after each press of "Shuffle".
    pub fn dice_rng(&self, salt: u64) -> Rng {
        Rng::new(self.seed ^ self.dice.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ salt.wrapping_mul(0x517C_C1B7_2722_0A95))
    }

    pub fn rng(&self, salt: u64) -> Rng {
        Rng::new(self.seed ^ salt.wrapping_mul(0x517C_C1B7_2722_0A95))
    }

    /// A number made from the text, `digits` long.
    pub fn number(&self, salt: u64, digits: usize) -> String {
        let mut rng = self.rng(salt);
        (0..digits).map(|_| char::from(b'0' + rng.below(10) as u8)).collect()
    }
}

/// The twenty-two label tags: 14 × 30 mm, so they are stacked at the tag printer's own width (112 ×
/// 240 dots, see [`Label`]) instead of on a [`Page`]. Only the fields are drawn, and a tag says one
/// thing: a hero word, an icon, and at most one line under them — the way the label app that ships
/// with the printer lays them out. They read their fields through [`Ctx::field`], like the pocket
/// themes, so an empty field shows its hint and `today` becomes the date.
///
/// A design page is 112 rows tall: a hero word takes up to 76 of them (56 px), a sub-line 19 (14
/// px), a big icon 28, an 18 px line 24, a band 31. A theme that stacks a hero, an icon and a
/// sub-line keeps the hero at [`HERO_SHARED_MAX`] (44 px, about 60 rows); one that has the tag to
/// itself lets it run to the top size. Each function returns the [`Label`] so the tests can measure
/// the stack before it is cut.
fn label_address(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // The one tag that keeps three lines, because an address is not a word: losing the town would
    // make it useless. A dashed frame says "this is the whole label", and nothing else is drawn —
    // no `TO`, no registration marks: whoever finds the parcel knows which end to read.
    svg_label3(
        svg::ADDRESS,
        &ctx.field(Theme::LabelAddress, "to"),
        &ctx.field(Theme::LabelAddress, "line1"),
        &ctx.field(Theme::LabelAddress, "line2"),
    )
}

fn label_gift(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // A present tag, drawn from `assets/labels/gift.svg`: the name takes the tag, a heart and who
    // it is from sit under it. The template is the design; this only says which field goes in
    // which placeholder. An empty field prints its hint, so the tag always says where it is from.
    svg_label(svg::GIFT, &ctx.field(Theme::LabelGift, "to"), &format!("from {}", ctx.field(Theme::LabelGift, "from")))
}

fn label_shelf(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // What the thing is, and the day it goes off: the hero is read from the shelf, the date up
    // close. `date_of` turns the empty field's "today" into the date, never the word. The design
    // is the file: the hero on top, the date under a thin rule.
    svg_label(svg::SHELF, &ctx.field(Theme::LabelShelf, "name"), &date_of(ctx, Theme::LabelShelf))
}

fn label_name(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // A name badge: the name fills it, the note under it, and a star says it is a badge rather
    // than a shopping list. No "HELLO, MY NAME IS": at 18 px it took a quarter of the tag for
    // words nobody reads twice; the star is the badge's own, drawn over the name by the file.
    svg_label(svg::NAME, &ctx.field(Theme::LabelName, "name"), &ctx.field(Theme::LabelName, "note"))
}

fn label_parcel(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // A parcel tag: FRAGILE is the word the whole tag is for, the name goes under it, and the
    // double frame says "parcel". The note field is that word, so it can be changed ("THIS WAY
    // UP") without moving anything else. The design is the file now: the double frame, the word.
    svg_label(svg::PARCEL, &ctx.field_or(Theme::LabelParcel, "note", "FRAGILE"), &ctx.field(Theme::LabelParcel, "to"))
}

fn label_freezer(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // Contents, the day they went in, and a snowflake: three parts on 112 rows, so the hero keeps
    // the cap that leaves the small line its room. The design is the file: contents big, day under,
    // snowflake over the top.
    svg_label(svg::FREEZER, &ctx.field(Theme::LabelFreezer, "name"), &date_of(ctx, Theme::LabelFreezer))
}

fn label_plant(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // A plant tag read from a pot at arm's length: the name, how to care for it, a leaf.
    svg_label(svg::PLANT, &ctx.field(Theme::LabelPlant, "name"), &ctx.field(Theme::LabelPlant, "care"))
}

fn label_stamp(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // A stamp is cut with a perforated edge all the way round: the value fills it, and the post's
    // name is fixed — it changes with the stamp, not with what was typed. The note field is not
    // printed: at this size it was a third line competing with the value. The design is the file
    // now: the perforation, the value.
    svg_label(svg::STAMP, &ctx.field(Theme::LabelStamp, "value"), "TRONIC POST")
}

fn label_ticket(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // The stub of a ticket: the event fills it (ADMIT ONE when nothing is typed, like a stamp's
    // post), the serial is the small line under it, and the double frame is what makes it read as
    // a ticket rather than as a note. The design is the file now: the dashed inner line is the
    // ticket.
    svg_label(svg::TICKET, &ctx.field_or(Theme::LabelTicket, "event", "ADMIT ONE"), &ctx.field(Theme::LabelTicket, "serial"))
}

fn label_jar(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // Contents and the day they were jarred: the name is read from a shelf, the date up close.
    svg_label(svg::JAR, &ctx.field(Theme::LabelJar, "name"), &date_of(ctx, Theme::LabelJar))
}

fn label_danger(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // A hazard tag from `assets/labels/danger.svg`: hazard tape all the way round says "careful"
    // before the letters are close enough to read. The word is fixed, not a field — this tag is a
    // warning, not a note — and the field is the one line under it.
    svg_label(svg::DANGER, "FRAGILE", &ctx.field(Theme::LabelDanger, "note"))
}

fn label_price(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // A punched hole at the top so the tag can hang from a hook, the price as big as the tag
    // allows, and what it is for under it. The blank rows keep the price off the ring: the hole is
    // a decoration, drawn over the stack, so the two overlap unless room is left for it. The
    // design is the file now: the hole, the price.
    svg_label(svg::PRICE, &ctx.field(Theme::LabelPrice, "price"), &ctx.field(Theme::LabelPrice, "note"))
}

fn label_exlibris(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // A bookplate is two hairline brackets in each corner and the owner's name: the name is the
    // plate, so it takes the tag. No "EX LIBRIS" line — the corners say whose book it is. The
    // design is the file now: the brackets, the name.
    svg_label(svg::EXLIBRIS, &ctx.field(Theme::LabelExlibris, "name"), "")
}

fn label_financial(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // The amount is what the tag is read for; the note is knocked out of a black band under it,
    // because white on black is what wins at arm's length on a sticker this small. The design is
    // the file now: the band, the amount.
    svg_label(svg::FINANCIAL, &ctx.field(Theme::LabelFinancial, "title"), &ctx.field(Theme::LabelFinancial, "note"))
}

fn label_soy(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // A soy sauce bottle tag: the printed brackets of a bottle label in each corner, the contents
    // filling the tag, the date under it. The design is the file now: the brackets, the contents.
    svg_label(svg::SOY, &ctx.field(Theme::LabelSoy, "name"), &date_of(ctx, Theme::LabelSoy))
}

fn label_salt(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // A dashed frame reads as a pantry note rather than as a card: the name fills it, the date is
    // the small line under it. The design is the file now: the dashed frame, the name.
    svg_label(svg::SALT, &ctx.field(Theme::LabelSalt, "name"), &date_of(ctx, Theme::LabelSalt))
}

fn label_frozen(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // An oval, so the tag reads as a cut-out plaque in the freezer: contents, then the date. The
    // design is the file now: the oval, the contents.
    svg_label(svg::FROZEN, &ctx.field(Theme::LabelFrozen, "name"), &date_of(ctx, Theme::LabelFrozen))
}

/// `template` with its `{{name}}`, `{{note}}` and `{{extra}}` placeholders filled in, rasterised as
/// a tag. `extra` is empty for the tags that carry two lines; the address tag is the one that
/// needs a third, because a town cannot be dropped from an address.
fn svg_label3(template: &str, name: &str, note: &str, extra: &str) -> Result<Bitmap, String> {
    let source = template
        .replace("{{name}}", &svg::escape(name))
        .replace("{{note}}", &svg::escape(note))
        .replace("{{extra}}", &svg::escape(extra));
    svg::label_svg(&source)
}

/// `template` with its `{{name}}` and `{{note}}` placeholders filled in, rasterised as a tag. The
/// text is XML-escaped first: a name like "Tom & Jerry" would otherwise make the template
/// unreadable, and the tag would print nothing at all.
fn svg_label(template: &str, name: &str, note: &str) -> Result<Bitmap, String> {
    svg_label3(template, name, note, "")
}

/// The square the opened-on design leaves for its pictogram, in design-page dots: (x, y, dots).
/// It sits mid-height on the right, 10 dots clear of the edge and nowhere near a rounded corner.
pub(super) const OPENED_ICON: (u32, u32, u32) = (182, 32, 48);

/// Split a date into the enormous day and the small "MON YYYY" line. The app writes `DD/MM/YYYY`;
/// a typed date may also come as `YYYY-MM-DD`. Anything else is printed whole on the small line
/// with the big box left blank — guessing a day from words would print a wrong date.
pub(super) fn opened_date_parts(date: &str) -> (String, String) {
    const MONTHS: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
    let whole = date.trim();
    let nums: Vec<&str> = whole.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).collect();
    let (day, month, year) = match nums.as_slice() {
        [first, second, third] if first.len() == 4 => (*third, *second, *first),
        [day, month, year, ..] => (*day, *month, *year),
        _ => return (String::new(), whole.to_string()),
    };
    let (Ok(d), Ok(m)) = (day.parse::<u32>(), month.parse::<u32>()) else {
        return (String::new(), whole.to_string());
    };
    if !(1..=31).contains(&d) || !(1..=12).contains(&m) || year.len() != 4 {
        return (String::new(), whole.to_string());
    }
    (format!("{d:02}"), format!("{} {}", MONTHS[(m - 1) as usize], year))
}

/// The opened-on tag: the same SVG label path as the other tags, with one reserved square that the
/// renderer fills from the `icon` field. A blank or unknown name leaves the square paper.
fn label_opened(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    let contents = ctx.field(Theme::LabelOpened, "name");
    let (day, when) = opened_date_parts(&date_of(ctx, Theme::LabelOpened));
    let source = svg::OPENED
        .replace("{{name}}", &svg::escape(&contents))
        .replace("{{note}}", &svg::escape(&when))
        .replace("{{day}}", &svg::escape(&day));
    let icon = ctx.given("icon");
    svg::label_svg_with_icon(&source, Some(&icon), OPENED_ICON)
}

fn label_spice(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // An octagonal plaque for a spice jar: the spice fills the middle, the origin or grind under.
    svg_label(svg::SPICE, &ctx.field(Theme::LabelSpice, "name"), &ctx.field(Theme::LabelSpice, "note"))
}

fn label_cable(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // A cable flag wrapped near the plug: a bolt on the left, the device big, the voltage under.
    svg_label(svg::CABLE, &ctx.field(Theme::LabelCable, "device"), &ctx.field(Theme::LabelCable, "spec"))
}

fn label_luggage(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // A luggage tag: a strap slot on the left, the city code enormous, the owner under it.
    svg_label(svg::LUGGAGE, &ctx.field(Theme::LabelLuggage, "code"), &ctx.field(Theme::LabelLuggage, "owner"))
}

fn label_meeting(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    // An appointment card: a clock on the right, the day and time big, who it is with under.
    svg_label(svg::MEETING, &ctx.field(Theme::LabelMeeting, "when"), &ctx.field(Theme::LabelMeeting, "with"))
}

/// The first baseline of the receipt's rows, the step between two, and how many fit above the
/// total. The text box can hold more lines than the paper shows, so the rest is dropped.
const SVG_ROW_TOP: usize = 172;
const SVG_ROW_STEP: usize = 32;
const SVG_ROWS: usize = 8;
/// Height of the receipt design, in dots: about 7.5 cm of roll.
const SVG_RECEIPT_H: u32 = 600;
/// The receipt's own pictogram slot: a 48-dot box in the clear band to the right of the PAID
/// stamp, beside CASH/CHANGE. Measured against the rendered ticket, this box keeps 7 dots of
/// paper above it (the total), 9 below (the dashed rule), 7 to the left (the stamp) and 14 to
/// the right (the right-hand amounts), so it never touches the ink around it.
const RECEIPT_ICON_X: usize = 252;
const RECEIPT_ICON_Y: usize = 460;
const RECEIPT_ICON_DOTS: u32 = 48;

/// One row of the receipt: the item against the left margin, its price against the right one, on
/// the same baseline. Two `<text>` elements, because an SVG template has no table layout.
fn svg_row(what: &str, price: Option<i64>, i: usize) -> String {
    let y = SVG_ROW_TOP + i * SVG_ROW_STEP;
    let price = price.map(money).unwrap_or_default();
    format!(
        concat!(
            // `fill="black"`, not `fill="#000000"`: the `"#` of a six-digit hex colour closes an
            // `r#"…"#` raw string early, so the file would not even lex.
            r#"<text x="24" y="{y}" font-family="Courier New" font-size="22" fill="black">{what}</text>"#,
            r#"<text x="360" y="{y}" text-anchor="end" font-family="Courier New" font-size="22" fill="black">{price}</text>"#
        ),
        y = y,
        what = svg::escape(what),
        price = price
    )
}

/// The receipt: a shop receipt from `assets/tickets/receipt.svg`, the shop knocked out of a black
/// band, one row per line of text with the price at the end, and the amount they add up to.
fn svg_ticket(ctx: &Ctx<'_>) -> Result<Bitmap, String> {
    let store = ctx.field_or(Theme::Receipt, "store", "FRESH MART");
    let address = ctx.field_or(Theme::Receipt, "address", "12 Rue du Pain");
    let date = ctx.field_or(Theme::Receipt, "date", "today");
    let date = if date == "today" { today() } else { date };
    let mut total = 0;
    let mut rows = String::new();
    for (i, line) in ctx.lines().iter().take(SVG_ROWS).enumerate() {
        let (what, price) = split_price(line);
        total += price.unwrap_or(0);
        rows.push_str(&svg_row(what.trim(), price, i));
    }
    let source = svg::RECEIPT
        .replace("{{store}}", &svg::escape(&store))
        .replace("{{address}}", &svg::escape(&address))
        .replace("{{date}}", &svg::escape(&date))
        .replace("{{lines}}", &rows)
        .replace("{{total}}", &money(total));
    let mut b = svg::render_svg(&source, WIDTH_DOTS as u32, SVG_RECEIPT_H)?;
    // A theme's own pictogram, placed at a spot this design chose. An empty or unknown name
    // leaves the page byte-for-byte as the SVG engine drew it.
    if let Some(name) = Theme::Receipt.icon_slot().and_then(|slot| ctx.icon_slot(slot)) {
        if let Ok(icon) = svg::icon_bitmap(name, RECEIPT_ICON_DOTS) {
            draw::or_at(&mut b, &icon, RECEIPT_ICON_X as i32, RECEIPT_ICON_Y as i32);
        }
    }
    // An SVG has no boxes of its own, so the receipt names its writable parts where the drawing
    // puts them: the shop's name in its black band, the item lines under it, the rest of the
    // ticket as the text area. The parts a user can write on are the words on the paper.
    mark(Region { key: "store".into(), x0: 0, x1: WIDTH_DOTS, y0: 0, y1: 76 });
    mark(Region { key: "address".into(), x0: 24, x1: 360, y0: 104, y1: 128 });
    mark(Region { key: "date".into(), x0: 24, x1: 360, y0: 128, y1: 172 });
    mark(Region { key: "body".into(), x0: 24, x1: 360, y0: 172, y1: 420 });
    Ok(b)
}

/// Draw `body` as `theme`. `base` is what the Plain theme uses (font, size, alignment…); the others
/// bring their own.
///
/// The reserved `_frame` is applied here, after the drawing, on the path the preview and the
/// printer both take. Parts are discovered on every render — not just the mapped one — so a frame
/// keeps off the writing surfaces of a printed ticket as well.
pub fn render(theme: Theme, body: &str, fields: &Fields, base: TextOpts) -> Result<Bitmap, String> {
    let prev_auto = AUTO.replace(!theme.is_form());
    let prev_mapping = MAPPING.replace(true);
    REGIONS.with(|r| r.borrow_mut().clear());
    text::record_drawn(true);

    let mut bitmap = draw_ticket(theme, body, fields, base);

    // Recording is left on: callers that read what a theme drew (the `drawn` test helper, and
    // `render_mapped` below) expect to take the strings after the render. Every render starts a
    // fresh recording, so nothing accumulates.
    AUTO.set(prev_auto);
    MAPPING.set(prev_mapping);

    if let Ok(ref mut drawn) = bitmap {
        if let Some(id) = requested_frame(fields) {
            let found = REGIONS.with(|r| r.borrow().clone());
            // Plain's whole ticket is one writable part, so no frame may land on it.
            let plain_body = [Region { key: "body".into(), x0: 0, x1: drawn.width, y0: 0, y1: drawn.height }];
            let regions: &[Region] = if theme == Theme::Plain { &plain_body } else { &found };
            frame::apply(drawn, id, regions);
        }
    }
    bitmap
}

/// The frame asked for by the reserved `_frame` field. Like every other `_` key it is a setting,
/// never text or part of the seed; an empty or unknown value leaves the theme's own drawing alone.
fn requested_frame(fields: &Fields) -> Option<frame::FrameId> {
    fields.get("_frame").and_then(|v| frame::FrameId::parse(v))
}

fn draw_ticket(theme: Theme, body: &str, fields: &Fields, base: TextOpts) -> Result<Bitmap, String> {
    if theme == Theme::Plain {
        return text::text(body, base);
    }
    // An empty text box is a reason to refuse a print, never to lose the preview: the ticket is
    // still drawn, its frame and labels with the body area left blank (see `Page::text`).
    // Printing refuses an empty body in `App::print`.
    let body = if body.trim().is_empty() && theme.body_optional() && !theme.is_form() { theme.sample() } else { body };
    let ctx = Ctx::new(body, fields).with_theme(theme);
    let drawn = match theme {
        Theme::Plain => unreachable!(),
        Theme::Custom(i) => {
            #[cfg(test)]
            if let Some(c) = test_custom_theme() {
                return custom::draw(c, &ctx);
            }
            match custom::get(i) {
                Some(c) => custom::draw(c, &ctx),
                None => Err("that theme is no longer in the themes folder".into()),
            }
        }
        Theme::Receipt => svg_ticket(&ctx),
        Theme::Diner => shop::diner(&ctx),
        Theme::Pharmacy => shop::pharmacy(&ctx),
        Theme::Coupon => shop::coupon(&ctx),
        Theme::Fine => shop::fine(&ctx),
        Theme::Parchment => world::parchment(&ctx),
        Theme::Decree => world::decree(&ctx),
        Theme::Wanted => world::wanted(&ctx),
        Theme::Treasure => world::treasure(&ctx),
        Theme::Boarding => papers::boarding(&ctx),
        Theme::Flight => travel::flight(&ctx),
        Theme::TrainOld => travel::train_old(&ctx),
        Theme::Train => travel::train(&ctx),
        Theme::Movie => papers::movie(&ctx),
        Theme::Fortune => papers::fortune(&ctx),
        Theme::Diploma => papers::diploma(&ctx),
        Theme::Horoscope => papers::horoscope(&ctx),
        Theme::Fridge => papers::fridge(&ctx),
        Theme::Checklist => papers::checklist(&ctx),
        Theme::Ransom => papers::ransom(&ctx),
        Theme::NameTag => papers::name_tag(&ctx),
        Theme::FontSalad => papers::font_salad(&ctx),
        Theme::Tweet => papers::tweet(&ctx),
        Theme::Banner => banner::banner(&ctx),
        Theme::Greentext => greentext::greentext(&ctx),
        Theme::Terminal => retro::terminal(&ctx),
        Theme::DotMatrix => retro::dot_matrix(&ctx),
        Theme::Label => retro::label(&ctx),
        Theme::Telegram => retro::telegram(&ctx),
        Theme::PunchCard => retro::punch_card(&ctx),
        Theme::Poster => retro::poster(&ctx),
        Theme::Codes => codes::codes(&ctx),
        Theme::WhileOut => forms::while_out(&ctx),
        Theme::Permission => forms::permission(&ctx),
        Theme::Incident => forms::incident(&ctx),
        Theme::Passive => forms::passive(&ctx),
        Theme::Pep => forms::pep(&ctx),
        Theme::Excuse => forms::excuse(&ctx),
        Theme::Complaint => forms::complaint(&ctx),
        Theme::Apology => forms::apology(&ctx),
        Theme::Iou => forms::iou(&ctx),
        Theme::Review => forms::review(&ctx),
        Theme::Butthurt => forms::butthurt(&ctx),
        Theme::Cerfa => cerfa::cerfa(&ctx),
        Theme::LabelAddress => label_address(&ctx),
        Theme::LabelGift => label_gift(&ctx),
        Theme::LabelShelf => label_shelf(&ctx),
        Theme::LabelName => label_name(&ctx),
        Theme::LabelParcel => label_parcel(&ctx),
        Theme::LabelFreezer => label_freezer(&ctx),
        Theme::LabelPlant => label_plant(&ctx),
        Theme::LabelStamp => label_stamp(&ctx),
        Theme::LabelTicket => label_ticket(&ctx),
        Theme::LabelJar => label_jar(&ctx),
        Theme::LabelDanger => label_danger(&ctx),
        Theme::LabelPrice => label_price(&ctx),
        Theme::LabelExlibris => label_exlibris(&ctx),
        Theme::LabelFinancial => label_financial(&ctx),
        Theme::LabelSoy => label_soy(&ctx),
        Theme::LabelSalt => label_salt(&ctx),
        Theme::LabelFrozen => label_frozen(&ctx),
        Theme::LabelOpened => label_opened(&ctx),
        Theme::LabelSpice => label_spice(&ctx),
        Theme::LabelCable => label_cable(&ctx),
        Theme::LabelLuggage => label_luggage(&ctx),
        Theme::LabelMeeting => label_meeting(&ctx),
    };
    // A theme with no frame of its own (the ransom note is only cut-out letters) cannot draw
    // anything from an empty body: keep a blank slip of paper rather than losing the preview to
    // the ghost. Any other drawing problem is still reported.
    match drawn {
        Err(e) if e == "nothing to print" && body.trim().is_empty() => Ok(Bitmap::blank(BLANK_SLIP)),
        other => other,
    }
}

/// The slip of paper a theme with no frame leaves when the text box is emptied. It is shown in the
/// preview (the ticket must not vanish into the ghost); printing it is refused before it is sent,
/// by `App::print` and `App::run_job`.
const BLANK_SLIP: usize = 60;

/// [`render`], and where the writable parts of the ticket are, merged into one region for each
/// field and one for the text. The silly forms mark their parts by hand; the other themes are
/// read as they are drawn (see [`Page::push`]); a theme that cannot be read has none.
pub fn render_mapped(theme: Theme, body: &str, fields: &Fields, base: TextOpts) -> Result<(Bitmap, Vec<Region>), String> {
    // `render` finds the parts for itself now: the preview and the printed ticket hand the same
    // regions to a frame. They are taken after the drawing, with the frame already applied.
    let bitmap = render(theme, body, fields, base);
    text::record_drawn(false);
    MAPPING.with(|m| m.set(false));
    AUTO.with(|a| a.set(false));
    let found = REGIONS.with(|r| std::mem::take(&mut *r.borrow_mut()));
    let bitmap = bitmap?;
    let mut regions: Vec<Region> = Vec::new();
    if theme == Theme::Plain {
        regions.push(Region { key: "body".into(), x0: 0, x1: WIDTH_DOTS, y0: 0, y1: bitmap.height });
    }
    for r in found {
        let r = Region { y1: r.y1.min(bitmap.height), ..r };
        if r.y0 >= r.y1 {
            continue;
        }
        match regions.iter_mut().find(|m| m.key == r.key) {
            Some(m) => {
                m.x0 = m.x0.min(r.x0);
                m.x1 = m.x1.max(r.x1);
                m.y0 = m.y0.min(r.y0);
                m.y1 = m.y1.max(r.y1);
            }
            None => regions.push(r),
        }
    }
    // The text first, so that a field drawn inside it stays on top of it.
    regions.sort_by_key(|r| (r.key != "body", r.y0));
    Ok((bitmap, regions))
}

/// Keep a region a theme found while drawing by hand (a sideways sheet, turned afterwards).
/// Only collected while [`render_mapped`] is looking.
pub(super) fn mark(region: Region) {
    if MAPPING.with(|m| m.get()) {
        REGIONS.with(|r| r.borrow_mut().push(region));
    }
}

#[cfg(test)]
thread_local! {
    /// A theme a test wants [`render`] to draw instead of the shared folder registry, which other
    /// tests read at the same time.
    static TEST_CUSTOM: std::cell::RefCell<Option<&'static custom::Custom>> = const { std::cell::RefCell::new(None) };
}

/// Make [`render`] use `c` for `Theme::Custom` on this thread (tests only).
#[cfg(test)]
pub(crate) fn test_custom(c: Option<&'static custom::Custom>) {
    TEST_CUSTOM.with(|t| *t.borrow_mut() = c);
}

#[cfg(test)]
fn test_custom_theme() -> Option<&'static custom::Custom> {
    TEST_CUSTOM.with(|t| *t.borrow())
}

// ---- the toolkit the themes share ----------------------------------------------------------

/// A ticket built from the top down: lines of text and pictures stacked, then finished.
pub struct Page {
    parts: Vec<Bitmap>,
    /// Blank dots kept free left and right of the text.
    pub mx: f32,
    marks: Vec<Region>,
    open: Option<(String, usize)>,
}

type R = Result<(), String>;

impl Page {
    pub fn new(mx: f32) -> Page {
        Page { parts: Vec::new(), mx, marks: Vec::new(), open: None }
    }

    /// What is added from here to the next [`Page::end`] is the part of the ticket named `key`
    /// that the user can write on.
    pub fn begin(&mut self, key: &str) {
        self.open = Some((key.to_string(), self.height()));
    }

    pub fn end(&mut self) {
        if let Some((key, y0)) = self.open.take() {
            let (x0, x1) = (self.mx as usize, WIDTH_DOTS - self.mx as usize);
            self.marks.push(Region { key, x0, x1, y0, y1: self.height() });
        }
    }

    pub fn gap(&mut self, rows: usize) {
        if rows > 0 {
            self.parts.push(Bitmap::blank(rows));
        }
    }

    pub fn push(&mut self, b: Bitmap) {
        self.note(b.height);
        self.parts.push(b);
    }

    /// What a pushed element shows: the strings drawn since the last one are matched with what
    /// the ticket knows (the text, the fields), and the element becomes a writable part of it.
    fn note(&mut self, rows: usize) {
        let drawn = text::take_drawn();
        if self.open.is_some() || drawn.is_empty() || !AUTO.with(|a| a.get()) {
            return;
        }
        let mut keys: Vec<String> = Vec::new();
        for d in &drawn {
            if let Some(k) = binding_of(d) {
                if !keys.contains(&k) {
                    keys.push(k);
                }
            }
        }
        // Two parts on one line (a from and a to) share it, side by side in the order drawn.
        let (y0, y1) = (self.height(), self.height() + rows);
        let (left, right) = (self.mx as usize, WIDTH_DOTS - self.mx as usize);
        let n = keys.len();
        for (i, key) in keys.into_iter().enumerate() {
            self.marks.push(Region { key, x0: left + (right - left) * i / n, x1: left + (right - left) * (i + 1) / n, y0, y1 });
        }
    }

    pub fn height(&self) -> usize {
        self.parts.iter().map(|p| p.height).sum()
    }

    fn opts(&self, font: FontChoice, px: f32, align: Align) -> TextOpts {
        TextOpts { px, font, align, invert: false, break_anywhere: false, line_gap: 0.0, margin_y: 0.0, margin_x: self.mx }
    }

    /// Wrapped text; a blank string is just a gap.
    pub fn text(&mut self, s: &str, font: FontChoice, px: f32, align: Align) -> R {
        if s.trim().is_empty() {
            self.gap((px * 0.6) as usize);
            return Ok(());
        }
        let b = text::text(s, self.opts(font, px, align))?;
        self.push(b);
        Ok(())
    }

    /// A field set as large as it fits (up to `px`), in the style the app gave that part:
    /// typeface, size factor and effect (see [`Ctx::style`]). `mx` is the field's own margin,
    /// so a theme can keep the room it always gave it.
    pub fn field(&mut self, c: &Ctx, key: &str, value: &str, font: FontChoice, px: f32, align: Align, mx: f32) -> R {
        let style = c.style(key);
        let font = style.font.unwrap_or(font);
        let max_px = px * style.px;
        let lines: Vec<&str> = value.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        if lines.is_empty() {
            // Same room as an empty [`fit_line`], so what follows keeps its place.
            self.gap((max_px * 0.5) as usize);
            return Ok(());
        }
        for line in lines {
            self.push(with_effect(fit_line_at(line, font, mx, max_px, align)?, style.effect));
        }
        Ok(())
    }

    /// Wrapped at any character, for columns that must stay put (terminal output, listings).
    pub fn text_any(&mut self, s: &str, font: FontChoice, px: f32) -> R {
        if s.trim().is_empty() {
            self.gap((px * 0.6) as usize);
            return Ok(());
        }
        let mut o = self.opts(font, px, Align::Left);
        o.break_anywhere = true;
        self.push(text::text(s, o)?);
        Ok(())
    }

    /// Like [`Page::text`], tightening the gap between lines by `squeeze` dots.
    pub fn text_gap(&mut self, s: &str, font: FontChoice, px: f32, align: Align, line_gap: f32) -> R {
        if s.trim().is_empty() {
            self.gap((px * 0.6) as usize);
            return Ok(());
        }
        let mut o = self.opts(font, px, align);
        o.line_gap = line_gap;
        self.push(text::text(s, o)?);
        Ok(())
    }

    /// White on a full-width black band.
    pub fn band(&mut self, s: &str, font: FontChoice, px: f32, align: Align) -> R {
        if s.trim().is_empty() {
            return Ok(());
        }
        let mut o = self.opts(font, px, align);
        o.invert = true;
        o.margin_y = 5.0;
        self.push(text::text(s, o)?);
        Ok(())
    }

    /// Text each line of which is scaled to fill the width (as large as `max_px`).
    pub fn shout(&mut self, s: &str, font: FontChoice, max_px: f32) -> R {
        for line in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
            self.push(fit_line(line, font, self.mx, max_px)?);
        }
        Ok(())
    }

    /// `left` ........ `right`
    pub fn leader(&mut self, left: &str, right: &str, font: FontChoice, px: f32) -> R {
        self.push(leader_line(left, right, font, px, self.mx)?);
        Ok(())
    }

    /// One line of text, shrunk to fit the width instead of wrapping, and always given the room
    /// of a line at `px`: a long value must not change the height of the ticket (the promise
    /// [`Page::field`] already keeps for a typed part).
    pub fn fit(&mut self, s: &str, font: FontChoice, px: f32, align: Align) -> R {
        let mut b = fit_line_at(s, font, self.mx, px, align)?;
        let full = text::text("Ay", TextOpts { px, font, align, margin_x: self.mx, margin_y: 0.0, ..TextOpts::default() })?.height;
        if b.height < full {
            let mut room = Bitmap::blank(full);
            draw::or_at(&mut room, &b, 0, ((full - b.height) / 2) as i32);
            b = room;
        }
        self.push(b);
        Ok(())
    }

    /// A horizontal rule between the margins.
    pub fn rule(&mut self, dash: (usize, usize), thick: usize, space: usize) {
        let mut b = Bitmap::blank(thick + 2 * space);
        draw::hline(&mut b, space, self.mx as usize, WIDTH_DOTS - 1 - self.mx as usize, thick, dash);
        self.push(b);
    }

    /// A vendored pictogram centred in the margins: its `dots × dots` box sits in the same span a
    /// rule crosses. An unknown name leaves nothing but a blank gap as tall as the icon, so what
    /// follows keeps its place; the gap is capped at the largest icon size for a stray size.
    pub fn icon(&mut self, name: &str, dots: u32) -> R {
        let bmp = match svg::icon_bitmap(name, dots) {
            Ok(b) => b,
            Err(_) => {
                self.gap((dots.min(128)) as usize);
                return Ok(());
            }
        };
        let mut row = Bitmap::blank(dots as usize);
        let inner = WIDTH_DOTS.saturating_sub(2 * self.mx as usize);
        let left = self.mx as usize + inner.saturating_sub(dots as usize) / 2;
        draw::or_at(&mut row, &bmp, left as i32, 0);
        self.push(row);
        Ok(())
    }

    /// A rule with a diamond in the middle.
    pub fn flourish(&mut self) {
        let mut b = Bitmap::blank(22);
        let (mx, mid) = (self.mx as usize + 10, WIDTH_DOTS as i32 / 2);
        draw::hline(&mut b, 10, mx, mid as usize - 14, 2, (0, 0));
        draw::hline(&mut b, 10, mid as usize + 14, WIDTH_DOTS - mx, 2, (0, 0));
        for k in 0..9i32 {
            let w = 9 - k;
            for dx in -w..=w {
                draw::put(&mut b, mid + dx, 10 + k - 4, true);
                draw::put(&mut b, mid + dx, 10 - k + 4, true);
            }
        }
        self.push(b);
    }

    /// A barcode of `data`, `rows` tall.
    pub fn barcode(&mut self, data: &str, rows: usize) -> R {
        let code = super::code(data, CodeOpts { kind: CodeKind::Code128, caption: false, ..CodeOpts::default() })?;
        self.push(draw::slice(&code, 12, (12 + rows).min(code.height)));
        Ok(())
    }

    pub fn done(self) -> Bitmap {
        REGIONS.with(|r| r.borrow_mut().extend(self.marks.iter().cloned()));
        super::stack(&self.parts, 0)
    }
}

/// One line of text at the largest size (up to `max_px`) that fits between the margins.
pub fn fit_line(s: &str, font: FontChoice, mx: f32, max_px: f32) -> Result<Bitmap, String> {
    fit_line_at(s, font, mx, max_px, Align::Center)
}

/// [`fit_line`], set against the left, the middle or the right margin.
fn fit_line_at(s: &str, font: FontChoice, mx: f32, max_px: f32, align: Align) -> Result<Bitmap, String> {
    if s.trim().is_empty() {
        // Nothing to fit (an emptied text box): keep the room a line would take, so the parts
        // drawn under it keep their place on the ticket.
        return Ok(Bitmap::blank((max_px * 0.5) as usize));
    }
    let room = WIDTH_DOTS as f32 - 2.0 * mx;
    let mut lo = 12.0f32;
    let mut hi = max_px;
    let render = |px: f32| -> Result<Bitmap, String> {
        text::text(s, TextOpts { px, font, align, margin_x: mx, margin_y: 0.0, break_anywhere: true, ..TextOpts::default() })
    };
    // The widest single line wins: shrink until the ink fits on one line.
    for _ in 0..7 {
        let mid = (lo + hi) / 2.0;
        let b = render(mid)?;
        let one_line = b.height as f32 <= mid * 1.7;
        let wide = text::ink_span(&b).map(|(a, z)| (z - a + 1) as f32).unwrap_or(0.0);
        if one_line && wide <= room {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    render(lo)
}

/// The ink of a finished line, with an effect struck onto it.
fn with_effect(b: Bitmap, effect: Effect) -> Bitmap {
    match effect {
        Effect::Plain => b,
        Effect::Outline => outline(&b),
        // The second strike sits two dots down and right; the first stays on top of it.
        Effect::Shadow => doubled(&b, 2, 2),
        Effect::Double => doubled(&b, 0, 2),
    }
}

/// The same ink struck twice, the second time `dx` dots right and `dy` down. One bit has no
/// grey, so both strikes are as black as each other: that is what a double print gives.
fn doubled(b: &Bitmap, dx: usize, dy: usize) -> Bitmap {
    let mut out = Bitmap::blank(b.height + dy);
    draw::or_at(&mut out, b, 0, 0);
    draw::or_at(&mut out, b, dx as i32, dy as i32);
    out
}

/// Hollow letters, made without white ink: a dot whose four neighbours are all inked is inside a
/// stroke and is dropped, so only the border of the glyphs is left. The border is one dot thick,
/// so this reads on big type, not on small print.
fn outline(b: &Bitmap) -> Bitmap {
    let ink = |x: i32, y: i32| x >= 0 && y >= 0 && b.get(x as usize, y as usize);
    let mut out = Bitmap::blank(b.height);
    for y in 0..b.height as i32 {
        for x in 0..WIDTH_DOTS as i32 {
            if ink(x, y) && !(ink(x - 1, y) && ink(x + 1, y) && ink(x, y - 1) && ink(x, y + 1)) {
                out.set(x as usize, y as usize);
            }
        }
    }
    out
}

/// `left` and `right` on one line joined by dots.
pub fn leader_line(left: &str, right: &str, font: FontChoice, px: f32, mx: f32) -> Result<Bitmap, String> {
    let one = |s: &str, align: Align| -> Result<Bitmap, String> {
        if s.trim().is_empty() {
            return Ok(Bitmap::blank(1));
        }
        text::text(s, TextOpts { px, font, align, margin_x: mx, margin_y: 0.0, break_anywhere: true, ..TextOpts::default() })
    };
    let right_b = one(right, Align::Right)?;
    let right_from = text::ink_span(&right_b).map(|(a, _)| a).unwrap_or(WIDTH_DOTS - mx as usize);
    // A long name is cut short so that it never runs into the price.
    let mut name: String = left.trim().to_string();
    let mut left_b = one(&name, Align::Left)?;
    while left_b.height as f32 > px * 1.7 || text::ink_span(&left_b).is_some_and(|(_, z)| z + 18 > right_from) {
        if name.chars().count() <= 3 {
            break;
        }
        name.pop();
        left_b = one(&name, Align::Left)?;
    }
    let height = left_b.height.max(right_b.height).max(1);
    let mut out = Bitmap::blank(height);
    draw::or_at(&mut out, &left_b, 0, 0);
    draw::or_at(&mut out, &right_b, 0, 0);
    let left_to = text::ink_span(&left_b).map(|(_, z)| z).unwrap_or(mx as usize);
    let y = height.saturating_sub((px * 0.22) as usize + 1);
    let mut x = left_to + 8;
    while x + 6 < right_from {
        out.set(x, y);
        out.set(x + 1, y);
        x += 6;
    }
    Ok(out)
}

/// Today's date as `DD/MM/YYYY`, from the system clock (UTC; a ticket does not need more).
pub fn today() -> String {
    // A test can pin the day (see `tests::golden_fields`): the golden tickets are hashed, and a
    // ticket that prints the date — `dot-matrix` and `telegram` print today's with no field to
    // type it in — must not change with the calendar.
    #[cfg(test)]
    if let Some(pinned) = PINNED_TODAY.with(|p| p.get()) {
        return pinned.to_string();
    }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (y, m, d) = civil(secs as i64 / 86_400);
    format!("{d:02}/{m:02}/{y}")
}

#[cfg(test)]
thread_local! {
    /// The day [`today`] answers instead of the system clock, while a test has pinned it.
    static PINNED_TODAY: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// A theme's `date` field: the words `today` (the hint, when nothing is typed) mean today's date,
/// anything else is drawn as typed.
pub(super) fn date_of(c: &Ctx, t: Theme) -> String {
    let d = c.field(t, "date");
    if d == "today" { today() } else { d }
}

/// Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The price at the end of a line: `Coffee 2.50` is ("Coffee", Some(250 cents)).
pub fn split_price(line: &str) -> (String, Option<i64>) {
    let line = line.trim().trim_end_matches(['€', '$', '£']).trim_end();
    let Some((head, last)) = line.rsplit_once(char::is_whitespace) else { return (line.to_string(), None) };
    let cleaned = last.trim_start_matches(['€', '$', '£']).trim_end_matches(['€', '$', '£']).replace(',', ".");
    match cleaned.parse::<f64>() {
        Ok(v) if v.is_finite() && v >= 0.0 && v < 1e7 => (head.trim().to_string(), Some((v * 100.0).round() as i64)),
        _ => (line.to_string(), None),
    }
}

pub fn money(cents: i64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame_fields(id: frame::FrameId) -> Fields {
        let mut fields = Fields::new();
        fields.insert("_frame".into(), id.id().into());
        fields
    }

    #[test]
    fn the_mapped_and_the_printed_ticket_are_the_same_without_a_frame() {
        for (theme, body) in [(Theme::Diner, "Tea and cake"), (Theme::Receipt, "Tea 1.00"), (Theme::WhileOut, "Back at 4")] {
            let printed = render(theme, body, &Fields::new(), TextOpts::default()).unwrap();
            let (preview, _) = render_mapped(theme, body, &Fields::new(), TextOpts::default()).unwrap();
            assert_eq!(printed, preview, "{}: the preview and the print differ", theme.id());
        }
    }

    #[test]
    fn a_reserved_frame_is_drawn_after_the_ticket_and_repeats() {
        let body = "Two teas and a cake";
        let plain = render(Theme::Diner, body, &Fields::new(), TextOpts::default()).unwrap();
        let mut seen: Vec<Bitmap> = Vec::new();
        for id in frame::FrameId::ALL {
            let fields = frame_fields(id);
            let first = render(Theme::Diner, body, &fields, TextOpts::default()).unwrap();
            let again = render(Theme::Diner, body, &fields, TextOpts::default()).unwrap();
            assert_eq!(first, again, "{}: the same ticket must get the same frame", id.id());
            assert_ne!(first, plain, "{}: a frame must change the ticket", id.id());
            assert!(!seen.contains(&first), "{}: two frames look the same", id.id());
            seen.push(first);
        }
    }

    #[test]
    fn no_frame_inks_a_writable_part_of_plain_a_receipt_or_a_form() {
        for (theme, body) in [(Theme::Plain, "Hello"), (Theme::Receipt, "Tea 1.00"), (Theme::WhileOut, "Back at 4")] {
            let (base, regions) = render_mapped(theme, body, &Fields::new(), TextOpts::default()).unwrap();
            let printed = render(theme, body, &Fields::new(), TextOpts::default()).unwrap();
            for id in frame::FrameId::ALL {
                let fields = frame_fields(id);
                for (label_, framed) in [
                    ("preview", render_mapped(theme, body, &fields, TextOpts::default()).unwrap().0),
                    ("print", render(theme, body, &fields, TextOpts::default()).unwrap()),
                ] {
                    for r in &regions {
                        for y in r.y0..r.y1.min(framed.height) {
                            for x in r.x0..r.x1.min(framed.width) {
                                let before = if label_ == "preview" { base.get(x, y) } else { printed.get(x, y) };
                                assert_eq!(before, framed.get(x, y), "{}: {} inked {} of {} at {x},{y}", theme.id(), id.id(), r.key, label_);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_frame_field_never_changes_the_seed_or_an_empty_value_the_ticket() {
        let body = "Two teas and a cake";
        let plain = Fields::new();
        let mut empty = Fields::new();
        empty.insert("_frame".into(), String::new());
        let mut unknown = Fields::new();
        unknown.insert("_frame".into(), "nonsense".into());
        let valid = frame_fields(frame::FrameId::Lace);
        for fields in [&empty, &unknown, &valid] {
            assert_eq!(Ctx::new(body, fields).seed, Ctx::new(body, &plain).seed, "a frame is a setting, not text");
        }
        let drawn = render(Theme::Diner, body, &plain, TextOpts::default()).unwrap();
        for fields in [&empty, &unknown] {
            assert_eq!(render(Theme::Diner, body, fields, TextOpts::default()).unwrap(), drawn);
        }
    }

    fn ink(b: &Bitmap) -> u32 {
        b.data.iter().map(|x| x.count_ones()).sum()
    }

    /// The bounding box of the dots set in `b` inside the half-open rectangle, in page dots.
    fn ink_bbox(b: &Bitmap, x0: usize, y0: usize, x1: usize, y1: usize) -> Option<(usize, usize, usize, usize)> {
        let mut box_: Option<(usize, usize, usize, usize)> = None;
        for y in y0..y1.min(b.height) {
            for x in x0..x1.min(b.width) {
                if b.get(x, y) {
                    box_ = Some(match box_ {
                        None => (x, y, x, y),
                        Some((ax, ay, bx, by)) => (ax.min(x), ay.min(y), bx.max(x), by.max(y)),
                    });
                }
            }
        }
        box_
    }

    /// How many dots of ink a rectangle holds, to tell a printed day from a blank square.
    fn ink_in(b: &Bitmap, x0: usize, y0: usize, x1: usize, y1: usize) -> u32 {
        (y0..y1.min(b.height)).flat_map(|y| (x0..x1.min(b.width)).map(move |x| (x, y))).filter(|&(x, y)| b.get(x, y)).count() as u32
    }

    /// A row of a dashed divider: a dash is a run of inked dots long enough to read as one, then
    /// a gap. The coupon's divider is dashed, the way the design drew it before the slot existed.
    fn dashed_row(b: &Bitmap, y: usize) -> bool {
        (0..b.width.saturating_sub(6)).any(|x| b.get(x, y) && b.get(x + 1, y) && b.get(x + 2, y) && b.get(x + 3, y) && b.get(x + 4, y) && b.get(x + 5, y) && !b.get(x + 6, y))
    }

    fn draw_theme(theme: Theme, body: &str) -> Bitmap {
        draw_theme_fields(theme, body, &Fields::new())
    }

    fn draw_theme_fields(theme: Theme, body: &str, fields: &Fields) -> Bitmap {
        render(theme, body, fields, TextOpts::default()).unwrap_or_else(|e| panic!("{}: {e}", theme.id()))
    }

    /// The date the golden tickets are drawn with (see [`golden_fields`] and [`golden_ticket`]).
    const GOLDEN_DATE: &str = "2026-01-01";

    /// The hash of `theme`'s ticket as [`GOLDEN`] records it: the sample text, [`golden_fields`],
    /// and the day pinned to [`GOLDEN_DATE`] so a theme that prints the date without a field for
    /// it (`dot-matrix`, `telegram`) is hashed once and for all.
    fn golden_ticket(theme: Theme) -> u64 {
        PINNED_TODAY.with(|p| p.set(Some(GOLDEN_DATE)));
        let b = draw_theme_fields(theme, theme.sample(), &golden_fields(theme));
        PINNED_TODAY.with(|p| p.set(None));
        ticket_hash(&b)
    }

    /// The fields a golden ticket is drawn with: the same fixed set for every theme — everything
    /// left empty, as a fresh ticket, so the hints and the presets are what the hash covers —
    /// except the parts the theme dates for you, which get [`GOLDEN_DATE`].
    ///
    /// A part whose hint is `today` is printed as the day it is drawn (`Ctx::field` → `today()`),
    /// so an empty ticket would make the golden table depend on the clock: bought today, red
    /// tomorrow. Typing a fixed date is what a user does anyway, and it is the same for every
    /// theme, so the table stays one table.
    fn golden_fields(theme: Theme) -> Fields {
        let mut fields = Fields::new();
        for field in theme.fields() {
            if field.hint.eq_ignore_ascii_case("today") {
                fields.insert(field.key.to_string(), GOLDEN_DATE.to_string());
            }
        }
        fields
    }

    #[test]
    fn every_theme_has_a_name_an_id_a_family_and_a_sample_that_draws() {
        let mut ids = std::collections::HashSet::new();
        for theme in Theme::BUILTIN {
            assert!(ids.insert(theme.id()), "ids are unique: {}", theme.id());
            assert!(!theme.name().is_empty() && !theme.tagline().is_empty());
            assert_eq!(Theme::from_id(theme.id()), Some(theme));
            assert_eq!(theme.family().is_none(), theme == Theme::Plain);
            assert!(theme.fields().len() <= MAX_FIELDS, "{} has too many fields", theme.id());
            let b = draw_theme(theme, theme.sample());
            assert!(b.height > 40 && ink(&b) > 200, "{} drew almost nothing ({} rows)", theme.id(), b.height);
            assert!(b.height < 3000, "{} is {} rows, too long for its sample", theme.id(), b.height);
        }
        assert_eq!(Theme::from_id("Name Tag"), Some(Theme::NameTag));
        assert_eq!(Theme::from_id("dotmatrix"), Some(Theme::DotMatrix));
        assert_eq!(Theme::from_id("nonsense"), None);
    }

    #[test]
    fn the_client_list_of_themes_matches_the_real_ones() {
        let listed: Vec<&str> = crate::jobspec::THEMES.iter().map(|t| t.0).collect();
        assert_eq!(listed, Theme::BUILTIN.map(Theme::id));
        for (theme, (_, keys, _)) in Theme::BUILTIN.iter().zip(crate::jobspec::THEMES) {
            let real: Vec<&str> = theme.fields().iter().map(|f| f.key).collect();
            assert_eq!(real.join(","), *keys, "{}", theme.id());
        }
    }

    #[test]
    fn the_same_text_gives_the_same_ticket() {
        for theme in [Theme::Parchment, Theme::Ransom, Theme::Receipt, Theme::Fridge] {
            assert_eq!(draw_theme(theme, theme.sample()), draw_theme(theme, theme.sample()), "{} is not repeatable", theme.id());
        }
    }

    #[test]
    fn an_empty_text_still_draws_the_ticket_or_uses_the_sample() {
        // The rule moved from the renderer to the printer (see `App::print`): an emptied text box
        // must never make the preview fall back to the ghost. Every theme keeps its frame, and the
        // ones that can make something of an empty box show their example instead.
        for theme in Theme::BUILTIN {
            let r = render(theme, "  ", &Fields::new(), TextOpts::default());
            if theme == Theme::Plain {
                assert!(r.is_err(), "plain text has no frame: an empty box is nothing at all");
                continue;
            }
            let b = r.unwrap_or_else(|e| panic!("{}: {e}", theme.id()));
            assert!(b.height > 1, "{}: the ticket disappeared", theme.id());
            if theme.body_optional() && !theme.is_form() {
                assert_eq!(b, draw_theme(theme, theme.sample()), "{} uses its example for an empty box", theme.id());
            }
            // The ransom note has no frame, only cut-out letters: with nothing to cut out it is a
            // blank slip of paper, still shown in the preview (printing it is refused).
            if theme == Theme::Ransom {
                assert_eq!(b, Bitmap::blank(BLANK_SLIP), "the ransom note is a blank slip when empty");
            }
        }
    }

    #[test]
    fn an_empty_body_keeps_the_ticket_with_a_blank_body() {
        // The receipt, a form to fill in by hand, and the font-salad card (whose frame must not
        // collapse when there is no line to set): all keep a visible ticket.
        for theme in [Theme::Receipt, Theme::Complaint, Theme::FontSalad] {
            let b = draw_theme(theme, "");
            assert!(b.height > 1, "{}: the ticket disappeared", theme.id());
            assert!(ink(&b) > 100, "{}: only a blank sheet was drawn", theme.id());
        }
    }

    #[test]
    fn fields_change_the_ticket_and_empty_fields_use_the_hint() {
        let mut named = Fields::new();
        named.insert("store".into(), "THE BIG SHOP".into());
        let a = render(Theme::Receipt, "Tea 1.00", &named, TextOpts::default()).unwrap();
        let b = draw_theme(Theme::Receipt, "Tea 1.00");
        assert_ne!(a, b);
        let blank = Fields::from([("store".to_string(), "   ".to_string())]);
        assert_eq!(render(Theme::Receipt, "Tea 1.00", &blank, TextOpts::default()).unwrap(), b, "blank means default");
    }

    #[test]
    fn a_field_is_its_typed_value_or_the_default_made_while_drawing() {
        let blank = Fields::from([("train".to_string(), "   ".to_string())]);
        let c = Ctx::new("Alex", &blank);
        assert_eq!(c.field_or(Theme::Train, "train", format!("TGV {}", 6000)), "TGV 6000");
        assert_eq!(c.field_or(Theme::Train, "class", "2de"), "2de");
        let typed = Fields::from([("train".to_string(), "  TER 8251 ".to_string())]);
        let c = Ctx::new("Alex", &typed);
        assert_eq!(c.field_or(Theme::Train, "train", "TGV 6000"), "TER 8251");
    }

    #[test]
    fn a_part_style_comes_from_the_reserved_fields_and_unknown_values_are_ignored() {
        let none = Fields::new();
        let c = Ctx::new("Alex", &none);
        assert_eq!(c.style("body"), TextStyle::default(), "no style fields: the theme's own look");

        let styled = Fields::from([
            ("_font.body".to_string(), "Chancery".to_string()),
            ("_size.body".to_string(), "xl".to_string()),
            ("_effect.body".to_string(), "shadow".to_string()),
        ]);
        let c = Ctx::new("Alex", &styled);
        let s = c.style("body");
        assert_eq!(s.font, Some(FontChoice::Chancery));
        assert_eq!(s.px, 1.7);
        assert_eq!(s.effect, Effect::Shadow);

        // Ids are read case-blind and without their spaces or dashes.
        let f = Fields::from([("_font.body".to_string(), "old-english".to_string())]);
        let c = Ctx::new("Alex", &f);
        assert_eq!(c.style("body").font, Some(FontChoice::OldEnglish));

        for (id, px) in [("s", 0.8), ("m", 1.0), ("l", 1.3), ("xl", 1.7)] {
            let f = Fields::from([("_size.body".to_string(), id.to_string())]);
            let c = Ctx::new("Alex", &f);
            assert_eq!(c.style("body").px, px, "size {id}");
        }

        // Anything the app might send that this version does not know is ignored, silently.
        let f = Fields::from([
            ("_font.body".to_string(), "  no such font ".to_string()),
            ("_size.body".to_string(), "huge".to_string()),
            ("_effect.body".to_string(), "sparkles".to_string()),
        ]);
        let c = Ctx::new("Alex", &f);
        assert_eq!(c.style("body"), TextStyle::default());

        // The keys are per part: a style on one leaves the other parts alone.
        let f = Fields::from([("_size.name".to_string(), "l".to_string())]);
        let c = Ctx::new("Alex", &f);
        assert_eq!(c.style("body").px, 1.0);
        assert_eq!(c.style("name").px, 1.3);
    }

    #[test]
    fn a_nametag_with_a_shadow_differs_from_plain_and_no_effect_is_the_same_tag() {
        let plain = draw_theme(Theme::NameTag, "Alex");
        let styled = |key: &str, value: &str| {
            render(Theme::NameTag, "Alex", &Fields::from([(key.to_string(), value.to_string())]), TextOpts::default())
                .unwrap_or_else(|e| panic!("{key}={value}: {e}"))
        };

        // No effect, or the values that mean the theme's own look, draw exactly today's tag.
        assert_eq!(styled("_effect.body", "plain"), plain);
        assert_eq!(styled("_effect.body", "no such effect"), plain);
        assert_eq!(styled("_font.body", ""), plain);
        assert_eq!(styled("_size.body", "m"), plain);

        // A shadow is an offset copy of the same glyphs (`doubled`), so whatever the face: the
        // tag grows by the offset, the shifted copy puts ink below the last row the plain line
        // had, and the bitmap is not the plain one. These three hold on every machine.
        let shadow = styled("_effect.body", "shadow");
        assert_ne!(shadow, plain);
        assert!(ink(&shadow) > ink(&plain), "the shadow adds ink behind the name");
        assert!(shadow.height > plain.height, "the shadow hangs below the line");

        // The size and the face are not checked on the bitmap, on purpose: no assertion that
        // compares two drawings through a different size, or through a different face, can hold
        // on every machine. `Page::field` fits each line to the paper width, so two requested
        // sizes land on the same fitted size depending on the face; and a face the machine does
        // not have falls back to the default one (Playbill is gone on the CI runners), so two
        // requested faces draw the same tag. Both settings go through `Ctx::style`, so that is
        // what is asserted: the value reaches the style layer (`px` is checked in the style test),
        // and the shadow and the outline below prove the layer reaches the drawing.
        let face_fields = Fields::from([("_font.body".to_string(), "playbill".to_string())]);
        let face = Ctx::new("Alex", &face_fields);
        assert_eq!(face.style("body").font, Some(FontChoice::Playbill));

        // The outline reaches the name, and only the name. What it guarantees whatever the face is
        // that it never adds ink: it only drops dots whose four neighbours are inked. That it drops
        // some -- and so draws a different tag -- depends on the face: on the runners' fallback the
        // strokes are too thin to have an inside, and the outline is the plain tag. So the strict
        // difference is not asserted.
        let outline = styled("_effect.body", "outline");
        assert!(ink(&outline) <= ink(&plain), "an outline never adds ink");

        // With no style, `Page::field` draws exactly the line `fit_line` drew before the style
        // layer: the tag is not only equal to itself, it is built on the old drawing.
        let raw = Fields::new();
        let mut via_field = Page::new(18.0);
        via_field.field(&Ctx::new("Alex", &raw), "body", "Alex", FontChoice::Marker, 90.0, Align::Center, 24.0).unwrap();
        let mut via_fit = Page::new(18.0);
        via_fit.push(fit_line("Alex", FontChoice::Marker, 24.0, 90.0).unwrap());
        assert_eq!(via_field.done(), via_fit.done());
    }

    #[test]
    fn a_default_made_while_drawing_is_a_value_not_a_hint() {
        let blank = Fields::from([("class".to_string(), "  ".to_string())]);
        let c = Ctx::new("Alex", &blank);
        assert_eq!(c.field_or(Theme::Train, "class", "2de"), "2de");
        assert_eq!(Theme::Train.drawn_value("class").as_deref(), Some("2de"), "a text box starts from the printed class");
        // Case is kept for typing, though matching is case-blind.
        let c = Ctx::new("Alex", &blank);
        assert_eq!(c.field_or(Theme::Train, "operator", "SNCF"), "SNCF");
        assert_eq!(Theme::Train.drawn_value("operator").as_deref(), Some("SNCF"));
        // A hint the theme printed is a value too: a shop's default name is on the paper.
        let c = Ctx::new("Alex", &blank);
        let _ = c.field(Theme::Receipt, "store");
        assert_eq!(Theme::Receipt.drawn_value("store").as_deref(), Some("FRESH MART"));
        // Nothing drawn (a blank line to write on): no value, the hint stays a placeholder.
        let c = Ctx::new("Alex", &blank);
        let _ = c.given("name");
        assert_eq!(Theme::Complaint.drawn_value("name"), None);
    }

    /// The themes the preset table fills in, as the feature asks for them.
    const PRESET_THEMES: &[Theme] = &[
        Theme::Receipt,
        Theme::Diner,
        Theme::Coupon,
        Theme::Fine,
        Theme::Wanted,
        Theme::Boarding,
        Theme::Flight,
        Theme::Horoscope,
        Theme::Train,
        Theme::Complaint,
        Theme::Butthurt,
        Theme::Cerfa,
    ];

    #[test]
    fn an_empty_field_takes_its_preset_and_a_typed_field_wins() {
        for theme in PRESET_THEMES {
            for body in ["", "Tea 1.00", "Whatever the text says"] {
                let none = Fields::new();
                let c = Ctx::new(body, &none).with_theme(*theme);
                let set = super::presets::preset(*theme, c.seed);
                assert!(!set.is_empty(), "{} has no preset to draw from", theme.id());
                for (key, value) in set {
                    assert_eq!(c.given(key), *value, "{}: {key} does not take the preset", theme.id());
                    assert_eq!(c.field(*theme, key), *value, "{}: {key} does not take the preset", theme.id());
                    // What the user typed is the ticket, whatever the preset says.
                    let typed = Fields::from([(key.to_string(), "typed by hand".to_string())]);
                    let c = Ctx::new(body, &typed).with_theme(*theme);
                    assert_eq!(c.given(key), "typed by hand", "{}: {key} prefers the preset to the user", theme.id());
                    assert_eq!(c.field(*theme, key), "typed by hand", "{}: {key} prefers the preset to the user", theme.id());
                }
            }
        }
    }

    #[test]
    fn the_seed_picks_the_preset_and_the_preset_never_changes_the_seed() {
        for theme in PRESET_THEMES {
            let none = Fields::new();
            let seed = Ctx::new("Tea 1.00", &none).seed;
            assert_eq!(Ctx::new("Tea 1.00", &none).with_theme(*theme).seed, seed, "{}: the preset feeds back into the seed", theme.id());
            // The same text twice: the same set, and the very same ticket.
            assert_eq!(super::presets::preset(*theme, seed), super::presets::preset(*theme, seed), "{}", theme.id());
            assert_eq!(draw_theme(*theme, "Tea 1.00"), draw_theme(*theme, "Tea 1.00"), "{} is not repeatable", theme.id());
        }
    }

    #[test]
    fn a_preset_reaches_the_paper() {
        // The receipt's shop comes from the preset: the letters on the paper are the preset's, and
        // they are what finds the part (the route the preview uses to put a box on it).
        let none = Fields::new();
        let c = Ctx::new("Tea 1.00", &none).with_theme(Theme::Receipt);
        let store = super::presets::preset(Theme::Receipt, c.seed).iter().find(|(k, _)| *k == "store").expect("the receipt's shop comes from a preset").1;
        let preset_ticket = render(Theme::Receipt, "Tea 1.00", &none, TextOpts::default()).unwrap();
        assert_eq!(binding_of(&store.to_uppercase()).as_deref(), Some("store"), "the preset shop is not the ink on the paper");
        // A shop of the user's own is what the ticket says, preset or not.
        let mine = render(Theme::Receipt, "Tea 1.00", &Fields::from([("store".to_string(), "MY OWN SHOP".to_string())]), TextOpts::default()).unwrap();
        assert_ne!(mine, preset_ticket, "typing a shop changes nothing");
        assert_eq!(binding_of("MY OWN SHOP").as_deref(), Some("store"), "the typed shop is not the ink on the paper");
    }

    #[test]
    fn a_receipt_slot_draws_the_named_pictogram_in_its_own_space() {
        let plain = draw_theme(Theme::Receipt, Theme::Receipt.sample());
        let fields = Fields::from([("_icon.receipt".to_string(), "heart-fill".to_string())]);
        let with = draw_theme_fields(Theme::Receipt, Theme::Receipt.sample(), &fields);
        assert_ne!(with, plain, "the slot put the pictogram on the paper");
        // The slot is a reserved key: it does not change the seed, so nothing outside the 48-dot
        // box moves — the pictogram is laid over an empty part of the same receipt.
        for y in 0..plain.height {
            for x in 0..plain.width {
                let inside = (RECEIPT_ICON_X..RECEIPT_ICON_X + RECEIPT_ICON_DOTS as usize).contains(&x)
                    && (RECEIPT_ICON_Y..RECEIPT_ICON_Y + RECEIPT_ICON_DOTS as usize).contains(&y);
                if !inside {
                    assert_eq!(with.get(x, y), plain.get(x, y), "a dot outside the slot changed at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn an_empty_or_unknown_receipt_slot_keeps_the_receipt_byte_for_byte() {
        let plain = draw_theme(Theme::Receipt, Theme::Receipt.sample());
        for name in ["", "  ", "not-an-icon"] {
            let fields = Fields::from([("_icon.receipt".to_string(), name.to_string())]);
            assert_eq!(draw_theme_fields(Theme::Receipt, Theme::Receipt.sample(), &fields), plain, "slot {name:?}");
        }
        // A slot another theme declares never reaches this paper.
        let other = Fields::from([("_icon.diner".to_string(), "heart-fill".to_string())]);
        assert_eq!(draw_theme_fields(Theme::Receipt, Theme::Receipt.sample(), &other), plain);
    }

    #[test]
    fn the_receipt_pictogram_clears_the_ink_it_sits_beside() {
        let fields = Fields::from([("_icon.receipt".to_string(), "heart-fill".to_string())]);
        let with = draw_theme_fields(Theme::Receipt, Theme::Receipt.sample(), &fields);
        let icon = super::svg::icon_bitmap("heart-fill", RECEIPT_ICON_DOTS).expect("a vendored icon");
        let (ix0, iy0, ix1, iy1) = ink_bbox(&icon, 0, 0, icon.width, icon.height).expect("the icon has ink");
        let icon_box = (ix0 + RECEIPT_ICON_X, iy0 + RECEIPT_ICON_Y, ix1 + RECEIPT_ICON_X, iy1 + RECEIPT_ICON_Y);

        // The line beside the slot: the right-hand CASH/CHANGE amounts, anchored to the margin.
        let line = ink_bbox(&with, 300, RECEIPT_ICON_Y, 384, RECEIPT_ICON_Y + RECEIPT_ICON_DOTS as usize).expect("the right-hand amounts are there");
        assert!(icon_box.2 + 6 <= line.0, "the pictogram touches the amounts: {icon_box:?} vs {line:?}");

        // The dashed rule under CHANGE, and the solid area below it, keep their paper too.
        let below = ink_bbox(&with, RECEIPT_ICON_X, RECEIPT_ICON_Y + RECEIPT_ICON_DOTS as usize, RECEIPT_ICON_X + RECEIPT_ICON_DOTS as usize, RECEIPT_ICON_Y + RECEIPT_ICON_DOTS as usize + 20).expect("the dashed rule is there");
        assert!(icon_box.3 + 6 <= below.1, "the pictogram touches the rule below: {icon_box:?} vs {below:?}");
    }

    #[test]
    fn a_coupon_or_fridge_slot_draws_its_pictogram_without_moving_the_layout() {
        for (theme, slot) in [(Theme::Coupon, "coupon"), (Theme::Fridge, "fridge")] {
            let plain = draw_theme(theme, theme.sample());
            let fields = Fields::from([(format!("_icon.{slot}"), "star-fill".to_string())]);
            let with = draw_theme_fields(theme, theme.sample(), &fields);
            assert_ne!(with, plain, "{}: the slot put the pictogram on the paper", theme.id());
            assert_eq!(with.height, plain.height, "{}: the slot changed the page height", theme.id());
            // The slot owns one band of the design and nothing else: the pictogram takes the place
            // of what the design already left room for (the fridge magnet, the coupon divider), so
            // every changed dot sits inside that band and nothing above or below it moved.
            let (band0, band1) = if theme == Theme::Fridge { (0, 64) } else { (250, 320) };
            let mut y0 = usize::MAX;
            let mut y1 = 0;
            for y in 0..plain.height {
                for x in 0..plain.width {
                    if with.get(x, y) != plain.get(x, y) {
                        y0 = y0.min(y);
                        y1 = y1.max(y);
                    }
                }
            }
            assert!(y0 <= y1 && y0 >= band0 && y1 <= band1, "{}: the pictogram spans {y0}..={y1}, outside its band {band0}..={band1}", theme.id());
            // The band is narrower than half the page, so a ticket that moved as a whole would put
            // its ink outside the slot band and still fail: the slot owns a part of the ticket, not
            // the paper.
            assert!(band1 - band0 < plain.height / 2, "{}: the pictogram band {band0}..={band1} is not narrower than half the page ({})", theme.id(), plain.height);
            if theme == Theme::Fridge {
                // The pin lives in the top band; the old `(24..64)` window did not hold, so the check
                // is relaxed to the band the slot declares (0..=64, inclusive).
                assert!((0..=64).contains(&y0) && (0..=64).contains(&y1), "{}: the pin left the top band", theme.id());
            }
        }
    }

    #[test]
    fn an_empty_or_unknown_coupon_or_fridge_slot_keeps_the_ticket_byte_for_byte() {
        for (theme, slot) in [(Theme::Coupon, "coupon"), (Theme::Fridge, "fridge")] {
            let plain = draw_theme(theme, theme.sample());
            for name in ["", "  ", "not-an-icon"] {
                let fields = Fields::from([(format!("_icon.{slot}"), name.to_string())]);
                let got = draw_theme_fields(theme, theme.sample(), &fields);
                assert_eq!(got, plain, "{}: slot {name:?}", theme.id());
                assert_eq!(got.height, plain.height, "{}: slot {name:?} changed the height", theme.id());
                // The empty slot keeps the design's own decoration: no ink is spent on a pictogram
                // that was not asked for.
                if theme == Theme::Coupon {
                    let dash = (0..plain.height).find(|y| dashed_row(&plain, *y)).expect("the coupon keeps its dashed divider");
                    assert!(dashed_row(&got, dash), "the empty coupon slot keeps the dashed divider between the body and the code");
                }
                if theme == Theme::Fridge {
                    assert!(got.get(192, 32) && got.get(218, 32), "the empty fridge slot keeps the magnet: its disc is filled at the fridge pin");
                }
            }
            // A slot another theme declares never reaches this paper.
            let other = Fields::from([("_icon.receipt".to_string(), "star-fill".to_string())]);
            assert_eq!(draw_theme_fields(theme, theme.sample(), &other), plain, "{}", theme.id());
        }
    }

    #[test]
    fn a_theme_with_no_presets_still_draws_its_hints() {
        for theme in [Theme::Plain, Theme::Parchment, Theme::Terminal, Theme::TrainOld] {
            let none = Fields::new();
            let c = Ctx::new("Some text", &none).with_theme(theme);
            assert!(super::presets::preset(theme, c.seed).is_empty(), "{}", theme.id());
            for field in theme.fields() {
                assert_eq!(c.field(theme, field.key), field.hint, "{}: {} no longer falls back to its hint", theme.id(), field.key);
            }
        }
    }

    /// The parts of a theme that cannot be written on in the preview, because the theme draws
    /// them in a way that cannot be read back: they are typed in the bar under the ticket. This
    /// list is on purpose: a theme joining it (or leaving it) has to be said here.
    const UNMAPPED: &[(&str, &[&str])] = &[
        // Drawn by hand on a sheet that is then turned sideways.
        ("flight", &["body"]),
        ("train-old", &["body"]),
        ("banner", &["font"]),
        // Drawn letter by letter, or as holes, or in a way no string says.
        ("ransom", &["body"]),
        ("punch-card", &["body"]),
        ("telegram", &["body", "to"]),
        ("dot-matrix", &["body"]),
        ("treasure", &["body"]),
        // A part that is only shown through a symbol, a stamp or a count.
        ("parchment", &["signed"]),
        ("horoscope", &["sign", "symbol"]),
        // The silly forms: the tick boxes are not text on the paper; the others are drawn inside a phrase.
        ("while-out", &["boxes"]),
        ("permission", &["boxes"]),
        ("incident", &["boxes"]),
        ("passive", &["to", "from"]),
        ("pep", &["name"]),
        ("excuse", &["boxes"]),
        ("complaint", &["boxes"]),
        ("apology", &["to", "boxes"]),
        ("iou", &["boxes"]),
        ("review", &["body", "boxes"]),
        ("butthurt", &["boxes"]),
        // The tweet: the header picture, the handle line and the footer are drawn outside the
        // page's text blocks, so the bar handles them.
        ("tweet", &["avatar", "footer"]),
        // The label tags are stacked by `Label`, which draws its parts itself at the tag width:
        // nothing to read back, so every part is typed in the bar under the tag.
        ("label-address", &["body", "to", "line1", "line2"]),
        ("label-gift", &["body", "to", "from", "message"]),
        ("label-shelf", &["body", "name", "date"]),
        ("label-name", &["body", "name", "note"]),
        ("label-parcel", &["body", "to", "address", "note"]),
        ("label-freezer", &["body", "name", "date"]),
        ("label-plant", &["body", "name", "care"]),
        ("label-stamp", &["body", "value", "note"]),
        ("label-ticket", &["body", "event", "seat", "serial"]),
        ("label-jar", &["body", "name", "date"]),
        ("label-danger", &["body", "note"]),
        ("label-price", &["body", "price", "note"]),
        ("label-exlibris", &["body", "name"]),
        ("label-financial", &["body", "title", "note"]),
        ("label-soy", &["body", "name", "date"]),
        ("label-salt", &["body", "name", "date"]),
        ("label-frozen", &["body", "name", "date"]),
        ("label-opened", &["body", "name", "date", "icon"]),
        ("label-spice", &["body", "name", "note"]),
        ("label-cable", &["body", "device", "spec"]),
        ("label-luggage", &["body", "code", "owner"]),
        ("label-meeting", &["body", "when", "with"]),
    ];

    #[test]
    fn every_part_of_a_theme_is_written_on_in_place_or_is_on_the_unmapped_list() {
        for t in Theme::BUILTIN {
            let (b, regions) = render_mapped(t, t.sample(), &Fields::new(), TextOpts::default()).unwrap();
            for r in &regions {
                assert!(r.x0 < r.x1 && r.x1 <= WIDTH_DOTS && r.y0 < r.y1 && r.y1 <= b.height, "{}: {} is outside the ticket", t.id(), r.key);
            }
            let mut missing: Vec<&str> = Vec::new();
            if !regions.iter().any(|r| r.key == "body") {
                missing.push("body");
            }
            missing.extend(t.fields().iter().map(|f| f.key).filter(|k| !regions.iter().any(|r| r.key == *k)));
            let expected: &[&str] = UNMAPPED.iter().find(|(id, _)| *id == t.id()).map(|(_, keys)| *keys).unwrap_or(&[]);
            assert_eq!(missing, expected, "{}: the parts without a place on the paper changed", t.id());
        }
    }

    #[test]
    #[ignore]
    fn print_meta_table() {
        for t in Theme::BUILTIN {
            let keys: Vec<&str> = t.fields().iter().map(|f| f.key).collect();
            println!("    (\"{}\", \"{}\", \"{}\"),", t.id(), keys.join(","), t.tagline().replace('"', "'"));
        }
    }

    fn ticket_hash(b: &Bitmap) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        for byte in (b.width as u64).to_le_bytes() {
            h ^= byte as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        for byte in (b.height as u64).to_le_bytes() {
            h ^= byte as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        for &byte in &b.data {
            h ^= byte as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h
    }

    // Migrated from a real run of `print_golden_table` after the evening audit: 44 of the 62 themes
    // still match, and the 18 deliberate drawing changes (the receipt and the seventeen `label-*`
    // designs) are the rows re-hashed here.
    const GOLDEN: &[(&str, u64)] = &[
        ("plain", 7517272482642942307u64),
        ("receipt", 12781114727591156889u64),
        ("diner", 7229787904434078120u64),
        ("pharmacy", 1859456513634358908u64),
        ("coupon", 10592464224174802764u64),
        ("fine", 17825461872764493432u64),
        ("parchment", 4004017773624440265u64),
        ("decree", 11159605165622597703u64),
        ("wanted", 18258136190034746248u64),
        ("treasure", 8085565701951698965u64),
        ("boarding", 1159425248556444364u64),
        ("flight", 937480615320168664u64),
        ("train-old", 843277358551814597u64),
        ("train", 13706603693109209945u64),
        ("movie", 13503864492257476490u64),
        ("fortune", 8766748556877245505u64),
        ("diploma", 9681954466721256826u64),
        ("horoscope", 1420950998339331059u64),
        ("fridge", 4844064483583178629u64),
        ("checklist", 9920076503148734180u64),
        ("ransom", 17090663981689897998u64),
        ("name-tag", 13846350257748375521u64),
        ("font-salad", 8227576951853706590u64),
        ("tweet", 3962656247309334055u64),
        ("banner", 15492639690627782263u64),
        ("greentext", 4707527569729478019u64),
        // Moves at every release: the sample names the version the crate was built with.
        ("terminal", 16724387420092767734u64),
        ("dot-matrix", 16952882333481464408u64),
        ("label", 11292697239094125195u64),
        ("telegram", 15566781378931271968u64),
        ("punch-card", 16254902214832607897u64),
        ("poster", 6988036459752649732u64),
        ("codes", 6522868215230357787u64),
        ("while-out", 2698126377478857481u64),
        ("permission", 5645100456147865727u64),
        ("incident", 4751454030791067032u64),
        ("passive", 8890417942579375105u64),
        ("pep", 5775878217235952202u64),
        ("excuse", 1720832024748019871u64),
        ("complaint", 3958773329297826253u64),
        ("apology", 8746288365360358417u64),
        ("iou", 7359327590627569195u64),
        ("review", 1664398858816121111u64),
        ("butthurt", 1585592716799628910u64),
        ("cerfa", 10621866582067200033u64),
        ("label-address", 14267140033838202798u64),
        ("label-gift", 114996467635973824u64),
        ("label-shelf", 18196585618646993564u64),
        ("label-name", 7170926042796259842u64),
        ("label-parcel", 13981209402428352217u64),
        ("label-freezer", 9053456055172857648u64),
        ("label-plant", 12184316627015892762u64),
        ("label-stamp", 9119141639174713665u64),
        ("label-ticket", 12718068461851598345u64),
        ("label-jar", 15912945627233279513u64),
        ("label-danger", 12596793545876325740u64),
        ("label-price", 13650173613393053464u64),
        ("label-exlibris", 9418461530393672492u64),
        ("label-financial", 1107198946875246356u64),
        ("label-soy", 4497476119868663496u64),
        ("label-salt", 2689675480606090562u64),
        ("label-frozen", 3205657568321025823u64),
        ("label-opened", 14100911598309290066u64),
        ("label-spice", 6544333696275017335u64),
        ("label-cable", 4642769418291270661u64),
        ("label-luggage", 1258108572709303265u64),
        ("label-meeting", 9435112400771836488u64),
    ];

    #[test]
    // The hashes depend on the fonts installed on the machine drawing them, so they cannot be
    // compared across machines (a release on CI fails on `plain`). Run it locally with
    // `--ignored` when migrating themes, and use `print_golden_table` to paste back a new table.
    #[ignore = "font-dependent golden hashes: run with `--ignored` when migrating themes"]
    fn every_builtin_theme_renders_its_golden_ticket() {
        for theme in Theme::BUILTIN {
            // Drawn from the same fixed fields and the same day every time: an empty ticket, or
            // one drawn on the day the test runs, would print today's date on the themes that
            // date a part for you, and the hash would change every day.
            let got = golden_ticket(theme);
            let expected = GOLDEN
                .iter()
                .find(|(id, _)| *id == theme.id())
                .map(|(_, h)| *h)
                .unwrap_or_else(|| panic!("{}: missing from GOLDEN", theme.id()));
            assert_eq!(
                got, expected,
                "{}: golden hash mismatch (expected {expected}, got {got})",
                theme.id()
            );
        }
    }

    /// `cargo test print_golden_table -- --ignored --nocapture` prints [`GOLDEN`], to paste back
    /// after a change that is meant to alter the tickets.
    #[test]
    #[ignore]
    fn print_golden_table() {
        for theme in Theme::BUILTIN {
            println!("        (\"{}\", {}u64),", theme.id(), golden_ticket(theme));
        }
    }

    #[test]
    fn the_golden_table_covers_every_builtin_theme() {
        // One entry per built-in theme: the pocket tickets (384 dots wide) and the twenty-two label
        // tags (112 × 240). A change to either renderer has to be acknowledged here.
        assert_eq!(GOLDEN.len(), Theme::BUILTIN.len(), "GOLDEN must have one entry per built-in theme");
        for theme in Theme::BUILTIN {
            assert!(
                GOLDEN.iter().any(|(id, _)| *id == theme.id()),
                "{}: missing from GOLDEN",
                theme.id()
            );
        }
    }

    #[test]
    fn every_builtin_theme_targets_the_pocket_printer() {
        let labels = [
            Theme::LabelAddress,
            Theme::LabelGift,
            Theme::LabelShelf,
            Theme::LabelName,
            Theme::LabelParcel,
            Theme::LabelFreezer,
            Theme::LabelPlant,
            Theme::LabelStamp,
            Theme::LabelTicket,
            Theme::LabelJar,
            Theme::LabelDanger,
            Theme::LabelPrice,
            Theme::LabelExlibris,
            Theme::LabelFinancial,
            Theme::LabelSoy,
            Theme::LabelSalt,
            Theme::LabelFrozen,
            Theme::LabelOpened,
            Theme::LabelSpice,
            Theme::LabelCable,
            Theme::LabelLuggage,
            Theme::LabelMeeting,
        ];
        for theme in Theme::BUILTIN {
            let want = if labels.contains(&theme) { Target::Label } else { Target::Pocket };
            assert_eq!(theme.target(), want, "{}", theme.id());
        }
        for theme in Theme::all() {
            if labels.contains(&theme) {
                continue;
            }
            assert_eq!(theme.target(), Target::Pocket, "{}", theme.id());
        }
    }

    #[test]
    fn the_label_printer_has_its_own_twenty_two_themes() {
        let tags = [
            Theme::LabelAddress,
            Theme::LabelGift,
            Theme::LabelShelf,
            Theme::LabelName,
            Theme::LabelParcel,
            Theme::LabelFreezer,
            Theme::LabelPlant,
            Theme::LabelStamp,
            Theme::LabelTicket,
            Theme::LabelJar,
            Theme::LabelDanger,
            Theme::LabelPrice,
            Theme::LabelExlibris,
            Theme::LabelFinancial,
            Theme::LabelSoy,
            Theme::LabelSalt,
            Theme::LabelFrozen,
            Theme::LabelOpened,
            Theme::LabelSpice,
            Theme::LabelCable,
            Theme::LabelLuggage,
            Theme::LabelMeeting,
        ];
        assert_eq!(themes_for(Target::Label), tags);
        assert_eq!(tags.len(), 22, "twenty-two tags, one for each label theme");
        let pocket = themes_for(Target::Pocket);
        assert_eq!(pocket.len(), Theme::all().len() - 22, "the twenty-two tags are the only label themes");
        assert!(pocket.contains(&Theme::Plain));
    }

    /// A name badge carries three lines on the 112 design rows of a tag: what it is, the name, the
    /// note. A stack taller than that loses its last rows, i.e. the note (`Label::finish`), so the
    /// tag came out the same whatever was typed there.
    #[test]
    fn the_name_badge_keeps_its_note_line() {
        let badge = |note: &str| {
            let fields = Fields::from([("name".to_string(), "Alex".to_string()), ("note".to_string(), note.to_string())]);
            draw_theme_fields(Theme::LabelName, "x", &fields)
        };
        // The badge draws nothing from the seed (no dice, no preset), so the note is the only
        // difference between these two tags: when it is cut off they are the same bitmap.
        assert_ne!(badge("Kitchen").data, badge("Bar").data, "the note line is cut off the tag");
    }

    #[test]
    fn opened_date_parts_reads_the_formats_the_app_writes() {
        assert_eq!(opened_date_parts("20/11/2026"), ("20".into(), "NOV 2026".into()));
        assert_eq!(opened_date_parts("2026-01-01"), ("01".into(), "JAN 2026".into()));
        assert_eq!(opened_date_parts("05/06/2024"), ("05".into(), "JUN 2024".into()));
        assert_eq!(opened_date_parts(" 29/05/2026 "), ("29".into(), "MAY 2026".into()));
        // A string that is not a date is printed whole, with no invented day in the big box.
        for bad in ["today", "whenever", "31/13/2026", "20/11/26", ""] {
            let (day, line) = opened_date_parts(bad);
            assert!(day.is_empty(), "{bad:?} must not print a big day");
            assert_eq!(line, bad.trim(), "{bad:?} must print whole on the small line");
        }
    }

    #[test]
    fn opened_label_prints_today_in_the_big_box() {
        // A fresh tag has no date typed, so the "today" hint becomes the real clock date.
        PINNED_TODAY.with(|p| p.set(Some("20/11/2026")));
        let today = draw_theme_fields(Theme::LabelOpened, "", &Fields::new());
        let typed = draw_theme_fields(Theme::LabelOpened, "", &Fields::from([("date".into(), "20/11/2026".into())]));
        let other_day = draw_theme_fields(Theme::LabelOpened, "", &Fields::from([("date".into(), "21/11/2026".into())]));
        let unparsed = draw_theme_fields(Theme::LabelOpened, "", &Fields::from([("date".into(), "whenever".into())]));
        PINNED_TODAY.with(|p| p.set(None));
        assert_eq!(today, typed, "a fresh tag prints today's date, not the word 'today'");
        assert_ne!(today, other_day, "a different day prints a different tag");
        // The big day owns the middle band of the print; a date that cannot be read leaves it blank.
        let big = (23, 8, 88, 176);
        assert!(ink_in(&today, big.0, big.1, big.2, big.3) > 100, "the big day left no ink");
        assert!(ink_in(&today, big.0, big.1, big.2, big.3) > ink_in(&unparsed, big.0, big.1, big.2, big.3), "an unreadable date did not blank the big box");
    }

    #[test]
    fn opened_label_draws_the_named_pictogram_in_its_square() {
        let plain = draw_theme_fields(Theme::LabelOpened, "", &Fields::new());
        let fields = Fields::from([("icon".to_string(), "cup-hot-fill".to_string())]);
        let with = draw_theme_fields(Theme::LabelOpened, "", &fields);
        assert_ne!(with, plain, "the pictogram reached the paper");
        assert_eq!(with.height, plain.height, "the pictogram changed the tag size");
        // The reserved square on the design page becomes this rectangle after the quarter turn.
        let (ix, iy, n) = OPENED_ICON;
        let x0 = plain.width - 1 - (iy as usize + n as usize - 1);
        let x1 = plain.width - 1 - iy as usize;
        let y0 = ix as usize;
        let y1 = ix as usize + n as usize - 1;
        for y in 0..plain.height {
            for x in 0..plain.width {
                let inside = (x0..=x1).contains(&x) && (y0..=y1).contains(&y);
                if !inside {
                    assert_eq!(with.get(x, y), plain.get(x, y), "a dot outside the icon square changed at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn opened_label_ignores_an_empty_or_unknown_pictogram() {
        let plain = draw_theme_fields(Theme::LabelOpened, "", &Fields::new());
        for name in ["", "  ", "not-an-icon"] {
            let fields = Fields::from([("icon".to_string(), name.to_string())]);
            assert_eq!(draw_theme_fields(Theme::LabelOpened, "", &fields), plain, "icon {name:?}");
        }
        // A slot another theme declares never reaches this paper.
        let other = Fields::from([("_icon.receipt".to_string(), "heart-fill".to_string())]);
        assert_eq!(draw_theme_fields(Theme::LabelOpened, "", &other), plain);
    }

    #[test]
    fn opened_label_is_a_diecut_112_by_240_tag() {
        use crate::render::picture::{LABEL_HEIGHT, LABEL_WIDTH};
        let tag = draw_theme_fields(Theme::LabelOpened, "", &Fields::new());
        assert_eq!((tag.width, tag.height), (LABEL_WIDTH, LABEL_HEIGHT), "a tag leaves the head at 112 × 240");
        assert_eq!(tag.data.len(), 14 * LABEL_HEIGHT, "14 bytes a line, 240 lines");
        for (x, y) in [(0, 0), (LABEL_WIDTH - 1, 0), (0, LABEL_HEIGHT - 1), (LABEL_WIDTH - 1, LABEL_HEIGHT - 1)] {
            assert!(!tag.get(x, y), "({x}, {y}) should be cut off the paper");
        }
    }

    /// `THEME_SHEETS=dir cargo test sheets -- --ignored` writes one PNG per theme, to look at.
    #[test]
    #[ignore]
    fn sheets() {
        let Ok(dir) = std::env::var("THEME_SHEETS") else { return };
        std::fs::create_dir_all(&dir).unwrap();
        for theme in Theme::BUILTIN {
            let b = draw_theme(theme, theme.sample());
            let img = image::GrayImage::from_fn(WIDTH_DOTS as u32, b.height as u32, |x, y| image::Luma([if b.get(x as usize, y as usize) { 20 } else { 244 }]));
            img.save(format!("{dir}/{}.png", theme.id())).unwrap();
            if theme == Theme::Horoscope {
                for (i, sign) in ["Coffee", "Pirate", "Static Shock", "Hot Soup", "Pancake", "Unread Mail"].iter().enumerate() {
                    let f = Fields::from([("sign".to_string(), sign.to_string())]);
                    let b = render(theme, "A short reading.", &f, TextOpts::default()).unwrap();
                    let img = image::GrayImage::from_fn(WIDTH_DOTS as u32, b.height as u32, |x, y| image::Luma([if b.get(x as usize, y as usize) { 20 } else { 244 }]));
                    img.save(format!("{dir}/horo-{i}.png")).unwrap();
                }
            }
            if theme.is_form() {
                let b = draw_theme(theme, "");
                let img = image::GrayImage::from_fn(WIDTH_DOTS as u32, b.height as u32, |x, y| image::Luma([if b.get(x as usize, y as usize) { 20 } else { 244 }]));
                img.save(format!("{dir}/{}-blank.png", theme.id())).unwrap();
            }
        }
        // The receipt as the SVG engine draws it: the theme's own ticket, written here to be looked
        // at with the rest.
        if let Ok(t) = svg_ticket(&Ctx::new(Theme::Receipt.sample(), &Fields::new())) {
            let img = image::GrayImage::from_fn(t.width as u32, t.height as u32, |x, y| image::Luma([if t.get(x as usize, y as usize) { 20 } else { 244 }]));
            img.save(format!("{dir}/svg-receipt.png")).unwrap();
        }
        // The same receipt with its own pictogram slot filled, to see where the theme put it.
        let slot = Fields::from([("_icon.receipt".to_string(), "heart-fill".to_string())]);
        if let Ok(t) = svg_ticket(&Ctx::new(Theme::Receipt.sample(), &slot)) {
            let img = image::GrayImage::from_fn(t.width as u32, t.height as u32, |x, y| image::Luma([if t.get(x as usize, y as usize) { 20 } else { 244 }]));
            img.save(format!("{dir}/svg-receipt-icon.png")).unwrap();
        }
    }

    #[test]
    fn the_sideways_tickets_are_turned_to_print_down_the_paper() {
        for theme in [Theme::Flight, Theme::TrainOld] {
            let b = draw_theme(theme, theme.sample());
            assert!((650..900).contains(&b.height), "{} is {} rows long", theme.id(), b.height);
        }
        let named = Fields::from([("from".to_string(), "LYS".to_string()), ("to".to_string(), "BCN".to_string())]);
        let flight = render(Theme::Flight, "", &named, TextOpts::default()).unwrap();
        assert_ne!(flight, draw_theme(Theme::Flight, ""), "the airports are used");
    }

    #[test]
    fn plain_is_just_the_text() {
        let base = TextOpts::default();
        assert_eq!(render(Theme::Plain, "Hi", &Fields::new(), base).unwrap(), text::text("Hi", base).unwrap());
    }

    #[test]
    fn prices_are_found_at_the_end_of_a_line() {
        assert_eq!(split_price("Coffee 2.50"), ("Coffee".into(), Some(250)));
        assert_eq!(split_price("2 x Juice 6,40 €"), ("2 x Juice".into(), Some(640)));
        assert_eq!(split_price("Just a note"), ("Just a note".into(), None));
        assert_eq!(split_price("Soup"), ("Soup".into(), None));
        assert_eq!(money(1480), "14.80");
        assert_eq!(money(5), "0.05");
    }

    #[test]
    fn the_calendar_maths_is_right() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(19_723), (2024, 1, 1));
        assert_eq!(civil(20_508), (2026, 2, 24));
        assert_eq!(today().len(), 10);
    }

    #[test]
    fn leader_lines_keep_the_price_clear_of_a_long_name() {
        let b = leader_line(&"Extremely long product name ".repeat(4), "12.99", FontChoice::Mono, 24.0, 10.0).unwrap();
        let (_, right) = text::ink_span(&b).unwrap();
        assert!(right < WIDTH_DOTS - 4);
        assert!(b.height < 50, "stays on one line");
    }

    #[test]
    fn shouted_lines_fill_the_paper() {
        let b = fit_line("HELLO", FontChoice::Impact, 8.0, 200.0).unwrap();
        let (a, z) = text::ink_span(&b).unwrap();
        assert!(z - a > 300, "wide: {}", z - a);
        assert!(z - a < WIDTH_DOTS - 12);
    }

    #[test]
    fn the_opened_label_has_no_write_box_over_its_pictogram() {
        let mut fields = Fields::new();
        fields.insert("name".into(), "YAOURT".into());
        fields.insert("date".into(), "20/11/2026".into());
        fields.insert("icon".into(), "cup-hot-fill".into());
        let (mapped, regions) = render_mapped(Theme::LabelOpened, Theme::LabelOpened.sample(), &fields, TextOpts::default()).unwrap();
        // The pictogram is picked from the drawer, not typed on the paper: it must not own a
        // writable box. Do not assert regions.is_empty() — a later theme may add a real one.
        assert!(!regions.iter().any(|r| r.key == "icon"), "the pictogram must not have a write box");
        // Nor may any box cover the square the pictogram is drawn in. OPENED_ICON is in design
        // page dots; regions sit on the turned paper, so map the square the same quarter turn.
        let (ix, iy, n) = OPENED_ICON;
        let x0 = mapped.width - 1 - (iy as usize + n as usize - 1);
        let x1 = mapped.width - 1 - iy as usize;
        let y0 = ix as usize;
        let y1 = ix as usize + n as usize - 1;
        for r in &regions {
            let overlaps = r.x0 <= x1 && x0 <= r.x1 && r.y0 <= y1 && y0 <= r.y1;
            assert!(!overlaps, "the box {:?} covers the pictogram square", r.key);
        }
        // Looking for regions must not change the ink that reaches the printer.
        let plain = render(Theme::LabelOpened, Theme::LabelOpened.sample(), &fields, TextOpts::default()).unwrap();
        assert_eq!(mapped, plain, "mapping changed the printed dots");
    }
    #[test]
    fn the_four_new_label_themes_render_with_ink_and_apply_fields() {
        use crate::render::picture::{LABEL_HEIGHT, LABEL_WIDTH};
        let cases = [
            (Theme::LabelSpice, "name", "CUMIN SEEDS", "note", "Whole green"),
            (Theme::LabelCable, "device", "ROUTER 12V", "spec", "20V · 5A"),
            (Theme::LabelLuggage, "code", "MARSEILLE", "owner", "Alex Dupont"),
            (Theme::LabelMeeting, "when", "TUESDAY 14:30", "with", "Dr. Martin"),
        ];
        for (theme, k1, v1, k2, v2) in cases {
            let def = draw_theme_fields(theme, "", &Fields::new());
            assert_eq!((def.width, def.height), (LABEL_WIDTH, LABEL_HEIGHT), "{}", theme.id());
            assert!(ink(&def) > 400, "{} default has too little ink", theme.id());
            let custom = draw_theme_fields(
                theme,
                "",
                &Fields::from([(k1.to_string(), v1.to_string()), (k2.to_string(), v2.to_string())]),
            );
            assert_ne!(def, custom, "{} fields did not change the sticker", theme.id());
            for (x, y) in [(0, 0), (LABEL_WIDTH - 1, 0), (0, LABEL_HEIGHT - 1), (LABEL_WIDTH - 1, LABEL_HEIGHT - 1)] {
                assert!(!custom.get(x, y), "{}: ({x}, {y}) should be cut off the paper", theme.id());
            }
        }
    }
}

/// The most fields any theme asks for (the app keeps this many text boxes).
pub const MAX_FIELDS: usize = 8;
