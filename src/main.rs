use anyhow::{Result, anyhow};
use clap::Parser;
use colored::{ColoredString, Colorize};
use csv::Writer;
use dotenvy::dotenv;
use graphql_client::{GraphQLQuery, Response};
use reqwest::{
    Client,
    header::{self, HeaderMap, HeaderValue},
};
use std::{collections::BTreeMap, fs::File};
use time_spent::TimeSpentTimelogsNodes;

#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schema.json",
    query_path = "src/project_search.graphql",
    response_derives = "Debug"
)]
struct ProjectSearch;

type ProjectID = String;

#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schema.json",
    query_path = "src/person_times.graphql",
    response_derives = "Debug"
)]
struct TimeSpent;

#[derive(Debug, clap::Args)]
#[group(required = true, multiple = false)]
pub struct ProjectEither {
    /// (faster) The numerical project ID, for example '2366'
    #[arg(short = 'i', long, env)]
    project_id: Option<String>,

    /// (slower) The project path as it appears in the project URL, for example "an-organisation/the-project"
    #[arg(short, long, env)]
    project_path: Option<String>,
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
    project: ProjectEither,

    /// Merge multiple time bookings from one person for the same issue into one time
    #[arg(short, long, help_heading = "Data Options")]
    deduplicate: bool,

    /// Export data to basic CSV (respects other options)
    #[arg(short, long, id = "file.csv", help_heading = "Data Options")]
    export: Option<String>,

    /// Filter by user
    #[arg(short, long, help_heading = "Filter Options")]
    username: Option<String>,

    /// Filter by issue tag
    #[arg(short, long, help_heading = "Filter Options")]
    tags: Vec<String>,

    /// When multiple tags are passed, use logical OR instead of AND (any tag must be present instead of all)
    #[arg(long, help_heading = "Filter Options")]
    tags_any: bool,

    /// Filter by issue milestone
    #[arg(short, long, help_heading = "Filter Options")]
    milestone: Option<String>,

    /// Filter for a single issue [n]umber
    #[arg(short = 'n', long, help_heading = "Filter Options")]
    issue: Option<i32>,
}

#[tokio::main]
async fn main() -> Result<()> {
    dotenv().ok();
    let args = Args::parse();
    let client = build_client(args.token.as_deref());

    let project_id = match args.project.project_id {
        Some(project_id) => format!("gid://gitlab/Project/{}", project_id),
        None => get_project_id(&client, &args.gql_url, args.project.project_path.unwrap()).await?,
    };

    let username = args.username;

    let mut times = match args.deduplicate {
        false => get_times_person(&client, &args.gql_url, project_id, username.as_ref()).await?,
        true => dedup_times(
            get_times_person(&client, &args.gql_url, project_id, username.as_ref()).await?,
        ),
    };

    filter_times(
        &mut times,
        args.tags,
        args.milestone,
        args.tags_any,
        args.issue,
    );
    sort_times(&mut times);
    print_times(&times);

    if let Some(csv_path) = args.export {
        write_csv(&csv_path, &times)?
    }

    Ok(())
}

fn write_csv(csv_path: &str, times: &[TimeSpentTimelogsNodes]) -> Result<()> {
    let file = File::create(csv_path)?;
    let mut wtr = Writer::from_writer(file);

    wtr.write_record(["User", "Issue", "Titel", "Stunden", "KEIN Assignee"])?;

    for time in times {
        if let Some(issue) = &time.issue {
            let username = &time.user.username;
            let assignees = get_assignees(issue);

            let isnt_assignee = assignees.is_none()
                || !assignees
                    .as_ref()
                    .is_some_and(|asg| asg.iter().any(|s| s == username));

            wtr.write_record(&[
                time.user.username.to_string(),
                issue.iid.to_string(),
                issue.title.to_string(),
                format!("{:.2?}", time.time_spent as f64 / 3600.0),
                (if isnt_assignee { "X" } else { "" }).to_string(),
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
                .map(|node| node.username.clone())
                .collect::<Vec<String>>()
        })
}

fn filter_times(
    times: &mut Vec<TimeSpentTimelogsNodes>,
    tags: Vec<String>,
    milestone: Option<String>,
    tags_any: bool,
    issue: Option<i32>,
) {
    times.retain(|entry| {
        let issue_match = match issue {
            None => true,
            Some(issue) => entry
                .issue
                .as_ref()
                .and_then(|issue| issue.iid.parse::<i32>().ok())
                .map(|issue_num| issue_num == issue)
                .unwrap_or(false),
        };

        let tags_match = match tags.is_empty() {
            true => true,
            false => match tags_any {
                true => entry
                    .issue
                    .as_ref()
                    .and_then(|issue| {
                        issue.labels.as_ref().and_then(|labels| {
                            labels.nodes.as_ref().map(|nodes| {
                                nodes
                                    .iter()
                                    .flatten()
                                    .any(|label| tags.contains(&label.title))
                            })
                        })
                    })
                    .unwrap_or(false),
                false => entry
                    .issue
                    .as_ref()
                    .and_then(|issue| {
                        issue.labels.as_ref().and_then(|labels| {
                            labels.nodes.as_ref().map(|nodes| {
                                let label_titles: Vec<&str> =
                                    nodes.iter().flatten().map(|l| l.title.as_str()).collect();
                                tags.iter()
                                    .all(|required| label_titles.contains(&required.as_str()))
                            })
                        })
                    })
                    .unwrap_or(false),
            },
        };

        let milestone_match = match &milestone {
            None => true,
            Some(ms) => entry
                .issue
                .as_ref()
                .and_then(|issue| issue.milestone.as_ref().map(|m| m.title == *ms))
                .unwrap_or(false),
        };

        issue_match && tags_match && milestone_match
    });
}

fn sort_times(times: &mut [TimeSpentTimelogsNodes]) {
    times.sort_by_key(|t| {
        let issue_num = t
            .issue
            .as_ref()
            .and_then(|issue| issue.iid.parse::<i32>().ok())
            .unwrap_or_default();

        (t.user.username.clone(), issue_num)
    });
}

fn dedup_times(times: Vec<TimeSpentTimelogsNodes>) -> Vec<TimeSpentTimelogsNodes> {
    let mut map: BTreeMap<(String, String), TimeSpentTimelogsNodes> = BTreeMap::new();

    for entry in times {
        let issue_id_str = entry
            .issue
            .as_ref()
            .map(|issue| issue.iid.as_str())
            .unwrap_or("?")
            .to_string();
        // stellar
        let key = (issue_id_str, entry.user.username.clone());

        map.entry(key)
            .and_modify(|e| e.time_spent += entry.time_spent)
            .or_insert(entry);
    }

    map.into_values().collect()
}

fn print_times(times: &[TimeSpentTimelogsNodes]) {
    let mut total_secs = 0;
    let mut orphaned_bookings: Vec<(String, i64)> = Vec::new();

    for time in times {
        let issue = match &time.issue {
            Some(issue) => issue,
            None => {
                orphaned_bookings.push((time.user.username.clone(), time.time_spent));
                continue;
            }
        };

        total_secs += time.time_spent;

        println!(
            "\n{} spent {} on",
            time.user.username,
            secs_to_h_min(time.time_spent)
        );

        let assignees = get_assignees(issue);

        let assignee_text = match assignees {
            Some(ref asg) if !asg.is_empty() => asg.join(", ").green(),
            _ => "keine".red(),
        }
        .bold();

        println!(
            "  #{}: {:?} (Estimate: {}, Spent: {}, Author: {:#?}, Assignees: {})",
            issue.iid,
            issue.title,
            secs_to_h_min(issue.time_estimate),
            secs_to_h_min(issue.total_time_spent),
            issue.author.username,
            assignee_text
        );

        let username = &time.user.username;

        if assignees.is_none()
            || !assignees
                .as_ref()
                .is_some_and(|asg| asg.iter().any(|s| s == username))
        {
            println!(
                "{}",
                format!("  {} hat Zeit gebucht, ist aber kein Assignee", username).red()
            );
        }
    }

    if !orphaned_bookings.is_empty() {
        eprintln!(
            "{}",
            "\n ⚠️  The following time entries are orphaned and dont have a related issue:"
                .yellow()
        );
        for booking in &orphaned_bookings {
            eprintln!("  {} - {}", booking.0, secs_to_h_min(booking.1))
        }
    }

    println!(
        "\n\nTotal time: {}min ({}){}",
        total_secs / 60,
        secs_to_h_min(total_secs),
        if !orphaned_bookings.is_empty() {
            " (⚠️ without orphans)"
        } else {
            ""
        }
    );
}

async fn get_project_id(client: &Client, gql_url: &str, project_path: String) -> Result<String> {
    let ps_variables = project_search::Variables {
        full_path: project_path,
    };

    let request_body = ProjectSearch::build_query(ps_variables);
    let res = client
        .post(gql_url)
        .json(&request_body)
        .send()
        .await?
        .error_for_status()?;

    let response_body: Response<project_search::ResponseData> = res.json().await?;

    match response_body
        .data
        .and_then(|data| data.projects)
        .and_then(|projects| projects.nodes)
        .as_ref()
        .and_then(|nodes| nodes.first())
        .and_then(|opt| opt.as_ref())
        .map(|node| node.id.clone())
    {
        Some(project_id) => Ok(project_id),
        None => Err(anyhow!("Project not found")),
    }
}

async fn get_times_person(
    client: &Client,
    gql_url: &str,
    project_id: String,
    username: Option<&String>,
) -> Result<Vec<TimeSpentTimelogsNodes>> {
    let mut results = Vec::new();

    let mut has_next_page = true;
    let mut after_cursor: Option<String> = None;

    while has_next_page {
        let ts_variables = time_spent::Variables {
            username: username.cloned(),
            project_id: project_id.clone(),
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
            if let Some(nodes) = timelogs.nodes {
                for timelog in nodes.into_iter().flatten() {
                    results.push(timelog);
                }
            } else {
                eprintln!("no nodes in timespent response")
            }

            let page_info = timelogs.page_info;
            has_next_page = page_info.has_next_page;
            after_cursor = page_info.end_cursor;
        } else {
            eprintln!("GraphQL error: {:?}", response_body.errors);
        }
    }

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
