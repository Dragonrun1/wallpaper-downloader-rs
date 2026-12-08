// src/providers_tab.rs
/*
Copyright © 2026 Michael Cummings <mgcummings@yahoo.com>

This program is free software: you can redistribute it and/or modify
it under the terms of the GNU General Public License as published by
the Free Software Foundation, either version 3 of the License, or
(at your option) any later version.

This program is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
GNU General Public License for more details.

You should have received a copy of the GNU General Public License
along with this program. If not, see <https://www.gnu.org/licenses/>.

SPDX-License-Identifier: GPL-3.0-or-later
*/

//! The Providers tab: fills it from the config, applies edits back, and
//! reads the whole config out of the UI.

use po_bundle::tr;
use std::rc::Rc;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{
    Interval, MainWindow, ProviderCard, ProvidersState, TargetSize,
    config::ProvidersConfig,
    providers::{
        KeyUse, ProviderId, ProviderSettings, Resolution, ResolutionFilter, detect_screens,
        schedule::{Runs, ScheduleConfig, floor, fmt_duration, now_secs},
    },
    saver::Saver,
};

/// Providers in alphabetical order, as the tab lists them.
fn sorted_ids() -> Vec<ProviderId> {
    let mut ids = ProviderId::ALL.to_vec();
    ids.sort_by_key(|id| id.label().to_lowercase());
    ids
}

fn shared(items: &[String]) -> Vec<SharedString> {
    items
        .iter()
        .map(|s| SharedString::from(s.as_str()))
        .collect()
}

fn size(r: Resolution) -> TargetSize {
    TargetSize {
        width: r.width as i32,
        height: r.height as i32,
    }
}

fn non_empty(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_owned())
}

fn min_interval_text(cfg: &ProvidersConfig, id: ProviderId) -> SharedString {
    tr!(
        "minimum {interval}",
        interval = fmt_duration(floor(cfg, id))
    )
    .into_owned()
    .into()
}

/// The provider's setup help, plus a note when it ignores keywords.
fn note_for(caps: &crate::providers::Capabilities) -> String {
    let mut parts = Vec::new();
    if !caps.help.is_empty() {
        parts.push(caps.help);
    }
    if !caps.keywords {
        parts.push(tr!("Doesn't use keywords."));
    }
    parts.join(" ")
}

/// The sort drop-down's entries: "Default", then one per way the provider can sort.
fn sort_labels(caps: &crate::providers::Capabilities) -> Vec<SharedString> {
    if caps.sorts.is_empty() {
        return Vec::new();
    }
    std::iter::once(tr!("sort order" => "Default"))
        .chain(caps.sorts.iter().map(|s| s.label()))
        .map(SharedString::from)
        .collect()
}

/// Set the text of every card that Rust made (names, labels, notes, sort
/// choices) again, after a language change. Everything else on a card is left as it is.
pub fn refresh_texts(window: &MainWindow) {
    let model = window.global::<ProvidersState>().get_providers();
    for i in 0..model.row_count() {
        let Some(mut row) = model.row_data(i) else {
            continue;
        };
        let Some(id) = ProviderId::ALL
            .into_iter()
            .find(|id| id.key() == row.key.as_str())
        else {
            continue;
        };
        let caps = id.source().capabilities();
        row.name = id.label().into();
        row.sort_options = ModelRc::new(VecModel::from(sort_labels(&caps)));
        row.key_label = caps.key_label.into();
        row.secret_label = caps.secret_label.unwrap_or_default().into();
        row.note = note_for(&caps).into();
        model.set_row_data(i, row);
    }
}

fn card_from(cfg: &ProvidersConfig, id: ProviderId, status: String) -> ProviderCard {
    let settings = cfg.settings_for(id);
    let caps = id.source().capabilities();
    let interval = settings
        .interval
        .as_ref()
        .unwrap_or(&cfg.schedule.interval)
        .clamped();

    let sort_options = sort_labels(&caps);
    let sort_index = settings
        .sort
        .and_then(|s| caps.sorts.iter().position(|&c| c == s))
        .map_or(0, |p| p as i32 + 1);

    ProviderCard {
        key: id.key().into(),
        name: id.label().into(),
        enabled: settings.enabled,
        own_interval: settings.interval.is_some(),
        interval,
        min_interval: min_interval_text(cfg, id),
        sort_options: ModelRc::new(VecModel::from(sort_options)),
        sort_index,
        has_key: caps.api_key != KeyUse::None,
        key_label: caps.key_label.into(),
        key_required: caps.api_key == KeyUse::Required,
        api_key: settings.api_key.unwrap_or_default().into(),
        has_secret: caps.secret_label.is_some(),
        secret_label: caps.secret_label.unwrap_or_default().into(),
        api_secret: settings.api_secret.unwrap_or_default().into(),
        has_market: caps.market,
        market: settings.market.unwrap_or_default().into(),
        has_purity: caps.purity,
        allow_sketchy: settings.allow_sketchy,
        allow_nsfw: settings.allow_nsfw,
        note: note_for(&caps).into(),
        status: status.into(),
    }
}

fn settings_from_card(card: &ProviderCard) -> Option<(ProviderId, ProviderSettings)> {
    let id = ProviderId::from_key(&card.key)?;
    let caps = id.source().capabilities();
    let sort = usize::try_from(card.sort_index - 1)
        .ok()
        .and_then(|i| caps.sorts.get(i).copied());
    let settings = ProviderSettings {
        enabled: card.enabled,
        interval: card.own_interval.then(|| card.interval.clamped()),
        sort,
        api_key: non_empty(&card.api_key),
        api_secret: non_empty(&card.api_secret),
        market: non_empty(&card.market),
        allow_sketchy: card.allow_sketchy,
        allow_nsfw: card.allow_nsfw,
    };
    Some((id, settings))
}

/// Everything the tab currently shows, as a config.
pub fn read_config(window: &MainWindow) -> ProvidersConfig {
    let s = window.global::<ProvidersState>();
    ProvidersConfig {
        schedule: ScheduleConfig {
            enabled: s.get_schedule_enabled(),
            interval: s.get_schedule_interval().clamped(),
        },
        resolution: ResolutionFilter {
            policy: s.get_resolution_policy(),
            targets: s
                .get_targets()
                .iter()
                .map(|t| Resolution::new(t.width.max(1) as u32, t.height.max(1) as u32))
                .collect(),
        },
        keywords: s.get_keywords().iter().map(|k| k.to_string()).collect(),
        forbidden_tags: s
            .get_forbidden_tags()
            .iter()
            .map(|k| k.to_string())
            .collect(),
        settings: s
            .get_providers()
            .iter()
            .filter_map(|card| settings_from_card(&card))
            .map(|(id, settings)| (id.key().to_owned(), settings))
            .collect(),
    }
}

/// Update each provider's status line and minimum interval.
pub fn refresh_status(window: &MainWindow, runs: &Runs, cfg: &ProvidersConfig) {
    let model = window.global::<ProvidersState>().get_providers();
    let now = now_secs();
    for i in 0..model.row_count() {
        let Some(mut row) = model.row_data(i) else {
            continue;
        };
        let Some(id) = ProviderId::from_key(&row.key) else {
            continue;
        };
        row.status = runs.describe(cfg, id, now).into();
        row.min_interval = min_interval_text(cfg, id);
        model.set_row_data(i, row);
    }
}

pub fn setup(window: &MainWindow, saver: &Rc<Saver>, initial: &ProvidersConfig) {
    let s = window.global::<ProvidersState>();

    s.set_schedule_enabled(initial.schedule.enabled);
    s.set_schedule_interval(initial.schedule.interval.clamped());
    s.set_resolution_policy(initial.resolution.policy);

    let keywords = Rc::new(VecModel::from(shared(&initial.keywords)));
    let forbidden = Rc::new(VecModel::from(shared(&initial.forbidden_tags)));
    let targets = Rc::new(VecModel::from(
        initial
            .resolution
            .targets
            .iter()
            .copied()
            .map(size)
            .collect::<Vec<_>>(),
    ));
    let cards = Rc::new(VecModel::from(
        sorted_ids()
            .into_iter()
            .map(|id| card_from(initial, id, String::new()))
            .collect::<Vec<_>>(),
    ));
    s.set_keywords(ModelRc::from(keywords.clone()));
    s.set_forbidden_tags(ModelRc::from(forbidden.clone()));
    s.set_targets(ModelRc::from(targets.clone()));
    s.set_providers(ModelRc::from(cards.clone()));

    // Every edit ends up here: scalar controls call it directly, the handlers
    // below call it after changing a model.
    s.on_changed({
        let saver = saver.clone();
        move || saver.mark_dirty()
    });
    let notify: Rc<dyn Fn()> = {
        let weak = window.as_weak();
        Rc::new(move || {
            if let Some(w) = weak.upgrade() {
                w.global::<ProvidersState>().invoke_changed();
            }
        })
    };

    wire_lists(window, &keywords, &forbidden, &notify);
    wire_targets(window, &targets, &notify);
    wire_cards(window, &cards, &notify);
}

fn add_unique(model: &VecModel<SharedString>, text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || model.iter().any(|t| t.eq_ignore_ascii_case(text)) {
        return false;
    }
    model.push(text.into());
    true
}

fn remove_row<T: Clone + 'static>(model: &VecModel<T>, index: i32) -> bool {
    match usize::try_from(index) {
        Ok(i) if i < model.row_count() => {
            model.remove(i);
            true
        }
        _ => false,
    }
}

fn wire_lists(
    window: &MainWindow,
    keywords: &Rc<VecModel<SharedString>>,
    forbidden: &Rc<VecModel<SharedString>>,
    notify: &Rc<dyn Fn()>,
) {
    let s = window.global::<ProvidersState>();
    s.on_add_keyword({
        let (model, notify) = (keywords.clone(), notify.clone());
        move |text| {
            if add_unique(&model, &text) {
                notify();
            }
        }
    });
    s.on_remove_keyword({
        let (model, notify) = (keywords.clone(), notify.clone());
        move |i| {
            if remove_row(&model, i) {
                notify();
            }
        }
    });
    s.on_add_forbidden({
        let (model, notify) = (forbidden.clone(), notify.clone());
        move |text| {
            if add_unique(&model, &text) {
                notify();
            }
        }
    });
    s.on_remove_forbidden({
        let (model, notify) = (forbidden.clone(), notify.clone());
        move |i| {
            if remove_row(&model, i) {
                notify();
            }
        }
    });
}

fn wire_targets(window: &MainWindow, targets: &Rc<VecModel<TargetSize>>, notify: &Rc<dyn Fn()>) {
    let s = window.global::<ProvidersState>();
    s.on_add_target({
        let (model, notify) = (targets.clone(), notify.clone());
        move || {
            model.push(TargetSize {
                width: 1920,
                height: 1080,
            });
            notify();
        }
    });
    s.on_edit_target({
        let (model, notify) = (targets.clone(), notify.clone());
        move |i, width, height| {
            if let Ok(i) = usize::try_from(i) {
                if i < model.row_count() {
                    model.set_row_data(
                        i,
                        TargetSize {
                            width: width.clamp(1, 16384),
                            height: height.clamp(1, 16384),
                        },
                    );
                    notify();
                }
            }
        }
    });
    s.on_remove_target({
        let (model, notify) = (targets.clone(), notify.clone());
        move |i| {
            if remove_row(&model, i) {
                notify();
            }
        }
    });
    s.on_reset_targets({
        let (model, notify) = (targets.clone(), notify.clone());
        move || {
            model.set_vec(detect_screens().into_iter().map(size).collect::<Vec<_>>());
            notify();
        }
    });
}

/// Change one card in place. Says whether there was a card at `index`.
fn edit_card(
    model: &VecModel<ProviderCard>,
    index: i32,
    change: impl FnOnce(&mut ProviderCard),
) -> bool {
    let Ok(i) = usize::try_from(index) else {
        return false;
    };
    let Some(mut card) = model.row_data(i) else {
        return false;
    };
    change(&mut card);
    model.set_row_data(i, card);
    true
}

fn wire_cards(window: &MainWindow, cards: &Rc<VecModel<ProviderCard>>, notify: &Rc<dyn Fn()>) {
    let s = window.global::<ProvidersState>();

    s.on_card_enabled(edit(cards, notify, |c, on: bool| c.enabled = on));
    s.on_card_own_interval(edit(cards, notify, |c, on: bool| c.own_interval = on));
    s.on_card_allow_sketchy(edit(cards, notify, |c, on: bool| c.allow_sketchy = on));
    s.on_card_allow_nsfw(edit(cards, notify, |c, on: bool| c.allow_nsfw = on));
    s.on_card_sort(edit(cards, notify, |c, index: i32| {
        c.sort_index = index.max(0)
    }));
    s.on_card_api_key(edit(cards, notify, |c, text: SharedString| {
        c.api_key = text
    }));
    s.on_card_api_secret(edit(cards, notify, |c, text: SharedString| {
        c.api_secret = text
    }));
    s.on_card_market(edit(cards, notify, |c, text: SharedString| c.market = text));
    s.on_card_interval(edit(cards, notify, |c, interval: Interval| {
        c.interval = interval.clamped()
    }));
}

/// A handler for one kind of edit: `change` puts the new value on the card,
/// and the settings are then marked as changed.
fn edit<T: 'static>(
    cards: &Rc<VecModel<ProviderCard>>,
    notify: &Rc<dyn Fn()>,
    change: impl Fn(&mut ProviderCard, T) + 'static,
) -> impl Fn(i32, T) + 'static {
    let (model, notify) = (cards.clone(), notify.clone());
    move |i, value| {
        if edit_card(&model, i, |c| change(c, value)) {
            notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::IntervalUnit;
    use crate::providers::Sort;

    #[test]
    fn providers_are_listed_alphabetically() {
        let labels: Vec<_> = sorted_ids().into_iter().map(|id| id.label()).collect();
        assert_eq!(
            labels,
            vec![
                "Bing Photo of the Day",
                "DeviantArt",
                "Dual Monitor Backgrounds",
                "Wallhaven",
                "WallpaperFusion",
            ]
        );
    }

    #[test]
    fn a_card_round_trips_to_the_same_settings() {
        let mut cfg = ProvidersConfig::default();
        cfg.settings.insert(
            "wallhaven".into(),
            ProviderSettings {
                enabled: true,
                interval: Some(Interval {
                    every: 2,
                    unit: IntervalUnit::Hours,
                }),
                sort: Some(Sort::Newest),
                api_key: Some("secret".into()),
                api_secret: Some("shh".into()),
                market: None,
                allow_sketchy: true,
                allow_nsfw: false,
            },
        );
        cfg.settings.insert(
            "bing".into(),
            ProviderSettings {
                enabled: true,
                market: Some("de-DE".into()),
                ..Default::default()
            },
        );

        for id in ProviderId::ALL {
            let card = card_from(&cfg, id, String::new());
            let (back_id, back) = settings_from_card(&card).unwrap();
            assert_eq!(back_id, id);
            assert_eq!(
                format!("{back:?}"),
                format!("{:?}", cfg.settings_for(id)),
                "{}",
                id.label()
            );
        }
    }

    #[test]
    fn sort_options_follow_the_providers_capabilities() {
        let cfg = ProvidersConfig::default();
        let wallhaven = card_from(&cfg, ProviderId::Wallhaven, String::new());
        let bing = card_from(&cfg, ProviderId::Bing, String::new());
        assert_eq!(wallhaven.sort_options.row_count(), 7); // "Default" + 6 sorts
        assert_eq!(bing.sort_options.row_count(), 0);
        assert!(wallhaven.has_key && wallhaven.has_purity && !wallhaven.has_market);
        assert!(bing.has_market && !bing.has_key && !bing.has_purity);
        assert_eq!(bing.note, "Doesn't use keywords.");
        assert_eq!(
            wallhaven.note,
            "An API key is optional; NSFW content needs one."
        );
        assert_eq!(wallhaven.key_label, "API key");
        assert!(!wallhaven.key_required && !wallhaven.has_secret);

        let deviantart = card_from(&cfg, ProviderId::DeviantArt, String::new());
        assert!(deviantart.has_key && deviantart.key_required && deviantart.has_secret);
        assert_eq!(
            (
                deviantart.key_label.as_str(),
                deviantart.secret_label.as_str()
            ),
            ("Client ID", "Client secret")
        );
        assert_eq!(deviantart.sort_options.row_count(), 3); // "Default" + Top + Newest
    }

    #[test]
    fn add_unique_ignores_blanks_and_duplicates() {
        let model = VecModel::from(vec![SharedString::from("Mountains")]);
        assert!(!add_unique(&model, "  "));
        assert!(!add_unique(&model, "mountains"));
        assert!(add_unique(&model, " ocean "));
        assert_eq!(model.row_data(1).unwrap(), "ocean");
    }

    #[test]
    fn removing_out_of_range_rows_is_harmless() {
        let model = VecModel::from(vec![1, 2, 3]);
        assert!(!remove_row(&model, -1));
        assert!(!remove_row(&model, 3));
        assert!(remove_row(&model, 1));
        assert_eq!(model.row_count(), 2);
    }
}
