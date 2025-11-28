use anyhow::Result;
use gitlab::{
    GitlabBuilder, RestError,
    api::{ApiError, AsyncQuery, projects::issues::EditIssue},
};
use std::collections::{BTreeMap, BTreeSet};

use crate::time_spent::{TimeSpentTimelogsNodes, TimeSpentTimelogsNodesIssue};

pub async fn add_missing_assignees_timebooking(
    instance: &str,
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

    let client = GitlabBuilder::new(
        instance.replace("https://", "").replace("http://", ""),
        token,
    )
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

fn get_assignee_ids(issue: &TimeSpentTimelogsNodesIssue) -> Option<Vec<u32>> {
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
