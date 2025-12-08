use anyhow::{Result, anyhow};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use clap::{Parser, Subcommand, ValueEnum};
use dotenvy::dotenv;
use graphql_client::GraphQLQuery;
use reqwest::{
    Client,
    header::{self, HeaderMap, HeaderValue},
};
use tokio::join;
use url::Url;

use crate::{
    adoc_aggregator::generate_adoc,
    gitlab_api_calls::add_missing_assignees_timebooking,
    graph::generate_puml_graph,
    issues::{compare_print_issues, filter_times, fullpath_from_either, get_issues, issue_matches},
    time_bookings::{dedup_times, generate_csv, get_times, print_times, sort_times},
};

mod adoc_aggregator;
mod gitlab_api_calls;
mod graph;
mod issues;
mod time_bookings;
mod types;

type ProjectID = String;
type GroupID = String;
type Time = DateTime<Utc>;
type UserID = String;

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
enum ExcludeRelation {
    Relates,
    Child,
    Blocks,
}

type WorkItemID = String;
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
    #[arg(long, env, default_value = "https://gitlab.dit.htwk-leipzig.de")]
    instance: Url,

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
    /// Export time entries as CSV (stdout or --export <file.csv>)
    Csv {
        /// Optional CSV file path
        #[arg(short, long, env, id = "file.csv")]
        export: Option<String>,
    },
    /// Show issues with/without time booking entries
    Issues,
    /// Export time entries in AsciiDoctor format (stdout or --export <file.adoc>)
    Adoc {
        /// Optional adoc file path [env: EXPORT=]
        #[arg(short, long, env, id = "file.adoc")]
        export: Option<String>,
    },
    /// Create a PlantUML graph for the (filtered) issues, including Related to/Blocked by/Children-of edges
    IssueGraph {
        #[arg(short, long, env, id = "file.plantuml")]
        export: Option<String>,
        /// Exclude specific edge types from the graph. Can be passed multiple times.
        #[arg(long, env, help_heading = "Filter Options")]
        exclude: Vec<ExcludeRelation>,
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

    let times_fut = get_times(
        &client,
        args.instance.as_str(),
        &gitlab_path,
        args.username.as_ref(),
    );
    let issues_fut = async {
        let fullpath = fullpath_from_either(&client, args.instance.as_str(), args.path).await?;
        get_issues(&client, args.instance.as_str(), fullpath)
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
        show_url: true,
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
            generate_adoc(&times, export)?;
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
            let booking_without_assignee_cases = print_times(&times, show_url);
            if fix_assignees {
                add_missing_assignees_timebooking(
                    args.instance.as_str(),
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
            generate_csv(&times, export)?;
        }
        Mode::IssueGraph { export, exclude } => {
            eprintln!("Lade Issues...");
            let (times_res, issues_res) = join!(times_fut, issues_fut);
            let (times, issues) = (times_res?, issues_res?);

            generate_puml_graph(
                &client,
                args.instance.as_str(),
                &issues,
                &times,
                export,
                &exclude,
            )
            .await?;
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
        Some(Mode::Adoc { export: None })
        | Some(Mode::Csv { export: None })
        | Some(Mode::IssueGraph { export: None, .. }) => {
            eprintln!("Warnung: Kein Export-Pfad angegeben, Ausgabe auf stdout\n");
        }
        _ => (),
    };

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

fn build_client(token: &str) -> Client {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {}", token)).unwrap(),
    );

    Client::builder().default_headers(headers).build().unwrap()
}
