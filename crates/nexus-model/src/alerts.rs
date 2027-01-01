//! Alerts raised by the model for live events (toasts, the alert feed, text-to-speech).

use nexus_journal::Timestamp;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Priority {
    Low,
    Normal,
    High,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlertKind {
    Exploration,
    Exobiology,
    Navigation,
    Trade,
    Mining,
    Missions,
    Combat,
    Carrier,
    Colonisation,
    Engineering,
    Commander,
    System,
}

impl AlertKind {
    pub fn label(self) -> &'static str {
        match self {
            AlertKind::Exploration => "Exploration",
            AlertKind::Exobiology => "Exobiology",
            AlertKind::Navigation => "Navigation",
            AlertKind::Trade => "Trade",
            AlertKind::Mining => "Mining",
            AlertKind::Missions => "Missions",
            AlertKind::Combat => "Combat",
            AlertKind::Carrier => "Carrier",
            AlertKind::Colonisation => "Colonisation",
            AlertKind::Engineering => "Engineering",
            AlertKind::Commander => "Commander",
            AlertKind::System => "System",
        }
    }
}

/// What an alert is about, fixed whatever its words: Settings › Voice › Speak these switches speech by it. Each has one
/// row in [`TOPICS`]; its key is what settings.json keeps, so a key never changes once released.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Topic {
    NotableWorld,
    LifeGiant,
    HighValue,
    BodiesFound,
    SystemScanned,
    CodexEntry,
    BioSignals,
    BioGenera,
    FirstSample,
    LaterSample,
    Analysed,
    CourseSet,
    Arrived,
    StarAhead,
    NotScoopable,
    FuelLow,
    Docking,
    DockingStatus,
    LandingStatus,
    CruiseStatus,
    NextCopied,
    RouteReady,
    /// The surface compass's call changed (raised by the app from Status.json, not the journal). Off until switched on.
    CompassCall,
    HullCritical,
    Destroyed,
    BeingInterdicted,
    Interdicted,
    Overheating,
    /// Bounties and bonds aboard reach twice the rebuy while a community goal runs.
    CgVouchers,
    Motherlode,
    RichAsteroid,
    MiningSite,
    MassacreDone,
    ObjectiveDone,
    /// A community goal ends within the hour with what it counts still aboard (raised by the app's clock).
    CgEnding,
    /// Arriving within a jump of a community goal's reward still to collect.
    CgReward,
    CarrierJump,
    PriceAlert,
    Promotion,
    /// The whole EDDN stream fell silent, or came back (raised by the app, not the journal).
    EddnQuiet,
    /// Not raised from the journal (a sample in a screenshot run): follows Speak from priority alone.
    Other,
}

/// A topic's row in Settings › Voice › Speak these.
#[derive(Debug, Clone, Copy)]
pub struct TopicInfo {
    pub topic: Topic,
    /// Kept in settings.json: `group.what`, never changed once released.
    pub key: &'static str,
    /// The group it's listed under (its alerts' kind).
    pub kind: AlertKind,
    /// The row's name.
    pub name: &'static str,
    /// What it announces, in plain words, with an example of what is said.
    pub says: &'static str,
    /// The priorities its alerts have, lowest first (the same twice when it has one).
    pub priority: (Priority, Priority),
    /// Its alerts have words to speak. Those that don't (shown on screen only) aren't listed in Speak these.
    pub spoken: bool,
    /// Spoken unless the commander switched it off. Every topic that came before the list is, so that no one's voice
    /// changed when it came; the surface compass's calls start off.
    pub default: bool,
}

const fn t(topic: Topic, key: &'static str, kind: AlertKind, name: &'static str, says: &'static str, priority: (Priority, Priority), spoken: bool) -> TopicInfo {
    TopicInfo { topic, key, kind, name, says, priority, spoken, default: true }
}

use AlertKind as K;
use Priority::{Critical, High, Low, Normal};

/// Every topic, in the order Settings lists them: by group, then as a commander meets them.
pub const TOPICS: &[TopicInfo] = &[
    t(Topic::NotableWorld, "exploration.notable_world", K::Exploration, "Earth-like, water and ammonia worlds, terraformables", "A scan finds one of these, whatever it's worth: \u{201c}Earth-like world, High value. Worth about 3.2 million credits when mapped.\u{201d}", (High, High), true),
    t(Topic::LifeGiant, "exploration.life_giant", K::Exploration, "Gas giants with life", "A scan finds a gas giant with water- or ammonia-based life; most are worth little: \u{201c}Gas giant with life. Worth about 13 thousand credits when mapped.\u{201d}", (High, High), true),
    t(Topic::HighValue, "exploration.high_value", K::Exploration, "Bodies over High-value body", "A scan finds a body worth at least Settings › Exploration › High-value body when mapped, of any kind: \u{201c}High value. Worth about 1.4 million credits when mapped.\u{201d}", (High, High), true),
    t(Topic::BodiesFound, "exploration.bodies_found", K::Exploration, "Discovery scan", "How many bodies the discovery scan found: \u{201c}Discovery scan: 31 bodies.\u{201d}", (Low, Low), true),
    t(Topic::SystemScanned, "exploration.system_scanned", K::Exploration, "System scan complete", "", (Low, Low), false),
    t(Topic::CodexEntry, "exploration.codex_entry", K::Exploration, "New codex entry", "", (Normal, Normal), false),
    t(Topic::BioSignals, "exobiology.signals", K::Exobiology, "Biological signals found", "The FSS finds life on a planet, with what it's likely worth: \u{201c}3 biological signals on A 1. Likely worth 12 million credits.\u{201d}", (Normal, High), true),
    t(Topic::BioGenera, "exobiology.genera", K::Exobiology, "Genera mapped", "Mapping a planet names its genera: \u{201c}3 genera mapped. Worth about 12 million credits.\u{201d}", (Normal, High), true),
    t(Topic::FirstSample, "exobiology.first_sample", K::Exobiology, "First sample: how far to move", "After a species' first sample, how far away the next must be: \u{201c}Sample one logged. Move 150 metres.\u{201d}", (Normal, Normal), true),
    t(Topic::LaterSample, "exobiology.later_sample", K::Exobiology, "Second sample", "", (Low, Low), false),
    t(Topic::Analysed, "exobiology.analysed", K::Exobiology, "Analysis complete", "A species' third sample, with what it pays: \u{201c}Analysis complete. Stratum Tectonicas. 19 million credits.\u{201d}", (High, High), true),
    t(Topic::CourseSet, "navigation.course_set", K::Navigation, "Set course to a system", "When you select a destination in the galaxy map, hear the system name. “Set course to Lave.”", (Normal, Normal), true),
    t(Topic::Arrived, "navigation.arrived", K::Navigation, "Arriving at a system", "At jump start, hear the destination, a note if the star is scoopable and the jumps left on your route. “Arriving at Lave. This system has a scoopable star. This is the final jump.”", (Low, Low), true),
    t(Topic::StarAhead, "navigation.star_ahead", K::Navigation, "Neutron star, black hole or white dwarf next", "Once per jump, as soon as the star is known during charging or at jump start. “Caution. Neutron star ahead.”", (Normal, Normal), true),
    t(Topic::NotScoopable, "navigation.not_scoopable", K::Navigation, "Next star can't be scooped", "As the hyperdrive charges, if the target is known. “Warning. Next star is not scoopable.”", (High, High), true),
    t(Topic::FuelLow, "navigation.fuel_low", K::Navigation, "Fuel low", "When the game reports low fuel during a jump, wait until you arrive. “Warning. Fuel low.”", (High, High), true),
    TopicInfo { default: false, ..t(Topic::Docking, "navigation.docking", K::Navigation, "Docking granted or denied", "Assigned pad or reason for refusal. Off by default.", (Normal, Normal), true) },
    TopicInfo { default: false, ..t(Topic::DockingStatus, "navigation.docking_status", K::Navigation, "Docking and departure", "Request, cancellation, timeout, docking and undocking. Off by default.", (Normal, Normal), true) },
    TopicInfo { default: false, ..t(Topic::LandingStatus, "navigation.landing_status", K::Navigation, "Planetary landing and liftoff", "Touchdown and liftoff in your ship. Off by default.", (Normal, Normal), true) },
    TopicInfo { default: false, ..t(Topic::CruiseStatus, "navigation.cruise_status", K::Navigation, "Supercruise", "Entering and leaving supercruise. Off by default.", (Normal, Normal), true) },
    t(Topic::NextCopied, "navigation.next_copied", K::Navigation, "Next system copied", "", (Low, Low), false),
    t(Topic::RouteReady, "navigation.route_ready", K::Navigation, "Route ready", "", (Low, Low), false),
    TopicInfo { default: false, ..t(Topic::CompassCall, "navigation.compass_call", K::Navigation, "Surface compass calls", "Each new call of the surface compass while it guides you to a place on a body (Navigation › Surface): \u{201c}Hold level. Nose down in 10 seconds.\u{201d} \u{201c}Steeper. Aim 30 degrees down.\u{201d} Off until you switch it on.", (Normal, Normal), true) },
    t(Topic::HullCritical, "combat.hull_critical", K::Combat, "Hull critical", "The hull falls to a critical level: \u{201c}Warning. Hull integrity critical.\u{201d}", (Critical, Critical), true),
    t(Topic::BeingInterdicted, "combat.being_interdicted", K::Combat, "Interdiction attempt", "Someone starts to pull you out of supercruise: \u{201c}Interdiction attempt.\u{201d}", (High, High), true),
    t(Topic::Destroyed, "combat.destroyed", K::Combat, "Ship destroyed", "", (Critical, Critical), false),
    t(Topic::Interdicted, "combat.interdicted", K::Combat, "Interdiction", "", (High, High), false),
    t(Topic::Overheating, "combat.overheating", K::Combat, "Overheating", "", (Normal, Normal), false),
    t(Topic::CgVouchers, "combat.cg_vouchers", K::Combat, "Community goal: bounties at risk", "While a community goal runs, the bounties and combat bonds you carry reach twice your rebuy, once until you hand them in: \u{201c}You are carrying 8.6 million credits in bounties and bonds, twice your rebuy.\u{201d}", (High, High), true),
    t(Topic::Motherlode, "mining.motherlode", K::Mining, "Motherlode", "A prospector finds a core: \u{201c}Motherlode detected. Void Opal.\u{201d}", (High, High), true),
    t(Topic::RichAsteroid, "mining.rich_asteroid", K::Mining, "Rich asteroid", "A prospector finds a rich share of a valuable material: \u{201c}Platinum, 42 percent.\u{201d}", (Normal, Normal), true),
    t(Topic::MiningSite, "mining.site", K::Mining, "Back at a mining location", "Arriving where you've mined before: \u{201c}Mining location 2. You refined 120 tonnes here before.\u{201d}", (Low, Low), true),
    t(Topic::MassacreDone, "missions.massacre_done", K::Missions, "Massacre mission complete", "Enough kills for a massacre mission: \u{201c}Massacre mission complete.\u{201d}", (High, High), true),
    t(Topic::ObjectiveDone, "missions.objective_done", K::Missions, "Mission objective complete", "", (Normal, Normal), false),
    t(Topic::CgEnding, "missions.cg_ending", K::Missions, "Community goal ends with it aboard", "A goal you signed up to ends within the hour and what it counts is still aboard: \u{201c}The goal ends in 38 minutes and your hold is full. Marlowe Dock is 9 minutes away.\u{201d}", (High, High), true),
    t(Topic::CgReward, "missions.cg_reward", K::Missions, "Community goal reward nearby", "Arriving within a jump of a goal's reward your journals show no payment of, once a session and for two weeks after the goal ends: \u{201c}Your journals show no payment of your community goal reward, 12.4 million credits. Unless the game has paid it, it is at Marlowe Dock, one jump from here.\u{201d}", (Normal, Normal), true),
    t(Topic::PriceAlert, "trade.price_alert", K::Trade, "Price alerts", "A market matches one of your price alerts (Market › Price alerts): \u{201c}Tritium sells for 52 thousand credits at Hub, 12 light years away.\u{201d}", (High, High), true),
    t(Topic::CarrierJump, "carrier.jump", K::Carrier, "Carrier jump scheduled", "", (Normal, Normal), false),
    t(Topic::Promotion, "commander.promotion", K::Commander, "Promotion", "A new rank: \u{201c}Congratulations commander. Exploration rank: Pioneer.\u{201d}", (Normal, Normal), true),
    t(Topic::EddnQuiet, "system.eddn_quiet", K::System, "EDDN goes quiet or comes back", "Nothing at all has come from the live market feed for two minutes (the game's servers or EDDN may be down), and when it starts again: \u{201c}EDDN has gone quiet.\u{201d} \u{201c}EDDN is back.\u{201d}", (Low, Low), true),
];

impl Topic {
    /// Its row in [`TOPICS`].
    pub fn info(self) -> Option<&'static TopicInfo> {
        TOPICS.iter().find(|i| i.topic == self)
    }

    /// The key settings.json keeps it by; empty for [`Topic::Other`].
    pub fn key(self) -> &'static str {
        self.info().map_or("", |i| i.key)
    }
}

#[derive(Debug, Clone)]
pub struct Alert {
    pub ts: Timestamp,
    pub kind: AlertKind,
    pub priority: Priority,
    pub title: String,
    pub detail: String,
    /// Text for text-to-speech; `None` means the alert is visual only.
    pub speech: Option<String>,
    /// What it's about ([`Alert::about`]).
    pub topic: Topic,
    /// A second topic it's about as well (a scan's Earth-like world over the High-value setting): spoken when either is
    /// switched on.
    pub also: Option<Topic>,
}

impl Alert {
    pub fn new(ts: Timestamp, kind: AlertKind, priority: Priority, title: impl Into<String>) -> Self {
        Alert { ts, kind, priority, title: title.into(), detail: String::new(), speech: None, topic: Topic::Other, also: None }
    }

    /// What the alert is about (Settings › Voice › Speak these).
    pub fn about(mut self, topic: Topic) -> Self {
        self.topic = topic;
        self
    }

    /// A second topic the alert is about as well.
    pub fn also(mut self, topic: Topic) -> Self {
        self.also = Some(topic).filter(|t| *t != self.topic);
        self
    }

    /// Its topics: one, or two.
    pub fn topics(&self) -> impl Iterator<Item = Topic> + '_ {
        std::iter::once(self.topic).chain(self.also)
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn speak(mut self, text: impl Into<String>) -> Self {
        self.speech = Some(text.into());
        self
    }
}

/// Sink for alerts. Historical replays use a disabled sink so nothing fires for old events.
#[derive(Debug)]
pub struct Alerts {
    pub enabled: bool,
    pub items: Vec<Alert>,
    /// Settings › Exploration › High-value body: a scanned body worth at least this (mapped) is announced as high value.
    pub high_value: i64,
}

impl Default for Alerts {
    fn default() -> Self {
        Alerts { enabled: false, items: Vec::new(), high_value: crate::exploration::HIGH_VALUE_THRESHOLD }
    }
}

impl Alerts {
    pub fn live() -> Self {
        Alerts { enabled: true, ..Default::default() }
    }

    pub fn disabled() -> Self {
        Alerts::default()
    }

    /// With Settings › Exploration › High-value body.
    pub fn with_high_value(self, credits: i64) -> Self {
        Alerts { high_value: credits, ..self }
    }

    #[inline]
    pub fn push(&mut self, a: Alert) {
        debug_assert!(a.topic != Topic::Other, "an alert from the journal has a topic: {}", a.title);
        // Settings lists a topic, and the priority it shows, from its row: the alert must match it.
        debug_assert!(
            a.topics().filter_map(Topic::info).all(|i| (a.speech.is_none() || i.spoken) && (i.priority.0..=i.priority.1).contains(&a.priority)),
            "{}: its words or priority don't match its topic's row",
            a.title
        );
        if self.enabled {
            self.items.push(a);
        }
    }

    /// Only builds the alert when alerts are enabled (avoids formatting work during replays).
    #[inline]
    pub fn push_with(&mut self, f: impl FnOnce() -> Alert) {
        if self.enabled {
            self.push(f());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row per topic but Other, each key unique and in its group, and something said for every spoken one.
    #[test]
    fn the_registry_is_whole() {
        let mut keys = std::collections::HashSet::new();
        for i in TOPICS {
            assert!(keys.insert(i.key), "{} twice", i.key);
            assert_eq!(i.topic.info().map(|x| x.key), Some(i.key));
            let group = i.key.split('.').next().unwrap_or_default();
            assert_eq!(group, i.kind.label().to_ascii_lowercase(), "{}", i.key);
            assert_eq!(i.spoken, !i.says.is_empty(), "{}", i.key);
            assert!(i.priority.0 <= i.priority.1, "{}", i.key);
            // New flight announcements are opt-in.
            assert!(i.default || matches!(i.topic, Topic::CompassCall | Topic::Docking | Topic::DockingStatus | Topic::LandingStatus | Topic::CruiseStatus), "{}: every topic spoke before the list came", i.key);
        }
        assert_eq!(TOPICS.len(), Topic::Other as usize, "every topic but Other has its row");
        assert!(Topic::Other.info().is_none());
        // The groups stay together, so Settings can list them in this order.
        let mut seen: Vec<AlertKind> = Vec::new();
        for i in TOPICS {
            if seen.last() != Some(&i.kind) {
                assert!(!seen.contains(&i.kind), "{} is apart from its group", i.key);
                seen.push(i.kind);
            }
        }
    }

    #[test]
    fn a_second_topic_is_kept_apart_from_the_first() {
        let a = Alert::new(Timestamp(0), AlertKind::Exploration, Priority::High, "A 1").about(Topic::NotableWorld).also(Topic::HighValue);
        assert_eq!(a.topics().collect::<Vec<_>>(), [Topic::NotableWorld, Topic::HighValue]);
        let b = Alert::new(Timestamp(0), AlertKind::Exploration, Priority::High, "A 1").about(Topic::HighValue).also(Topic::HighValue);
        assert_eq!(b.topics().collect::<Vec<_>>(), [Topic::HighValue]);
    }
}
