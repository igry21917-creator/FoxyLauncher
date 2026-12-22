use crate::{Result, Store};
use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use tauri::State;

const REWARDS: [u32; 5] = [3, 10, 30, 100, 1000];

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Streak {
    last_day: Option<i64>,
    streak_count: u32,
    best_streak: u32,
    unlocked_rewards: BTreeSet<u32>,
    active_cosmetics: BTreeSet<u32>,
}

impl Streak {
    fn open(&mut self, today: i64, legacy: Option<&str>) -> Option<u32> {
        // The previous WebView stored local calendar days since 1970-01-01.
        if self.last_day.is_none() {
            if let Some((day, count)) = legacy.and_then(|s| s.split_once(':')) {
                if let (Ok(day), Ok(count)) = (day.parse::<i64>(), count.parse::<u32>()) {
                    if day <= today && day >= i64::from(count) && count > 0 {
                        self.last_day = Some(day);
                        self.streak_count = count;
                    }
                }
            }
        }
        self.best_streak = self.best_streak.max(self.streak_count);
        let advanced = self.last_day.is_none_or(|day| day < today);
        if advanced {
            self.streak_count = if self.last_day == Some(today - 1) {
                self.streak_count.saturating_add(1)
            } else {
                1
            };
            self.last_day = Some(today);
        }
        self.best_streak = self.best_streak.max(self.streak_count);
        let mut milestone = None;
        for days in REWARDS {
            if days > self.best_streak {
                break;
            }
            let new = self.unlocked_rewards.insert(days);
            if new {
                self.equip(days, true);
            }
            if self.streak_count == days && (new || advanced) {
                milestone = Some(days);
            }
        }
        milestone
    }

    fn equip(&mut self, days: u32, enabled: bool) {
        if enabled {
            if matches!(days, 100 | 1000) {
                self.active_cosmetics.remove(&100);
                self.active_cosmetics.remove(&1000);
            }
            self.active_cosmetics.insert(days);
        } else {
            self.active_cosmetics.remove(&days);
        }
    }

    fn toggle(&mut self, days: u32, enabled: bool) -> Result<()> {
        if !REWARDS.contains(&days) || !self.unlocked_rewards.contains(&days) {
            return Err("reward_locked".into());
        }
        self.equip(days, enabled);
        Ok(())
    }
}

#[tauri::command]
pub(crate) fn open_streak(
    store: State<Store>,
    legacy: Option<String>,
) -> Result<(Streak, Option<u32>)> {
    let today = (Local::now().date_naive() - NaiveDate::default()).num_days();
    let mut state = store.lock()?;
    let mut next = state.profile.clone();
    let milestone = next.streak.open(today, legacy.as_deref());
    if next.streak != state.profile.streak {
        store.commit(&mut state, next)?;
    }
    Ok((state.profile.streak.clone(), milestone))
}

#[tauri::command]
pub(crate) fn set_cosmetic(store: State<Store>, days: u32, enabled: bool) -> Result<Streak> {
    let mut state = store.lock()?;
    let mut next = state.profile.clone();
    next.streak.toggle(days, enabled)?;
    store.commit(&mut state, next)?;
    Ok(state.profile.streak.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_once_and_keeps_rewards_after_a_gap() -> Result<()> {
        let mut s = Streak::default();
        assert_eq!(s.open(20000, Some("19999:9")), Some(10));
        assert_eq!(s.streak_count, 10);
        s.toggle(3, false)?;
        assert_eq!(s.open(20000, Some("20000:999")), None);
        assert_eq!(s.open(19999, None), None);
        assert_eq!(s.open(20002, None), None);
        assert_eq!((s.streak_count, s.best_streak), (1, 10));
        assert_eq!(s.unlocked_rewards, BTreeSet::from([3, 10]));
        assert_eq!(s.active_cosmetics, BTreeSet::from([10]));
        assert!(s.toggle(30, true).is_err());
        Ok(())
    }

    #[test]
    fn awards_each_milestone_once_and_switches_coats() -> Result<()> {
        let mut s = Streak::default();
        for day in 1..=1000 {
            let milestone = REWARDS.contains(&day).then_some(day);
            assert_eq!(s.open(day.into(), None), milestone);
            assert_eq!(s.open(day.into(), None), None);
        }
        assert_eq!(s.active_cosmetics, BTreeSet::from([3, 10, 30, 1000]));
        s.toggle(100, true)?;
        assert_eq!(s.active_cosmetics, BTreeSet::from([3, 10, 30, 100]));
        s.toggle(100, false)?;
        s.open(1001, None);
        assert_eq!(s.active_cosmetics, BTreeSet::from([3, 10, 30]));
        Ok(())
    }

    #[test]
    fn imports_today_or_previous_best_without_a_false_celebration() {
        let mut s = Streak::default();
        assert_eq!(s.open(20000, Some("20000:100")), Some(100));
        assert_eq!(s.open(20000, None), None);
        let mut old = Streak::default();
        assert_eq!(old.open(20000, Some("19990:100")), None);
        assert_eq!((old.streak_count, old.best_streak), (1, 100));
        assert!(old.unlocked_rewards.contains(&100));
    }
}
