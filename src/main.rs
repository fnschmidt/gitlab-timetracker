use anyhow::{Result, anyhow};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use clap::Parser;
use colored::{ColoredString, Colorize};
use csv::Writer;
use dotenvy::dotenv;
use graphql_client::{GraphQLQuery, Response};
use itertools::Itertools;
use reqwest::{
    Client,
    header::{self, HeaderMap, HeaderValue},
};
use std::{collections::BTreeMap, fs::File};
use time_spent::TimeSpentTimelogsNodes;
use tokio::join;

use crate::{
    dedup::get_issue_cat_table,
    issues::{
        compare_print_issues, fullpath_from_either, get_issues, issue_state_to_colored_string,
    },
    types::AsIssueFilter,
};

mod dedup;
mod issues;
mod types;

type ProjectID = String;
type GroupID = String;
type Time = DateTime<Utc>;

#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schema.json",
    query_path = "src/time_spent.graphql",
    response_derives = "Debug,Clone"
)]
struct TimeSpent;

#[derive(Debug, clap::Args)]
#[group(required = true, multiple = false)]
struct PathEither {
    /// {either} The numerical project ID, for example '2366'
    #[arg(short, long, env)]
    project_id: Option<String>,

    /// {either} The numerical group ID, for example '4586'
    #[arg(short, long, env)]
    group_id: Option<String>,
}

/// Gitlab issue time tracking statistics helper using GraphQL
#[derive(Parser, Debug)]
#[command(author, version, about)]
struct Args {
    /// The access token for the Gitlab instance
    #[arg(long, env)]
    token: Option<String>,
    /// The Gitlab instance GraphQL URL
    #[arg(
        long,
        env,
        default_value = "https://gitlab.dit.htwk-leipzig.de/api/graphql"
    )]
    gql_url: String,

    #[clap(flatten)]
    path: PathEither,

    /// Merge multiple time bookings from one person for the same issue into one time
    #[arg(short, long, env, help_heading = "Data Options")]
    deduplicate: bool,

    /// Export data to basic CSV (respects other options)
    #[arg(short, long, env, id = "file.csv", help_heading = "Data Options")]
    export: Option<String>,

    /// Print data as AsciiDoc table entries
    #[arg(short, long, env, help_heading = "Data Options")]
    adoc: bool,

    /// Filter by user
    #[arg(short, long, env, help_heading = "Filter Options")]
    username: Option<String>,

    /// Filter by issue tag
    #[arg(short, long, env, help_heading = "Filter Options")]
    tags: Vec<String>,

    /// When multiple tags are passed, use logical OR instead of AND (any tag must be present instead of all)
    #[arg(long, env, help_heading = "Filter Options")]
    tags_any: bool,

    /// Filter by issue milestone
    #[arg(short, long, env, help_heading = "Filter Options")]
    milestone: Option<String>,

    /// Filter for a single issue [n]umber
    #[arg(short = 'n', long, env, help_heading = "Filter Options")]
    issue: Option<i32>,

    /// Only include time bookings created since this date/time (interpreted as local time)
    #[arg(short, long, env, value_parser = parse_since, help_heading = "Filter Options")]
    since: Option<chrono::DateTime<chrono::Utc>>,

    /// Only include issues created since this date/time (interpreted as local time)
    #[arg(long, env, value_parser = parse_since, help_heading = "Filter Options")]
    issues_since: Option<chrono::DateTime<chrono::Utc>>,

    /// Show URL for each issue
    #[arg(long, env, help_heading = "Other")]
    show_url: bool,

    /// List which issues have or don't have bookings (respects filter options)
    #[arg(long, env, help_heading = "Other")]
    issues: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    #[cfg(target_os = "windows")]
    unsafe {
        std::env::remove_var("USERNAME");
    }

    dotenv().ok();
    let args = Args::parse();
    let client = build_client(args.token.as_deref());

    let gitlab_path = PathEither {
        project_id: args
            .path
            .project_id
            .as_ref()
            .map(|pid| format!("gid://gitlab/Project/{}", pid)),
        group_id: args
            .path
            .group_id
            .as_ref()
            .map(|gid| format!("gid://gitlab/Group/{}", gid)),
    };

    let times_fut = get_times(&client, &args.gql_url, &gitlab_path, args.username.as_ref());

    if args.issues {
        let issues_fut = async {
            let fullpath = fullpath_from_either(&client, &args.gql_url, args.path).await?;
            get_issues(&client, &args.gql_url, fullpath).await
        };

        let (times_res, issues_res) = join!(times_fut, issues_fut);
        let (times, mut issues) = (times_res?, issues_res?);

        issues.retain(|issue| {
            issue_matches(
                issue,
                &args.tags,
                args.milestone.as_deref(),
                args.tags_any,
                args.issue,
                args.issues_since,
            )
        });

        issues.sort_by_key(|issue| issue.created_at);

        compare_print_issues(&times, &issues, args.show_url);
    } else {
        let mut times = times_fut.await?;

        filter_times(
            &mut times,
            &args.tags,
            args.milestone.as_deref(),
            args.tags_any,
            args.issue,
            args.issues_since,
            args.since,
        );

        if args.deduplicate {
            times = dedup_times(times);
        }

        sort_times(&mut times);
        let timesum_per_user = get_timesum_per_user(&times);

        if args.adoc {
            print_adoc(&times, &timesum_per_user);
        } else {
            print_times(&times, &timesum_per_user, args.show_url);
        }

        if let Some(csv_path) = args.export {
            write_csv(&csv_path, &times, &timesum_per_user)?
        }
    }

    Ok(())
}

fn parse_since(s: &str) -> Result<DateTime<Utc>, String> {
    // Try parsing "YYYY-MM-DD HH:MM"
    if let Ok(naive_dt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M") {
        Ok(Local
            .from_local_datetime(&naive_dt)
            .single()
            .ok_or("Ambiguous or invalid local time")?
            .with_timezone(&Utc))
    }
    // Try parsing "YYYY-MM-DD"
    else if let Ok(naive_date) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        let naive_dt = naive_date
            .and_hms_opt(6, 0, 0)
            .ok_or("Invalid date, couldn't construct time")?;
        Ok(Local
            .from_local_datetime(&naive_dt)
            .single()
            .ok_or("Ambiguous or invalid local time")?
            .with_timezone(&Utc))
    } else {
        Err("Expected format: 'YYYY-MM-DD' or 'YYYY-MM-DD HH:MM'".into())
    }
}

fn get_timesum_per_user(times: &[TimeSpentTimelogsNodes]) -> BTreeMap<String, i64> {
    let mut result = BTreeMap::new();

    for time in times {
        *result.entry(time.user.name.clone()).or_insert(0) += time.time_spent;
    }

    result
}

fn write_csv(
    csv_path: &str,
    times: &[TimeSpentTimelogsNodes],
    timesums_per_user: &BTreeMap<String, i64>,
) -> Result<()> {
    let file = File::create(csv_path)?;
    let mut wtr = Writer::from_writer(file);

    wtr.write_record([
        "Person",
        "Gitlab-ID",
        "Issue",
        "URL",
        "Issue erstellt",
        "Issuestatus",
        "Titel",
        "Ist KEIN Assignee",
        "Zeitbuchung-Kommentar",
        "Stunden",
        "Issue-Zeitschätzung",
        "Issue-Stunden total",
        "Summe Nutzerstunden",
        "Anteil an Nutzerstunden (%)",
    ])?;

    for time in times {
        if let Some(issue) = &time.issue {
            let assignees = get_assignees(issue);

            let is_assignee = assignees
                .map(|asg| asg.iter().any(|s| s == &time.user.name))
                .unwrap_or(false);

            wtr.write_record(&[
                time.user.name.to_string(),
                time.user.username.to_string(),
                issue.iid.to_string(),
                issue.web_url.to_string(),
                issue.created_at.with_timezone(&Local).to_rfc3339(),
                issue_state_to_colored_string(&issue.state)
                    .escape_default()
                    .to_string(),
                issue.title.to_string(),
                (if is_assignee { "" } else { "X" }).to_string(),
                time.summary
                    .as_ref()
                    .map(|s| s.to_string())
                    .unwrap_or_default(),
                format!("{:.2}", time.time_spent as f64 / 3600.0),
                format!("{:.2}", issue.time_estimate as f64 / 3600.0),
                format!("{:.2}", issue.total_time_spent as f64 / 3600.0),
                format!(
                    "{:.2}",
                    timesums_per_user
                        .get(&time.user.name)
                        .map(|sum| *sum as f64 / 3600.0)
                        .unwrap_or(f64::NAN)
                ),
                format!(
                    "{:.2}",
                    timesums_per_user
                        .get(&time.user.name)
                        .map(|sum| time.time_spent as f64 / *sum as f64 * 100.0)
                        .unwrap_or(f64::NAN)
                ),
            ])?;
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

fn filter_times(
    times: &mut Vec<TimeSpentTimelogsNodes>,
    tags: &[String],
    milestone: Option<&str>,
    tags_any: bool,
    issue_number: Option<i32>,
    issues_since: Option<DateTime<Utc>>,
    bookings_since: Option<DateTime<Utc>>,
) {
    times.retain(|entry| match &entry.issue {
        None => true, // keep any booking without issue, so that the merge request booking warning is always shown
        Some(issue) => issue_matches(
            &issue.into(),
            tags,
            milestone,
            tags_any,
            issue_number,
            issues_since,
        ),
    });

    if let Some(booking_since) = bookings_since {
        times.retain(|entry| entry.spent_at.unwrap_or_default() >= booking_since)
    }
}

fn issue_matches(
    issue: &AsIssueFilter,
    tags: &[String],
    milestone: Option<&str>,
    tags_any: bool,
    issue_number: Option<i32>,
    issues_since: Option<DateTime<Utc>>,
) -> bool {
    let issue_match = match issue_number {
        None => true,
        Some(issue_number) => issue.iid == issue_number,
    };

    let tags_match = match tags.is_empty() {
        true => true,
        false => match tags_any {
            true => tags.iter().any(|tag| issue.labels.contains(tag)),
            false => tags.iter().all(|tag| issue.labels.contains(tag)),
        },
    };

    let milestone_match = match milestone {
        None => true,
        Some(milestone) => issue
            .milestone
            .as_ref()
            .map(|m| m == milestone)
            .unwrap_or(false),
    };

    let timestamp_match = match issues_since {
        None => true,
        Some(issues_since) => issue.created_at >= issues_since,
    };

    issue_match && tags_match && milestone_match && timestamp_match
}

fn sort_times(times: &mut [TimeSpentTimelogsNodes]) {
    times.sort_by_key(|t| {
        let iss_created_at = t
            .issue
            .as_ref()
            .map(|issue| issue.created_at)
            .unwrap_or_default();

        (t.user.name.clone(), iss_created_at)
    });
}

fn dedup_times(times: Vec<TimeSpentTimelogsNodes>) -> Vec<TimeSpentTimelogsNodes> {
    let mut map: BTreeMap<(String, String), TimeSpentTimelogsNodes> = BTreeMap::new();

    for entry in times {
        let issue_id_str = entry
            .issue
            .as_ref()
            .map(|issue| issue.web_url.as_str())
            .unwrap_or("?")
            .to_string();
        // stellar
        let key = (issue_id_str, entry.user.name.clone());

        map.entry(key)
            .and_modify(|e| e.time_spent += entry.time_spent)
            .or_insert(entry);
    }

    map.into_values().collect()
}

fn print_times(
    times: &[TimeSpentTimelogsNodes],
    timesums_per_user: &BTreeMap<String, i64>,
    show_url: bool,
) {
    let mut total_secs = 0;
    let mut orphaned_bookings: Vec<(String, i64)> = Vec::new();
    // i'm not creating a struct for this
    let mut mergerequest_bookings: Vec<(String, String, String, i64)> = Vec::new();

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
            timesums_per_user
                .get(&time.user.name)
                .map(|sum| (time.time_spent as f64 / *sum as f64) * 100.0)
                .unwrap_or(f64::NAN),
            timesums_per_user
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
        "\n\nSumme: {}min ({}){}",
        total_secs / 60,
        secs_to_h_min(total_secs),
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
}

fn print_adoc(times: &[TimeSpentTimelogsNodes], timesums_per_user: &BTreeMap<String, i64>) {
    let map = get_issue_cat_table();

    let times_mapped = times
        .iter()
        .map(|t| {
            let mut thing = t.clone();
            let web_url = thing.issue.as_ref().map(|i| i.web_url.clone());

            if web_url.is_some() {
                // find the category by issue url
                let map_entry = map
                    .iter()
                    .find(|(_, issues)| issues.contains(web_url.as_ref().unwrap()));

                // issue has a cat map
                if let Some((new_name, cat_issues)) = map_entry {
                    let mut bruh = String::new();
                    // get new "issue url" aka list of issue urls and ids
                    for fuck in cat_issues {
                        let iid = fuck.split("/").last().unwrap();
                        bruh += &format!("{}[#{}] ", fuck, iid);
                    }
                    bruh = bruh.trim().to_string();

                    if let Some(ref mut issue) = thing.issue {
                        issue.title = new_name.to_string();
                        issue.web_url = bruh;
                    }
                    // thing.issue.unwrap().title = new_name.to_string();
                    // thing.issue.unwrap().web_url = bruh
                }

                // // // if let Some(v) = map.get(&web_url.unwrap()) {
                // // //     thing.issue.unwrap().title = v.to_string()
                // // // }
            }
            thing
        })
        .collect::<Vec<_>>();

    let mut times_mapped = dedup_times(times_mapped);
    sort_times(&mut times_mapped);

    let chunked = times_mapped.iter().chunk_by(|t| &t.user.name);
    let mut iter = chunked.into_iter().peekable();

    while let Some((username, group)) = iter.next() {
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

        for time in group {
            let issue = match &time.issue {
                Some(issue) => issue,
                None => {
                    continue;
                }
            };

            println!(
                "| +{}+ | {}{} | {:.2}%",
                issue.title,
                issue.web_url,
                // no self respect
                if issue.web_url.ends_with(']') {
                    "".to_string()
                } else {
                    format!("[#{}]", issue.iid)
                },
                timesums_per_user
                    .get(&time.user.name)
                    .map(|sum| (time.time_spent as f64 / *sum as f64) * 100.0)
                    .unwrap_or(f64::NAN),
            )
        }
        println!("|===");

        if iter.peek().is_some() {
            println!("\n");
        }
    }
}

async fn get_times(
    client: &Client,
    gql_url: &str,
    path: &PathEither,
    username: Option<&String>,
) -> Result<Vec<TimeSpentTimelogsNodes>> {
    let mut results = Vec::new();

    let mut has_next_page = true;
    let mut after_cursor: Option<String> = None;

    let mut total_notes: Option<i64> = None;
    let mut notes_fetched = 0;

    while has_next_page {
        let ts_variables = time_spent::Variables {
            username: username.cloned(),
            project_id: path.project_id.clone(),
            group_id: path.group_id.clone(),
            after: after_cursor.clone(),
        };

        let request_body = TimeSpent::build_query(ts_variables);

        let res = client
            .post(gql_url)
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

fn secs_to_h_min(secs: i64) -> ColoredString {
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

fn build_client(token: Option<&str>) -> Client {
    let mut headers = HeaderMap::new();
    if let Some(token) = token {
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", token)).unwrap(),
        );
    }

    Client::builder().default_headers(headers).build().unwrap()
}
