use std::collections::BTreeSet;

use anyhow::{Result, anyhow};
use chrono::{DateTime, Local, Utc};
use colored::{ColoredString, Colorize};
use graphql_client::{GraphQLQuery, Response};
use reqwest::Client;
use serde::Deserialize;

use crate::time_spent::{IssueState, TimeSpentTimelogsNodes};
use crate::{PathEither, types::AsIssueFilter};
use crate::{PathEitherArg, Time};

type WorkItemID = String;

#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schema.json",
    query_path = "src/issues.graphql",
    response_derives = "Debug"
)]
pub struct GroupIssues;

#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schema.json",
    query_path = "src/issues.graphql",
    response_derives = "Debug"
)]
pub struct ProjectIssues;

pub fn compare_print_issues(
    times: &[TimeSpentTimelogsNodes],
    issues: &[AsIssueFilter],
    show_url: bool,
) {
    let mut issues_with_times: BTreeSet<i32> = BTreeSet::new();

    for time in times {
        if let Some(id) = time
            .issue
            .as_ref()
            .and_then(|issue| issue.iid.parse::<i32>().ok())
        {
            issues_with_times.insert(id);
        }
    }

    let (issues_with_times, issues_without_times): (Vec<&AsIssueFilter>, Vec<&AsIssueFilter>) =
        issues
            .iter()
            .partition(|issue| issues_with_times.contains(&issue.iid));

    if !issues_with_times.is_empty() {
        println!("{}", "Issues mit Zeitbuchung:".green().bold());

        for w_time in &issues_with_times {
            issue_printer(w_time, |s| s.green(), show_url);
        }
    }
    if !issues_with_times.is_empty() && !issues_without_times.is_empty() {
        println!()
    }
    if !issues_without_times.is_empty() {
        println!("{}", "Issues ohne Zeitbuchung:".red().bold());
        for w_time in &issues_without_times {
            issue_printer(w_time, |s| s.red(), show_url)
        }
    }
}

pub fn issue_state_to_colored_string(state: &IssueState) -> ColoredString {
    match state {
        crate::time_spent::IssueState::opened => "open".green(),
        crate::time_spent::IssueState::closed => "closed".blue(),
        crate::time_spent::IssueState::locked => "locked".into(),
        crate::time_spent::IssueState::all => "all".into(),
        crate::time_spent::IssueState::Other(s) => (&**s).red(),
    }
}

fn issue_printer(
    issue: &AsIssueFilter,
    colorizer: impl Fn(&str) -> colored::ColoredString,
    show_url: bool,
) {
    let status = issue_state_to_colored_string(&issue.state);

    print!(
        "  {}",
        colorizer(&format!("#{}: {:?}", issue.iid, issue.title).bold())
    );
    println!(
        " [erstellt {}, {}]",
        issue
            .created_at
            .with_timezone(&Local)
            .format("%d.%m.%Y %H:%M"),
        status
    );

    if show_url {
        println!("    {}", issue.url)
    }
}

pub async fn get_issues(
    client: &Client,
    instance: &str,
    fullpath: PathEither,
) -> Result<Vec<AsIssueFilter>> {
    let issues = if let Some(grp_path) = fullpath.group_id {
        get_group_issues(client, instance, grp_path).await?
    } else if let Some(proj_path) = fullpath.project_id {
        get_project_issues(client, instance, proj_path).await?
    } else {
        unreachable!()
    };

    Ok(issues)
}

async fn get_group_issues(
    client: &Client,
    instance: &str,
    grp_path: String,
) -> Result<Vec<AsIssueFilter>> {
    let mut issues = Vec::new();

    let mut has_next_page = true;
    let mut after_cursor: Option<String> = None;

    while has_next_page {
        let gi_variables = group_issues::Variables {
            full_path: grp_path.clone(),
            after: after_cursor.clone(),
        };

        let request_body = GroupIssues::build_query(gi_variables);
        let response = client
            .post(format!("{instance}/api/graphql"))
            .json(&request_body)
            .send()
            .await?
            .error_for_status()?
            .json::<Response<group_issues::ResponseData>>()
            .await?;

        if let Some(recv_issues) = response
            .data
            .and_then(|data| data.group)
            .and_then(|grp| grp.issues)
        {
            has_next_page = recv_issues.page_info.has_next_page;
            after_cursor = recv_issues.page_info.end_cursor;

            if let Some(nodes) = recv_issues.nodes {
                for as_filter in nodes.iter().flatten() {
                    issues.push(as_filter.into())
                }
            }
        } else {
            return Err(anyhow!("GraphQL error: {:?}", response.errors));
        }
    }

    Ok(issues)
}

async fn get_project_issues(
    client: &Client,
    instance: &str,
    proj_path: String,
) -> Result<Vec<AsIssueFilter>> {
    let mut issues = Vec::new();

    let mut has_next_page = true;
    let mut after_cursor: Option<String> = None;

    while has_next_page {
        let gi_variables = project_issues::Variables {
            full_path: proj_path.clone(),
            after: after_cursor.clone(),
        };

        let request_body = ProjectIssues::build_query(gi_variables);
        let response = client
            .post(format!("{instance}/api/graphql"))
            .json(&request_body)
            .send()
            .await?
            .error_for_status()?
            .json::<Response<project_issues::ResponseData>>()
            .await?;

        if let Some(recv_issues) = response
            .data
            .and_then(|data| data.project)
            .and_then(|proj| proj.issues)
        {
            has_next_page = recv_issues.page_info.has_next_page;
            after_cursor = recv_issues.page_info.end_cursor;

            if let Some(nodes) = recv_issues.nodes {
                for as_filter in nodes.iter().flatten() {
                    issues.push(as_filter.into())
                }
            }
        } else {
            return Err(anyhow!("GraphQL error: {:?}", response.errors));
        }
    }

    Ok(issues)
}

pub async fn fullpath_from_either(
    client: &Client,
    instance: &str,
    path: PathEitherArg,
) -> Result<PathEither> {
    let v4_url = format!("{instance}/api/v4/");

    #[derive(Deserialize)]
    struct ProjectPathExt {
        path_with_namespace: String,
    }

    #[derive(Deserialize)]
    struct GroupPathExt {
        full_path: String,
    }

    let proj_path = match path.project_id {
        Some(pid) => Some(
            client
                .get(format!("{}/projects/{}", v4_url, pid))
                .send()
                .await?
                .error_for_status()?
                .json::<ProjectPathExt>()
                .await?
                .path_with_namespace,
        ),

        None => None,
    };

    let group_path = match path.group_id {
        Some(gid) => Some(
            client
                .get(format!("{}/groups/{}", v4_url, gid))
                .send()
                .await?
                .error_for_status()?
                .json::<GroupPathExt>()
                .await?
                .full_path,
        ),
        None => None,
    };

    Ok(PathEither {
        project_id: proj_path,
        group_id: group_path,
    })
}

// eh
#[allow(clippy::too_many_arguments)]
pub fn filter_times(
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

pub fn issue_matches(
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
