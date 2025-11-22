use anyhow::{Result, anyhow};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use clap::{Parser, Subcommand};
use colored::{ColoredString, Colorize};
use dotenvy::dotenv;
use gitlab::{
    GitlabBuilder, RestError,
    api::{ApiError, AsyncQuery, projects::issues::EditIssue},
};
use graphql_client::{GraphQLQuery, Response};
use reqwest::{
    Client,
    header::{self, HeaderMap, HeaderValue},
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{self, Write},
};
use time_spent::TimeSpentTimelogsNodes;
use tokio::join;

use crate::{
    adoc_aggregator::generate_adoc,
    issues::{
        compare_print_issues, fullpath_from_either, get_issues, issue_state_to_colored_string,
    },
    time_spent::TimeSpentTimelogsNodesIssue,
    types::AsIssueFilter,
};

mod adoc_aggregator;
mod issues;
mod types;

type ProjectID = String;
type GroupID = String;
type Time = DateTime<Utc>;
type UserID = String;

#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schema.json",
    query_path = "src/time_spent.graphql",
    response_derives = "Debug,Clone,Ord,PartialOrd,Eq,PartialEq"
)]
struct TimeSpent;

#[derive(Debug, clap::Args)]
#[group(required = true, multiple = false)]
struct PathEitherArg {
    /// {either} The numerical project ID, for example '2366'
    #[arg(short, long, env)]
    project_id: Option<u32>,

    /// {either} The numerical group ID, for example '4586'
    #[arg(short, long, env)]
    group_id: Option<u32>,
}

#[derive(Debug)]
struct PathEither {
    project_id: Option<String>,
    group_id: Option<String>,
}

/// Gitlab issue time tracking statistics helper using GraphQL
#[derive(Parser, Debug)]
#[command(author, version, about)]
struct Args {
    /// The access token for the Gitlab instance
    #[arg(long, env)]
    token: String,
    /// The Gitlab instance GraphQL URL
    #[arg(
        long,
        env,
        default_value = "https://gitlab.dit.htwk-leipzig.de/api/graphql"
    )]
    gql_url: String,

    #[clap(flatten)]
    path: PathEitherArg,

    /// Sum up multiple time bookings from one person for the same issue into one time
    #[arg(short, long, env, help_heading = "Data Options")]
    deduplicate: bool,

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

    /// Only include time bookings created since this date/time
    #[arg(long, env, value_parser = parse_datetime, help_heading = "Filter Options")]
    since: Option<chrono::DateTime<chrono::Utc>>,

    /// Only include time bookings created until this date/time
    #[arg(long, env, value_parser = parse_datetime, help_heading = "Filter Options")]
    until: Option<chrono::DateTime<chrono::Utc>>,

    /// Only include issues created since this date/time
    #[arg(long, env, value_parser = parse_datetime, help_heading = "Filter Options")]
    issues_since: Option<chrono::DateTime<chrono::Utc>>,

    /// Only include issues created until this date/time
    #[arg(long, env, value_parser = parse_datetime, help_heading = "Filter Options")]
    issues_until: Option<chrono::DateTime<chrono::Utc>>,

    /// Program mode. Defaults to 'times' if omitted
    #[command(subcommand)]
    mode: Option<Mode>,
}

#[derive(Debug, Subcommand, Clone)]
enum Mode {
    /// Show time booking entries (default)
    Times {
        /// Show URL for each issue
        #[arg(long, env, help_heading = "Other")]
        show_url: bool,
        /// Add missing assignees to all issues where a non-assigned person booked time
        #[arg(long, env, help_heading = "Other")]
        fix_assignees: bool,
    },
    /// Show time entries and also export CSV (requires --export <file.csv>)
    Csv {
        /// Export data to basic CSV (respects other options)
        #[arg(short, long, env, id = "file.csv")]
        export: Option<String>,
    },
    /// Show issues with/without time booking entries
    Issues,
    /// Print time bookings in AsciiDoc format to stdout
    Adoc {
        /// Optional export path, else stdout
        #[arg(short, long, env, id = "file.adoc")]
        export: Option<String>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    #[cfg(target_os = "windows")]
    unsafe {
        std::env::remove_var("USERNAME");
    }

    dotenv().ok();
    let args = Args::parse();

    validate_args(&args)?;

    let client = build_client(&args.token);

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
    let issues_fut = async {
        let fullpath = fullpath_from_either(&client, &args.gql_url, args.path).await?;
        get_issues(&client, &args.gql_url, fullpath)
            .await
            .map(|mut issues| {
                issues.retain(|issue| {
                    issue_matches(
                        issue,
                        &args.tags,
                        args.milestone.as_deref(),
                        args.tags_any,
                        args.issue,
                        args.issues_since,
                        args.issues_until,
                    )
                });

                issues.sort_by_key(|issue| issue.created_at);
                issues
            })
    };

    let mode = args.mode.unwrap_or(Mode::Times {
        show_url: false,
        fix_assignees: false,
    });

    match mode {
        Mode::Issues => {
            let (times_res, issues_res) = join!(times_fut, issues_fut);
            let (times, issues) = (times_res?, issues_res?);

            compare_print_issues(&times, &issues, false);
        }
        Mode::Adoc { export } => {
            let mut times = times_fut.await?;

            filter_times(
                &mut times,
                &args.tags,
                args.milestone.as_deref(),
                args.tags_any,
                args.issue,
                args.issues_since,
                args.issues_until,
                args.since,
                args.until,
            );

            if args.deduplicate {
                times = dedup_times(times);
            }

            sort_times(&mut times);
            let timesum_per_user = get_timesum_per_user(&times);

            generate_adoc(&times, &timesum_per_user, export)?;
        }
        Mode::Times {
            show_url,
            fix_assignees,
        } => {
            let mut times = times_fut.await?;

            filter_times(
                &mut times,
                &args.tags,
                args.milestone.as_deref(),
                args.tags_any,
                args.issue,
                args.issues_since,
                args.issues_until,
                args.since,
                args.until,
            );

            if args.deduplicate {
                times = dedup_times(times);
            }

            sort_times(&mut times);
            let timesum_per_user = get_timesum_per_user(&times);

            let booking_without_assignee_cases = print_times(&times, &timesum_per_user, show_url);
            if fix_assignees {
                add_missing_assignees_timebooking(
                    args.token.as_ref(),
                    &booking_without_assignee_cases,
                )
                .await?;
            } else if !booking_without_assignee_cases.is_empty() {
                println!("\nℹ️ Assignees können automatisch korrigiert werden mit --fix-assignees")
            }
        }
        Mode::Csv { export } => {
            let mut times = times_fut.await?;

            filter_times(
                &mut times,
                &args.tags,
                args.milestone.as_deref(),
                args.tags_any,
                args.issue,
                args.issues_since,
                args.issues_until,
                args.since,
                args.until,
            );

            if args.deduplicate {
                times = dedup_times(times);
            }

            sort_times(&mut times);
            let timesum_per_user = get_timesum_per_user(&times);

            generate_csv(&times, &timesum_per_user, export)?;
        }
    }

    Ok(())
}

fn validate_args(args: &Args) -> Result<()> {
    if let Some(since) = args.since
        && let Some(until) = args.until
        && since >= until
    {
        return Err(anyhow!("'--since' muss vor '--until' liegen"));
    };

    if let Some(issues_since) = args.issues_since
        && let Some(issues_until) = args.issues_until
        && issues_since >= issues_until
    {
        return Err(anyhow!("'--issues_since' muss vor '--issues_until' liegen"));
    }

    match args.mode {
        Some(Mode::Adoc { export: None }) | Some(Mode::Csv { export: None }) => {
            eprintln!("Warnung: Kein Export-Pfad angegeben, Ausgabe auf stdout\n");
        }
        _ => (),
    };

    Ok(())
}

async fn add_missing_assignees_timebooking(
    token: &str,
    booking_without_assignee_cases: &[&TimeSpentTimelogsNodes],
) -> Result<()> {
    if booking_without_assignee_cases.is_empty() {
        return Ok(());
    }

    let mut add_assignees_per_issue: BTreeMap<TimeSpentTimelogsNodesIssue, BTreeSet<u32>> =
        BTreeMap::new();

    for booking in booking_without_assignee_cases {
        let issue = booking.issue.as_ref().unwrap().clone();
        let user_id = booking
            .user
            .id
            .split('/')
            .next_back()
            .unwrap()
            .parse::<u32>()
            .unwrap();

        add_assignees_per_issue
            .entry(issue)
            .or_default()
            .insert(user_id);
    }

    println!(
        "\nKorrigiere {} Issues ({} Assignees)...",
        add_assignees_per_issue.len(),
        booking_without_assignee_cases.len()
    );

    let client = GitlabBuilder::new("gitlab.dit.htwk-leipzig.de", token)
        .build_async()
        .await?;

    for (i, (issue, missing_assignees)) in add_assignees_per_issue.iter().enumerate() {
        eprint!(
            "\r\x1B[2KIssue {} von {}... ",
            i + 1,
            add_assignees_per_issue.len()
        );

        let project_id: u64 = issue.project_id.unwrap().try_into().unwrap();
        let issue_id: u64 = issue.iid.parse().unwrap();

        let mut assignees = get_assignee_ids(issue).unwrap_or_default();
        assignees.extend(missing_assignees);

        let endpoint = EditIssue::builder()
            .project(project_id)
            .issue(issue_id)
            .assignee_ids(assignees.iter().map(|id| Into::<u64>::into(*id)))
            .build()?;

        let res: Result<serde_json::Value, ApiError<RestError>> =
            endpoint.query_async(&client).await;
        if let Err(e) = res {
            eprintln!("{}: {e} (ist das Repo archiviert?)", issue.web_url);
        }
    }

    println!();
    Ok(())
}

fn parse_datetime(s: &str) -> Result<DateTime<Utc>, String> {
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
            .and_hms_opt(0, 0, 0)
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

fn generate_csv(
    times: &[TimeSpentTimelogsNodes],
    timesums_per_user: &BTreeMap<String, i64>,
    export_path: Option<String>,
) -> Result<()> {
    let wtr_impl: Box<dyn Write> = match export_path {
        Some(path) => Box::new(File::create(path)?),
        None => Box::new(io::stdout()),
    };
    let mut wtr = csv::Writer::from_writer(wtr_impl);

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
                    timesums_per_user
                        .get(&time.user.name)
                        .map(|sum| *sum as f64 / 3600.0)
                        .unwrap_or(f64::NAN)
                ),
                anteil_an_nutzerstunden_prozent: format!(
                    "{:.2}",
                    timesums_per_user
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

fn get_assignee_ids(issue: &time_spent::TimeSpentTimelogsNodesIssue) -> Option<Vec<u32>> {
    issue
        .assignees
        .as_ref()
        .and_then(|ass| ass.nodes.as_ref())
        .map(|nodes| {
            nodes
                .iter()
                .flatten()
                .map(|node| {
                    node.id
                        .clone()
                        .split('/')
                        .next_back()
                        .unwrap()
                        .parse::<u32>()
                        .unwrap()
                })
                .collect::<Vec<_>>()
        })
}

// eh
#[allow(clippy::too_many_arguments)]
fn filter_times(
    times: &mut Vec<TimeSpentTimelogsNodes>,
    tags: &[String],
    milestone: Option<&str>,
    tags_any: bool,
    issue_number: Option<i32>,
    issues_since: Option<DateTime<Utc>>,
    issues_until: Option<DateTime<Utc>>,
    bookings_since: Option<DateTime<Utc>>,
    bookings_until: Option<DateTime<Utc>>,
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
            issues_until,
        ),
    });

    if let Some(booking_since) = bookings_since {
        times.retain(|entry| entry.spent_at.unwrap_or_default() >= booking_since)
    }
    if let Some(booking_until) = bookings_until {
        times.retain(|entry| entry.spent_at.unwrap_or_default() <= booking_until)
    }
}

fn issue_matches(
    issue: &AsIssueFilter,
    tags: &[String],
    milestone: Option<&str>,
    tags_any: bool,
    issue_number: Option<i32>,
    issues_since: Option<DateTime<Utc>>,
    issues_until: Option<DateTime<Utc>>,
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

    let since_match = match issues_since {
        None => true,
        Some(issues_since) => issue.created_at >= issues_since,
    };

    let until_match = match issues_until {
        None => true,
        Some(issues_until) => issue.created_at <= issues_until,
    };

    issue_match && tags_match && milestone_match && since_match && until_match
}

fn sort_times(times: &mut [TimeSpentTimelogsNodes]) {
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

fn dedup_times(times: Vec<TimeSpentTimelogsNodes>) -> Vec<TimeSpentTimelogsNodes> {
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

fn print_times<'a>(
    times: &'a [TimeSpentTimelogsNodes],
    timesums_per_user: &BTreeMap<String, i64>,
    show_url: bool,
) -> Vec<&'a TimeSpentTimelogsNodes> {
    let mut total_secs = 0;
    let mut orphaned_bookings: Vec<(String, i64)> = Vec::new();
    // i'm not creating a struct for this
    let mut mergerequest_bookings: Vec<(String, String, String, i64)> = Vec::new();
    let mut booking_without_assignee_cases: Vec<&TimeSpentTimelogsNodes> = Vec::new();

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

fn build_client(token: &str) -> Client {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {}", token)).unwrap(),
    );

    Client::builder().default_headers(headers).build().unwrap()
}
