use crate::{
    PathEither, TimeSpent,
    issues::issue_state_to_colored_string,
    time_spent::{self, TimeSpentTimelogsNodes},
};
use anyhow::{Result, anyhow};
use chrono::Local;
use colored::{ColoredString, Colorize};
use graphql_client::{GraphQLQuery, Response};
use reqwest::Client;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Write},
};

#[derive(Serialize)]
struct CsvRow {
    #[serde(rename = "Person")]
    person: String,
    #[serde(rename = "Gitlab-ID")]
    gitlab_id: String,
    #[serde(rename = "Issue")]
    issue: String,
    #[serde(rename = "URL")]
    url: String,
    #[serde(rename = "Issue erstellt")]
    issue_erstellt: String,
    #[serde(rename = "Issuestatus")]
    issuestatus: String,
    #[serde(rename = "Titel")]
    titel: String,
    #[serde(rename = "Ist KEIN Assignee")]
    ist_kein_assignee: String,
    #[serde(rename = "Zeitbuchung-Kommentar")]
    zeitbuchung_kommentar: String,
    #[serde(rename = "Stunden")]
    stunden: String,
    #[serde(rename = "Issue-Zeitschätzung")]
    issue_zeitschaetzung: String,
    #[serde(rename = "Issue-Stunden total")]
    issue_stunden_total: String,
    #[serde(rename = "Summe Nutzerstunden")]
    summe_nutzerstunden: String,
    #[serde(rename = "Anteil an Nutzerstunden (%)")]
    anteil_an_nutzerstunden_prozent: String,
}

pub async fn get_times(
    client: &Client,
    instance: &str,
    path: &PathEither,
    username: Option<&String>,
) -> Result<Vec<TimeSpentTimelogsNodes>> {
    let mut results = Vec::new();

    let mut has_next_page = true;
    let mut after_cursor: Option<String> = None;

    let mut total_notes: Option<i64> = None;
    let mut notes_fetched = 0;

    eprint!("Lade Zeitbuchungen...");

    while has_next_page {
        let ts_variables = time_spent::Variables {
            username: username.cloned(),
            project_id: path.project_id.clone(),
            group_id: path.group_id.clone(),
            after: after_cursor.clone(),
        };

        let request_body = TimeSpent::build_query(ts_variables);

        let res = client
            .post(format!("{instance}/api/graphql"))
            .json(&request_body)
            .send()
            .await?
            .error_for_status()?;

        let response_body: Response<time_spent::ResponseData> = res.json().await?;

        if let Some(timelogs) = response_body.data.and_then(|data| data.timelogs) {
            if total_notes.is_none() {
                total_notes = Some(timelogs.count);
            }

            if let Some(nodes) = timelogs.nodes {
                notes_fetched += nodes.len() as i64;
                for timelog in nodes.into_iter().flatten() {
                    results.push(timelog);
                }

                if notes_fetched != total_notes.unwrap() {
                    eprint!(
                        "\r\x1B[2KLade Zeitbuchungen... {}%",
                        notes_fetched * 100 / total_notes.unwrap()
                    );
                }
            } else {
                eprintln!("no nodes in timespent response")
            }

            let page_info = timelogs.page_info;
            has_next_page = page_info.has_next_page;
            after_cursor = page_info.end_cursor;
        } else {
            return Err(anyhow!("GraphQL error: {:?}", response_body.errors));
        }
    }

    // got all data - clear line
    eprint!("\r\x1B[2K");

    assert!(total_notes.unwrap() == notes_fetched);

    Ok(results)
}

pub fn sort_times(times: &mut [TimeSpentTimelogsNodes]) {
    times.sort_by_key(|t| {
        let iss_title = t
            .issue
            .as_ref()
            // .map(|issue| issue.created_at)
            .map(|issue| issue.title.to_string())
            .unwrap_or_default();

        (t.user.name.clone(), iss_title)
    });
}

pub fn dedup_times(times: Vec<TimeSpentTimelogsNodes>) -> Vec<TimeSpentTimelogsNodes> {
    let mut map: BTreeMap<(String, String, String), TimeSpentTimelogsNodes> = BTreeMap::new();

    for entry in times {
        let issue_id_str = entry
            .issue
            .as_ref()
            .map(|issue| issue.web_url.as_str())
            .unwrap_or("?")
            .to_string();
        // stellar
        let key = (
            issue_id_str,
            entry.user.name.clone(),
            entry.summary.clone().unwrap_or_default(),
        );

        map.entry(key)
            .and_modify(|e| e.time_spent += entry.time_spent)
            .or_insert(entry);
    }

    map.into_values().collect()
}

pub fn get_timesum_per_user(times: &[TimeSpentTimelogsNodes]) -> BTreeMap<String, i64> {
    let mut result = BTreeMap::new();

    for time in times {
        *result.entry(time.user.name.clone()).or_insert(0) += time.time_spent;
    }

    result
}

pub fn print_times(
    times: &[TimeSpentTimelogsNodes],
    show_url: bool,
) -> Vec<&TimeSpentTimelogsNodes> {
    let mut total_secs = 0;
    let mut orphaned_bookings: Vec<(String, i64)> = Vec::new();
    // i'm not creating a struct for this
    let mut mergerequest_bookings: Vec<(String, String, String, i64)> = Vec::new();
    let mut booking_without_assignee_cases: Vec<&TimeSpentTimelogsNodes> = Vec::new();
    let timesum_per_user = get_timesum_per_user(times);

    for time in times {
        // println!("{:?}: {:?}", time.spent_at.unwrap(), time.summary);
        // continue;

        let issue = match &time.issue {
            Some(issue) => issue,
            None => {
                match time.merge_request.as_ref() {
                    Some(mr) => mergerequest_bookings.push((
                        time.user.name.clone(),
                        mr.iid.clone(),
                        mr.name.as_deref().unwrap_or("MR-Name fehlt?").to_string(),
                        time.time_spent,
                    )),
                    None => orphaned_bookings.push((time.user.name.clone(), time.time_spent)),
                }
                continue;
            }
        };

        total_secs += time.time_spent;

        println!(
            "\n{} ({}) hat {} ({:.2}% von {:.2}h) gebucht auf",
            time.user.name.green(),
            time.user.username,
            secs_to_h_min(time.time_spent),
            timesum_per_user
                .get(&time.user.name)
                .map(|sum| (time.time_spent as f64 / *sum as f64) * 100.0)
                .unwrap_or(f64::NAN),
            timesum_per_user
                .get(&time.user.name)
                .map(|sum| *sum as f64 / 3600.0)
                .unwrap_or(f64::NAN)
        );

        let assignees = get_assignees(issue);

        let assignee_text = match assignees {
            Some(ref asg) if !asg.is_empty() => asg.join(", ").blue(),
            _ => "keine".red(),
        }
        .bold();

        let status = issue_state_to_colored_string(&issue.state);

        println!(
            "  #{}: {:?} [erstellt {}, {}] (Geschätzt: {}, Gebucht: {}, Issueautor: {}, Assignees: {})",
            issue.iid,
            issue.title,
            issue.created_at.with_timezone(&Local).format("%d.%m.%Y"),
            status,
            secs_to_h_min(issue.time_estimate),
            secs_to_h_min(issue.total_time_spent),
            issue.author.name.bright_blue(),
            assignee_text
        );
        if show_url {
            println!("  {}", issue.web_url);
        };

        // gitlab graphql pretends it returns Option<String> but its never None, just Some("")
        if let Some(summary) = &time.summary
            && !summary.is_empty()
        {
            println!(" '{}'", summary.green())
        }

        if assignees.is_none()
            || !assignees
                .as_ref()
                .is_some_and(|asg| asg.iter().any(|s| s == &time.user.name))
        {
            booking_without_assignee_cases.push(time);
            println!(
                "{}",
                format!(
                    "  {} hat Zeit gebucht, ist aber kein Assignee",
                    &time.user.name
                )
                .red()
            );
        }
    }

    if !orphaned_bookings.is_empty() {
        println!(
            "{}",
            "\n ⚠️  (Verwaiste) Zeitbuchungen ohne verknüpftem Issue:".yellow()
        );
        for booking in &orphaned_bookings {
            println!("  {} - {}", booking.0, secs_to_h_min(booking.1))
        }
    }

    if !mergerequest_bookings.is_empty() {
        println!("{}", "\n ⚠️  Zeitbuchungen auf Merge Requests:".yellow());
        for booking in &mergerequest_bookings {
            // clean code
            println!(
                "  {}: !{}: {} - {}",
                booking.0,
                booking.1,
                booking.2,
                secs_to_h_min(booking.3)
            )
        }
    }

    println!(
        "\n\nSumme: {} ({}min){}",
        secs_to_h_min(total_secs),
        total_secs / 60,
        match (
            orphaned_bookings.is_empty(),
            mergerequest_bookings.is_empty()
        ) {
            (true, true) => "",
            (true, false) => " (⚠️ ohne Merge Request-Zeiten)",
            (false, true) => " (⚠️ ohne verwaisten Zeiten)",
            (false, false) => " (⚠️ ohne verwaisten und MR-Zeiten)",
        }
    );

    booking_without_assignee_cases
}

pub fn generate_csv(times: &[TimeSpentTimelogsNodes], export_path: Option<String>) -> Result<()> {
    let wtr_impl: Box<dyn Write> = match export_path {
        Some(path) => Box::new(File::create(path)?),
        None => Box::new(io::stdout()),
    };
    let mut wtr = csv::Writer::from_writer(wtr_impl);

    let timesum_per_user = get_timesum_per_user(times);

    for time in times {
        if let Some(issue) = &time.issue {
            let assignees = get_assignees(issue);
            let is_assignee = assignees
                .map(|asg| asg.iter().any(|s| s == &time.user.name))
                .unwrap_or(false);

            let row = CsvRow {
                person: time.user.name.to_string(),
                gitlab_id: time.user.username.to_string(),
                issue: issue.iid.to_string(),
                url: issue.web_url.to_string(),
                issue_erstellt: issue.created_at.with_timezone(&Local).to_rfc3339(),
                issuestatus: issue_state_to_colored_string(&issue.state)
                    .escape_default()
                    .to_string(),
                titel: issue.title.to_string(),
                ist_kein_assignee: if is_assignee {
                    String::new()
                } else {
                    "X".to_string()
                },
                zeitbuchung_kommentar: time
                    .summary
                    .as_ref()
                    .map(|s| s.to_string())
                    .unwrap_or_default(),
                stunden: format!("{:.2}", time.time_spent as f64 / 3600.0),
                issue_zeitschaetzung: format!("{:.2}", issue.time_estimate as f64 / 3600.0),
                issue_stunden_total: format!("{:.2}", issue.total_time_spent as f64 / 3600.0),
                summe_nutzerstunden: format!(
                    "{:.2}",
                    timesum_per_user
                        .get(&time.user.name)
                        .map(|sum| *sum as f64 / 3600.0)
                        .unwrap_or(f64::NAN)
                ),
                anteil_an_nutzerstunden_prozent: format!(
                    "{:.2}",
                    timesum_per_user
                        .get(&time.user.name)
                        .map(|sum| time.time_spent as f64 / *sum as f64 * 100.0)
                        .unwrap_or(f64::NAN)
                ),
            };

            wtr.serialize(row)?;
        }
    }

    Ok(())
}

fn get_assignees(issue: &time_spent::TimeSpentTimelogsNodesIssue) -> Option<Vec<String>> {
    issue
        .assignees
        .as_ref()
        .and_then(|ass| ass.nodes.as_ref())
        .map(|nodes| {
            nodes
                .iter()
                .flatten()
                .map(|node| node.name.clone())
                .collect::<Vec<String>>()
        })
}

pub fn secs_to_h_min(secs: i64) -> ColoredString {
    if secs < 30 {
        return "/".green().bold();
    }

    let t_mins = (secs as f64 / 60.0).round() as i32;
    let mins = t_mins % 60;
    let hours = (t_mins - mins) / 60;

    let mut output = String::new();
    if hours != 0 {
        output += &format!("{}h", hours);
    }
    if mins != 0 {
        if !output.is_empty() {
            output += " ";
        }

        output += &format!("{}m", mins)
    }

    output.green().bold()
}
