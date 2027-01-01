//! English templates linked to Elite Dangerous binding identifiers.

use super::{VoiceCommand, matching::normalize};

const PRESETS: &[(&str, &str, &[&str])] = &[
    (
        "LandingGearToggle",
        "Landing gear",
        &["toggle landing gear", "landing gear toggle", "cycle landing gear"],
    ),
    (
        "ToggleCargoScoop",
        "Cargo scoop",
        &["toggle cargo scoop", "cycle cargo scoop", "switch cargo scoop"],
    ),
    (
        "ShipSpotLightToggle",
        "Ship lights",
        &["toggle ship lights", "cycle ship lights", "switch ship lights"],
    ),
    (
        "NightVisionToggle",
        "Night vision",
        &["toggle night vision", "switch night vision", "cycle night vision"],
    ),
    (
        "ToggleFlightAssist",
        "Flight assist",
        &["toggle flight assist", "switch flight assist", "cycle flight assist"],
    ),
    (
        "UseBoostJuice",
        "Engine boost",
        &["engage engine boost", "boost the engines", "activate engine boost"],
    ),
    (
        "Supercruise",
        "Supercruise",
        &["engage super cruise", "activate super cruise", "enter super cruise"],
    ),
    (
        "Hyperspace",
        "Hyperspace jump",
        &[
            "engage hyperspace jump",
            "start hyperspace jump",
            "initiate hyperspace jump",
        ],
    ),
    (
        "HyperSuperCombination",
        "Frame shift drive",
        &[
            "toggle frame shift drive",
            "cycle frame shift drive",
            "switch frame shift drive",
        ],
    ),
    (
        "OrbitLinesToggle",
        "Orbit lines",
        &["toggle orbit lines", "switch orbital lines", "cycle orbit lines"],
    ),
    (
        "DisableRotationCorrectToggle",
        "Rotational correction",
        &[
            "toggle rotational correction",
            "switch rotation correction",
            "cycle rotational correction",
        ],
    ),
    (
        "SetSpeedZero",
        "Zero throttle",
        &["zero throttle", "cut the throttle", "set throttle to zero"],
    ),
    (
        "SetSpeed25",
        "Quarter throttle",
        &[
            "quarter throttle",
            "set quarter throttle",
            "throttle twenty five percent",
        ],
    ),
    (
        "SetSpeed50",
        "Half throttle",
        &["half throttle", "set half throttle", "throttle fifty percent"],
    ),
    (
        "SetSpeed75",
        "Three quarters throttle",
        &[
            "three quarters throttle",
            "set three quarter throttle",
            "throttle seventy five percent",
        ],
    ),
    (
        "SetSpeed100",
        "Full throttle",
        &["full throttle", "set full throttle", "throttle one hundred percent"],
    ),
    (
        "GalaxyMapOpen",
        "Galaxy map",
        &["open galaxy map", "show galaxy map", "bring up the galaxy map"],
    ),
    (
        "SystemMapOpen",
        "System map",
        &["open system map", "show system map", "bring up the system map"],
    ),
    (
        "FocusLeftPanel",
        "Navigation panel",
        &["open navigation panel", "show navigation panel", "focus left panel"],
    ),
    (
        "FocusRightPanel",
        "Systems panel",
        &["open systems panel", "show systems panel", "focus right panel"],
    ),
    (
        "FocusRadarPanel",
        "Role panel",
        &["open role panel", "show role panel", "focus lower panel"],
    ),
    (
        "FocusCommsPanel",
        "Comms panel",
        &["open comms panel", "show comms panel", "focus communications panel"],
    ),
    (
        "QuickCommsPanel",
        "Quick communications",
        &["open quick comms", "show quick comms", "quick communications panel"],
    ),
    (
        "OpenCodexGoToDiscovery",
        "Codex",
        &["open the codex", "show the codex", "bring up the codex"],
    ),
    (
        "PlayerHUDModeToggle",
        "HUD mode",
        &["switch hud mode", "toggle hud mode", "cycle hud mode"],
    ),
    (
        "ExplorationFSSEnter",
        "Full spectrum scanner",
        &[
            "open full spectrum scanner",
            "engage full spectrum scanner",
            "enter full spectrum scanner",
        ],
    ),
    (
        "PhotoCameraToggle",
        "Camera suite",
        &["toggle camera suite", "show camera suite", "switch camera suite"],
    ),
    (
        "HeadLookReset",
        "Headlook reset",
        &["reset head look", "centre head look", "center head look"],
    ),
    (
        "TargetNextRouteSystem",
        "Next route system",
        &[
            "target next route system",
            "select next route system",
            "target next jump system",
        ],
    ),
    (
        "SelectTarget",
        "Target ahead",
        &["select target ahead", "target ship ahead", "lock target ahead"],
    ),
    (
        "CycleNextTarget",
        "Next target",
        &["select next target", "cycle to next target", "target next contact"],
    ),
    (
        "CyclePreviousTarget",
        "Previous target",
        &[
            "select previous target",
            "cycle to previous target",
            "target previous contact",
        ],
    ),
    (
        "SelectHighestThreat",
        "Highest threat",
        &["select highest threat", "target highest threat", "lock greatest threat"],
    ),
    (
        "CycleNextHostileTarget",
        "Next hostile",
        &["select next hostile", "target next hostile", "cycle to next hostile"],
    ),
    (
        "CyclePreviousHostileTarget",
        "Previous hostile",
        &[
            "select previous hostile",
            "target previous hostile",
            "cycle to previous hostile",
        ],
    ),
    (
        "CycleNextSubsystem",
        "Next subsystem",
        &[
            "select next subsystem",
            "target next subsystem",
            "cycle to next subsystem",
        ],
    ),
    (
        "CyclePreviousSubsystem",
        "Previous subsystem",
        &[
            "select previous subsystem",
            "target previous subsystem",
            "cycle to previous subsystem",
        ],
    ),
    (
        "CycleFireGroupNext",
        "Next fire group",
        &[
            "select next fire group",
            "cycle to next fire group",
            "switch to next fire group",
        ],
    ),
    (
        "CycleFireGroupPrevious",
        "Previous fire group",
        &[
            "select previous fire group",
            "cycle to previous fire group",
            "switch to previous fire group",
        ],
    ),
    (
        "DeployHardpointToggle",
        "Hardpoints",
        &["toggle hard points", "cycle hard points", "switch hard points"],
    ),
    (
        "DeployHeatSink",
        "Heat sink",
        &["deploy heat sink", "launch heat sink", "release heat sink"],
    ),
    (
        "FireChaffLauncher",
        "Chaff launcher",
        &["deploy chaff", "launch chaff", "fire chaff launcher"],
    ),
    (
        "UseShieldCell",
        "Shield cell",
        &["use shield cell", "activate shield cell", "engage shield cell"],
    ),
    (
        "ToggleButtonUpInput",
        "Silent running",
        &["toggle silent running", "switch silent running", "cycle silent running"],
    ),
    (
        "IncreaseEnginesPower",
        "Power to engines",
        &[
            "divert power to engines",
            "more power to engines",
            "increase engine power",
        ],
    ),
    (
        "IncreaseWeaponsPower",
        "Power to weapons",
        &[
            "divert power to weapons",
            "more power to weapons",
            "increase weapon power",
        ],
    ),
    (
        "IncreaseSystemsPower",
        "Power to systems",
        &[
            "divert power to systems",
            "more power to systems",
            "increase systems power",
        ],
    ),
    (
        "ResetPowerDistribution",
        "Balance power",
        &[
            "balance power distribution",
            "reset power distribution",
            "even out power",
        ],
    ),
    (
        "RadarIncreaseRange",
        "Increase sensor range",
        &["increase sensor range", "extend sensor range", "zoom scanners out"],
    ),
    (
        "RadarDecreaseRange",
        "Decrease sensor range",
        &["decrease sensor range", "reduce sensor range", "zoom scanners in"],
    ),
    (
        "UI_Back",
        "Interface back",
        &["menu go back", "go back one menu", "return to previous menu"],
    ),
    (
        "CycleNextPanel",
        "Next panel tab",
        &["select next panel tab", "switch to next tab", "advance panel tab"],
    ),
    (
        "CyclePreviousPanel",
        "Previous panel tab",
        &["select previous panel tab", "switch to previous tab", "go back one tab"],
    ),
    (
        "ToggleDriveAssist",
        "SRV drive assist",
        &["toggle drive assist", "switch drive assist", "cycle drive assist"],
    ),
    (
        "HeadlightsBuggyButton",
        "SRV headlights",
        &[
            "toggle rover headlights",
            "switch rover headlights",
            "cycle rover headlights",
        ],
    ),
];

// Keep short forms first. Preserve the previous phrases as alternatives for familiar commands.
fn short_forms(binding: &str) -> &'static [&'static str] {
    match binding {
        "LandingGearToggle" => &[
            "toggle gear",
            "toggle landing gear",
            "deploy landing gear",
            "retract landing gear",
        ],
        "ToggleCargoScoop" => &[
            "toggle scoop",
            "toggle cargo scoop",
            "deploy cargo scoop",
            "retract cargo scoop",
        ],
        "ShipSpotLightToggle" => &["toggle lights"],
        "NightVisionToggle" => &["engage night vision"],
        "ToggleFlightAssist" => &["engage flight assist"],
        "UseBoostJuice" => &["engage boost", "engine boost"],
        "Supercruise" => &["super cruise", "toggle super cruise"],
        "Hyperspace" => &["engage jump", "jump drive", "engage jump drive"],
        "HyperSuperCombination" => &["engage frame shift", "engage frame shift drive", "toggle drive"],
        "OrbitLinesToggle" => &["toggle orbits"],
        "DisableRotationCorrectToggle" => &["toggle rotation"],
        "GalaxyMapOpen" => &["galaxy map", "toggle galaxy map"],
        "SystemMapOpen" => &["system map", "toggle system map"],
        "FocusLeftPanel" => &["left panel"],
        "FocusRightPanel" => &["right panel"],
        "FocusRadarPanel" => &["role panel"],
        "FocusCommsPanel" => &["comms panel"],
        "OpenCodexGoToDiscovery" => &["open codex"],
        "ExplorationFSSEnter" => &["engage scanner"],
        "PhotoCameraToggle" => &["toggle camera"],
        "TargetNextRouteSystem" => &["next system"],
        "SelectTarget" => &["target ahead"],
        "CycleNextTarget" => &["next target"],
        "CyclePreviousTarget" => &["previous target"],
        "ToggleButtonUpInput" => &["engage silent running"],
        "ResetPowerDistribution" => &["balance power"],
        "ToggleDriveAssist" => &["engage drive assist"],
        _ => &[],
    }
}

fn replies(title: &str) -> Vec<String> {
    // Never echo a default trigger phrase through the speakers.
    let specific = match title {
        "Landing gear" => "Gear toggled.",
        "Cargo scoop" => "Scoop toggled.",
        "Ship lights" => "Lights toggled.",
        "Flight assist" => "Assist toggled.",
        "Engine boost" => "Boosting.",
        "Supercruise" => "Cruise requested.",
        "Hyperspace jump" => "Jump requested.",
        "Frame shift drive" => "Drive requested.",
        _ => "Acknowledged.",
    };
    vec![specific.into(), "Understood.".into(), "Copy.".into()]
}

/// Apply once to old profiles, preserving user phrases, bindings, enabled flags and edited replies.
pub fn upgrade(settings: &mut super::RecognitionSettings) {
    if settings.compact_presets {
        return;
    }
    settings.compact_presets = true;
    let mut existing: std::collections::HashSet<_> = settings
        .commands
        .iter()
        .flat_map(|c| &c.phrases)
        .map(|p| normalize(p))
        .collect();
    for c in &mut settings.commands {
        if c.game_binding.is_none() && c.phrases == ["voice check"] && c.replies == ["Recognition online, Commander."] {
            c.replies = vec!["Voice online.".into()];
            if c.description == "Test the microphone and spoken response" {
                c.description = "Voice check".into();
            }
        }
        let Some(&(binding, title, old)) = PRESETS.iter().find(|(b, _, _)| Some(*b) == c.game_binding.as_deref())
        else {
            continue;
        };
        if c.replies
            == [
                format!("{title} command acknowledged, Commander."),
                format!("Understood. {title} command."),
                format!("Copy that, Commander. {title}."),
            ]
        {
            c.replies = replies(title);
        }
        if !c.phrases.iter().any(|phrase| old.contains(&phrase.as_str())) {
            continue;
        }
        // Keep the relative order of existing phrases, including custom ones.
        let additions = short_forms(binding)
            .iter()
            .copied()
            .filter(|phrase| existing.insert(normalize(phrase)))
            .map(str::to_owned);
        c.phrases.splice(..0, additions);
    }
}

pub fn add_missing(commands: &mut Vec<VoiceCommand>) -> usize {
    use std::collections::HashSet;
    let mut aliases: HashSet<_> = commands
        .iter()
        .flat_map(|command| command.phrases.iter())
        .map(|phrase| normalize(phrase))
        .collect();
    let bindings: HashSet<_> = commands.iter().filter_map(|c| c.game_binding.clone()).collect();
    let original = commands.len();
    for &(binding, title, phrases) in PRESETS {
        if bindings.contains(binding) {
            continue;
        }
        let phrases: Vec<_> = short_forms(binding)
            .iter()
            .chain(phrases)
            .filter(|phrase| aliases.insert(normalize(phrase)))
            .map(|&phrase| phrase.to_owned())
            .collect();
        if phrases.is_empty() {
            continue;
        }
        commands.push(VoiceCommand {
            enabled: false,
            phrases,
            description: title.to_owned(),
            game_binding: Some(binding.to_owned()),
            hotkeys: String::new(),
            hold_ms: 55,
            replies: replies(title),
        });
    }
    commands.len() - original
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_forms_are_unique_and_disabled_by_default() {
        let mut commands = Vec::new();
        assert_eq!(add_missing(&mut commands), 55);
        assert_eq!(add_missing(&mut commands), 0);
        let mut aliases = std::collections::HashSet::new();
        for c in commands {
            assert!(!c.enabled);
            assert!(c.replies.iter().all(|r| !r.contains("Commander")));
            for p in c.phrases {
                assert!(aliases.insert(normalize(&p)));
            }
        }
        assert!(aliases.contains("toggle gear") && aliases.contains("engage jump drive"));
        assert!(aliases.contains("toggle landing gear") && aliases.contains("toggle cargo scoop"));
    }

    #[test]
    fn old_profiles_keep_customizations_and_do_not_gain_back_deleted_aliases() {
        let mut settings: super::super::RecognitionSettings = serde_json::from_str(
            r#"{
            "model":"old_model","commands":[{"game_binding":"Hyperspace","enabled":true,
            "phrases":["engage hyperspace jump","engage jump drive"],"hotkeys":"K","replies":["My reply."]}]
        }"#,
        )
        .expect("old profile");
        upgrade(&mut settings);
        let c = &mut settings.commands[0];
        assert_eq!(c.hotkeys, "K");
        assert!(c.enabled);
        assert_eq!(c.replies, ["My reply."]);
        assert_eq!(c.phrases.iter().filter(|s| *s == "engage jump drive").count(), 1);
        c.phrases.retain(|p| p != "engage jump");
        upgrade(&mut settings);
        assert!(!settings.commands[0].phrases.iter().any(|p| p == "engage jump"));
    }
}
