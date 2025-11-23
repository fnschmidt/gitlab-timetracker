use anyhow::Result;
use colored::Colorize;
use itertools::Itertools;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{self, Write},
};
use url::Url;

use crate::{
    time_bookings::{get_timesum_per_user, secs_to_h_min},
    time_spent::TimeSpentTimelogsNodes,
};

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
    let file = match std::fs::File::open("categories.json") {
        Ok(file) => file,
        Err(_) => {
            eprintln!(
                "Warnung: categories.json existiert nicht, adoc wird keine Kategorien/Gruppen haben\n"
            );
            return BTreeMap::new();
        }
    };

    let reader = std::io::BufReader::new(file);

    let data: Vec<(String, Vec<String>)> = serde_json::from_reader(reader).unwrap_or_else(|e| {
        panic!(
            "failed to parse categories.json as Vec<(String, Vec<String>)>: {}",
            e
        )
    });

    let mut map = BTreeMap::new();
    let mut seen = BTreeSet::new();

    for (category, ref issues) in data {
        if category.trim().is_empty() {
            panic!("eine kategorie ist namenlos");
        }

        if map.contains_key(&category) {
            panic!("kategorie existiert mehrmals: {:?}", category);
        };

        for i in issues {
            if i.trim().is_empty() {
                panic!("eine issue-url ist leer in category {}", category);
            }

            if let Err(e) = Url::parse(i) {
                panic!("invalid url {} in category {}: {}", i, category, e);
            }
            if !seen.insert(i.clone()) {
                panic!("duplicate issue url {} appears in multiple categories", i);
            }
        }

        map.insert(
            category.to_string(),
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

pub fn generate_adoc(times: &[TimeSpentTimelogsNodes], export_path: Option<String>) -> Result<()> {
    let mut wtr: Box<dyn Write> = match export_path {
        Some(path) => Box::new(File::create(path)?),
        None => Box::new(io::stdout()),
    };

    let timesum_per_user = get_timesum_per_user(times);

    let map = get_issue_cat_table();
    let url_to_category = build_url_to_category(&map);

    writeln!(wtr, "= Projektbericht: X. Sprint\n:toc:\n")?;

    let user_chunked = &times
        .iter()
        .filter(|t| t.issue.is_some())
        .chunk_by(|t| &t.user.name);
    let mut iter = user_chunked.into_iter().peekable();

    while let Some((username, user_times)) = iter.next() {
        writeln!(
            wtr,
            "== {}: Entwickler\n\n- Zeitaufwand: {:.2}h ({})\n\n|===",
            username,
            timesum_per_user
                .get(username)
                .map(|sum| *sum as f64 / 3600.0)
                .unwrap_or(f64::NAN),
            timesum_per_user
                .get(username)
                .map(|sum| secs_to_h_min(*sum))
                .unwrap_or_default()
                .clear()
        )?;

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

            writeln!(
                wtr,
                "| +{}+ | {} | {:.2}%",
                group.label,
                urls_str,
                timesum_per_user
                    .get(username)
                    .map(|sum| (group.seconds as f64 / *sum as f64) * 100.0)
                    .unwrap_or(f64::NAN),
            )?;
        }

        writeln!(wtr, "|===")?;

        if iter.peek().is_some() {
            writeln!(wtr, "\n")?;
        }
    }

    Ok(())
}
