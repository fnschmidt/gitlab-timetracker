use std::collections::BTreeMap;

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
            ],
        ),
        (
            "Sponsorenmeeting",
            vec![
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/211",
                "https://gitlab.dit.htwk-leipzig.de/projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv/-/issues/213",
            ],
        ),
        // ...
    ];

    let urls_flattened = data.iter().flat_map(|thing| &thing.1);
    let mut seen = std::collections::HashSet::new();
    for u in urls_flattened {
        if !seen.insert(*u) {
            panic!("duplicate issue url {}", *u);
        }

        if u.is_empty() {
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
