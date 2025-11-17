use std::collections::{BTreeMap, BTreeSet};

use colored::Colorize;
use itertools::Itertools;
use url::Url;

use crate::{secs_to_h_min, time_spent::TimeSpentTimelogsNodes};

#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd)]
pub struct IssueUrlAndIid {
    pub url: String,
    pub iid: String,
}

#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd)]
pub enum Kind {
    Category,
    Issue,
}

#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd)]
pub struct GroupKey {
    pub kind: Kind,
    pub id: String, // Category: category name; Issue: issue URL
}

#[derive(Debug)]
pub struct GroupAgg {
    pub label: String, // display name: category name or issue title
    pub seconds: i64,
    pub items: BTreeSet<IssueUrlAndIid>, // shared shape for both kinds
}

pub fn get_issue_cat_table() -> BTreeMap<String, Vec<String>> {
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();

    // hier kategoriename and zugehörige issues reinklatschen
    // eine kategorie kann auch 1 issue haben
    // issues dürfen nur in 1 kategorie sein
    let data = [
        (
            "Teammeeting",
            vec![
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/209",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/210",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/214",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/222",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/225",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/233",
            ],
        ),
        (
            "Sponsorenmeeting",
            vec![
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/211",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/213",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/228",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/229",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/230",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/231",
            ],
        ),
        (
            "Solid Pods",
            vec![
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/issues/25",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/issues/3",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/issues/14",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/server-config/-/issues/7",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/issues/42",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/37",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/server-config/-/issues/8",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/server-config/-/issues/9",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/server-config/-/work_items/17",
            ],
        ),
        (
            "Komponententests",
            vec![
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/22",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/20",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/19",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/18",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/17",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/16",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/15",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/14",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/issues/15",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/23",
            ],
        ),
        (
            "Dokumentation und Planung",
            vec![
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/221",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/227",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/219",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/30",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/44",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/224",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/226",
            ],
        ),
        (
            "Organisatorisches",
            vec![
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/220",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/216",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/232",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/215",
            ],
        ),
        (
            "Funktionserweiterung Frontend",
            vec![
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/issues/4",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/issues/26",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/issues/10",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/13",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/12",
            ],
        ),
        (
            "Überarbeitungen im Frontend",
            vec![
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/35",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/36",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/38/",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/39",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/40",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/41",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/issues/34",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/work_items/43",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/frontend-v2/-/issues/31",
            ],
        ),
    ];

    let urls_flattened = data.iter().flat_map(|thing| &thing.1);
    let mut seen = std::collections::HashSet::new();
    for i in urls_flattened {
        if let Err(e) = Url::parse(i) {
            panic!("invalid url {}: {}", *i, e);
        }

        if !seen.insert(*i) {
            panic!("duplicate issue url {}", *i);
        }

        if i.is_empty() {
            panic!("eine issue-url ist leer")
        }
    }

    for (new_title, issues) in data {
        if map.contains_key(new_title) {
            panic!("DUPLICATE KEY {}", new_title);
        }
        map.insert(
            new_title.to_string(),
            issues.iter().map(|i| i.to_string()).collect(),
        );
    }

    map
}

pub fn build_url_to_category(
    categories: &BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for (cat, urls) in categories {
        for url in urls {
            m.insert(url.clone(), cat.clone());
        }
    }
    m
}

pub fn print_adoc(times: &[TimeSpentTimelogsNodes], timesums_per_user: &BTreeMap<String, i64>) {
    let map = get_issue_cat_table();
    let url_to_category = build_url_to_category(&map);

    println!("= Projektbericht: X. Sprint\n:toc:\n");

    let user_chunked = &times
        .iter()
        .filter(|t| t.issue.is_some())
        .chunk_by(|t| &t.user.name);
    let mut iter = user_chunked.into_iter().peekable();

    while let Some((username, user_times)) = iter.next() {
        println!(
            "== {}: Entwickler\n\n- Zeitaufwand: {:.2}h ({})\n\n|===",
            username,
            timesums_per_user
                .get(username)
                .map(|sum| *sum as f64 / 3600.0)
                .unwrap_or(f64::NAN),
            timesums_per_user
                .get(username)
                .map(|sum| secs_to_h_min(*sum))
                .unwrap_or_default()
                .clear()
        );

        let mut agg: BTreeMap<GroupKey, GroupAgg> = BTreeMap::new();

        for time in user_times {
            let issue = time.issue.as_ref().unwrap();
            let url = issue.web_url.clone();
            let iid = issue.iid.to_string();

            if let Some(cat) = url_to_category.get(&url) {
                let key = GroupKey {
                    kind: Kind::Category,
                    id: cat.clone(),
                };
                let entry = agg.entry(key).or_insert_with(|| GroupAgg {
                    label: cat.clone(),
                    seconds: 0,
                    items: BTreeSet::new(),
                });
                entry.seconds += time.time_spent;
                entry.items.insert(IssueUrlAndIid { url, iid });
            } else {
                let key = GroupKey {
                    kind: Kind::Issue,
                    id: url.clone(),
                };
                let entry = agg.entry(key).or_insert_with(|| GroupAgg {
                    label: issue.title.clone(),
                    seconds: 0,
                    items: BTreeSet::new(),
                });
                entry.seconds += time.time_spent;
                entry.items.insert(IssueUrlAndIid { url, iid });
            }
        }

        for (_, group) in agg.iter().sorted_by_key(|el| &el.1.label) {
            let urls_str = group
                .items
                .iter()
                .sorted_by_key(|i| i.iid.parse::<i32>().unwrap())
                .map(|i| format!("{}[#{}]", i.url, i.iid))
                .join(" ");

            println!(
                "| +{}+ | {} | {:.2}%",
                group.label,
                urls_str,
                timesums_per_user
                    .get(username)
                    .map(|sum| (group.seconds as f64 / *sum as f64) * 100.0)
                    .unwrap_or(f64::NAN),
            );
        }

        println!("|===");

        if iter.peek().is_some() {
            println!("\n");
        }
    }
}
