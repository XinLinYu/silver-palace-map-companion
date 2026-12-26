use crate::pack_loader::RewardEntry;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::OnceLock};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Fixed,
    Excluded,
    Verified,
    Estimated,
    Pending,
    Disputed,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Crystal {
    pub value: Option<u32>,
    pub status: Status,
    pub raw: Option<u32>,
    pub template: bool,
    pub evidence: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Audit {
    game_version: String,
    checked: String,
    sources: HashMap<String, String>,
    types: HashMap<String, Rule>,
    points: HashMap<String, Rule>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rule {
    item_id: Option<String>,
    value: Option<u32>,
    source: String,
    original: Option<u32>,
    status: Option<Status>,
    checked: Option<String>,
    game_version: Option<String>,
}

pub fn resolve(
    id: &str,
    kind: &str,
    category: &str,
    rewards: &[RewardEntry],
    template: bool,
    pending: bool,
) -> Crystal {
    static AUDIT: OnceLock<Audit> = OnceLock::new();
    let audit = AUDIT.get_or_init(|| {
        serde_json::from_str(include_str!("crystal-audit.json")).expect("invalid crystal audit")
    });
    let raw = (!rewards.is_empty())
        .then(|| {
            rewards
                .iter()
                .filter(|r| {
                    matches!(
                        r.name.trim(),
                        "反应釜晶体" | "反應釜晶體" | "Reactor Crystal" | "Reactor Crystals"
                    )
                })
                .try_fold(0u32, |sum, r| sum.checked_add(u32::try_from(r.count).ok()?))
        })
        .flatten();
    let mut out = Crystal {
        value: raw,
        raw,
        template,
        evidence: None,
        status: if raw.is_none() {
            Status::Unknown
        } else if pending {
            Status::Pending
        } else {
            Status::Estimated
        },
    };
    if category == "errand"
        || kind.starts_with("errand_")
        || matches!(
            kind,
            "explore_restart" | "explore_grid" | "explore_suspect" | "explore_doorlock"
        )
    {
        out.status = Status::Excluded;
        out.value = None;
        return out;
    }
    // A missing safe reward inherits a generic 150 even when the lock mechanism differs.
    let type_rule = audit.types.get(kind);
    let fixed = type_rule.filter(|r| r.status == Some(Status::Fixed));
    let point = audit
        .points
        .get(id)
        .filter(|r| r.item_id.as_deref() == Some(kind));
    if let Some(rule) = fixed.or(point).or(type_rule) {
        out.evidence = Some(format!(
            "{} · {} · {}",
            rule.game_version.as_ref().unwrap_or(&audit.game_version),
            rule.checked.as_ref().unwrap_or(&audit.checked),
            audit.sources.get(&rule.source).unwrap_or(&rule.source)
        ));
        if fixed.is_some() {
            out.status = Status::Fixed;
            out.value = rule.value;
            return out;
        }
        if point.is_some() && rule.status == Some(Status::Verified) && rule.value.is_some() {
            out.status = Status::Verified;
            out.value = rule.value;
            return out;
        }
        if raw.is_some()
            && (rule.value != raw
                || (rule.status == Some(Status::Disputed) && raw == rule.original))
        {
            out.status = Status::Disputed;
            out.value = None;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_missing_zero_pending_and_conflicts() {
        let r = |count| RewardEntry {
            name: "反应釜晶体".into(),
            count,
        };
        assert_eq!(
            resolve("x", "unknown", "collect", &[], true, false).value,
            None
        );
        assert_eq!(
            resolve(
                "x",
                "unknown",
                "collect",
                &[RewardEntry {
                    name: "声望".into(),
                    count: 10
                }],
                false,
                false
            )
            .value,
            Some(0)
        );
        assert_eq!(
            resolve("x", "other", "explore", &[r(20)], false, true).status,
            Status::Pending
        );
        assert_eq!(
            resolve("x", "other", "explore", &[r(3), r(7)], false, false).value,
            Some(10)
        );
        assert_eq!(
            resolve("x", "chest_white", "chest", &[r(10)], false, false).status,
            Status::Disputed
        );
    }

    #[test]
    fn fixed_values_override_templates_records_and_missing_rewards() {
        for (kind, expected) in [
            ("chest_safe", 20),
            ("explore_danger", 10),
            ("explore_wallgame", 10),
            ("explore_pin", 0),
        ] {
            let category = if kind == "chest_safe" {
                "chest"
            } else {
                "explore"
            };
            for count in [5, 10, 20, 50, 150] {
                let rewards = [RewardEntry {
                    name: "反应釜晶体".into(),
                    count,
                }];
                let c = resolve("new", kind, category, &rewards, count == 150, false);
                assert_eq!(
                    (c.status, c.value, c.raw),
                    (Status::Fixed, Some(expected), Some(count as u32))
                );
            }
            let c = resolve("new", kind, category, &[], true, false);
            assert_eq!(
                (c.status, c.value, c.raw),
                (Status::Fixed, Some(expected), None)
            );
        }
    }

    #[test]
    fn excludes_unlocks_and_errands_but_keeps_chests_and_anecdotes() {
        let rewards = [RewardEntry {
            name: "反应釜晶体".into(),
            count: 10,
        }];
        for (kind, category) in [
            ("explore_restart", "explore"),
            ("explore_grid", "explore"),
            ("explore_suspect", "explore"),
            ("explore_doorlock", "explore"),
            ("errand_talk", "errand"),
            ("new_task", "errand"),
            ("errand_follow", "explore"),
        ] {
            for pending in [false, true] {
                let c = resolve("new", kind, category, &rewards, false, pending);
                assert_eq!(
                    (c.status, c.value, c.raw),
                    (Status::Excluded, None, Some(10))
                );
            }
        }
        for (kind, category) in [("Chest_Medium", "chest"), ("anecdote_talk", "anecdote")] {
            assert_eq!(
                resolve("new", kind, category, &rewards, false, false).value,
                Some(10)
            );
        }
    }
}
