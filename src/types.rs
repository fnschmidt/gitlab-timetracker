use chrono::{DateTime, Utc};

use crate::{
    issues::{group_issues, project_issues},
    time_spent::TimeSpentTimelogsNodesIssue,
};

pub struct AsIssueFilter {
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub iid: i32,
    pub labels: Vec<String>,
    pub milestone: Option<String>,
}

impl From<&TimeSpentTimelogsNodesIssue> for AsIssueFilter {
    fn from(issue: &TimeSpentTimelogsNodesIssue) -> Self {
        let labels: Vec<String> = (|| {
            Some(
                issue
                    .labels
                    .as_ref()?
                    .nodes
                    .as_ref()?
                    .iter()
                    .flatten()
                    .map(|label| label.title.clone())
                    .collect(),
            )
        })()
        .unwrap_or_default();

        AsIssueFilter {
            title: issue.title.clone(),
            created_at: issue.created_at,
            iid: issue.iid.parse().unwrap_or(-1),
            labels,
            milestone: issue
                .milestone
                .as_ref()
                .map(|milestone| milestone.title.clone()),
        }
    }
}

impl From<&group_issues::IssueField> for AsIssueFilter {
    fn from(issue: &group_issues::IssueField) -> Self {
        let labels: Vec<String> = (|| {
            Some(
                issue
                    .labels
                    .as_ref()?
                    .nodes
                    .as_ref()?
                    .iter()
                    .flatten()
                    .map(|label| label.title.clone())
                    .collect(),
            )
        })()
        .unwrap_or_default();

        AsIssueFilter {
            title: issue.title.clone(),
            created_at: issue.created_at,
            iid: issue.iid.parse().unwrap_or(-1),
            labels,
            milestone: issue
                .milestone
                .as_ref()
                .map(|milestone| milestone.title.clone()),
        }
    }
}

impl From<&project_issues::IssueField> for AsIssueFilter {
    fn from(issue: &project_issues::IssueField) -> Self {
        let labels: Vec<String> = (|| {
            Some(
                issue
                    .labels
                    .as_ref()?
                    .nodes
                    .as_ref()?
                    .iter()
                    .flatten()
                    .map(|label| label.title.clone())
                    .collect(),
            )
        })()
        .unwrap_or_default();

        AsIssueFilter {
            title: issue.title.clone(),
            created_at: issue.created_at,
            iid: issue.iid.parse().unwrap_or(-1),
            labels,
            milestone: issue
                .milestone
                .as_ref()
                .map(|milestone| milestone.title.clone()),
        }
    }
}
