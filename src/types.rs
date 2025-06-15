use chrono::{DateTime, Utc};

use crate::{
    issues::{group_issues, project_issues},
    time_spent::{IssueState, TimeSpentTimelogsNodesIssue},
};

pub struct AsIssueFilter {
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub state: IssueState,
    pub iid: i32,
    pub url: String,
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

        let state = match &issue.state {
            IssueState::opened => IssueState::opened,
            IssueState::closed => IssueState::closed,
            IssueState::locked => IssueState::locked,
            IssueState::all => IssueState::all,
            IssueState::Other(s) => IssueState::Other(s.to_string()),
        };

        AsIssueFilter {
            title: issue.title.clone(),
            created_at: issue.created_at,
            state,
            iid: issue.iid.parse().unwrap_or(-1),
            url: issue.web_url.clone(),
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

        let state = match &issue.state {
            group_issues::IssueState::opened => IssueState::opened,
            group_issues::IssueState::closed => IssueState::closed,
            group_issues::IssueState::locked => IssueState::locked,
            group_issues::IssueState::all => IssueState::all,
            group_issues::IssueState::Other(s) => IssueState::Other(s.to_string()),
        };

        AsIssueFilter {
            title: issue.title.clone(),
            created_at: issue.created_at,
            state,
            iid: issue.iid.parse().unwrap_or(-1),
            url: issue.web_url.clone(),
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

        let state = match &issue.state {
            project_issues::IssueState::opened => IssueState::opened,
            project_issues::IssueState::closed => IssueState::closed,
            project_issues::IssueState::locked => IssueState::locked,
            project_issues::IssueState::all => IssueState::all,
            project_issues::IssueState::Other(s) => IssueState::Other(s.to_string()),
        };

        AsIssueFilter {
            title: issue.title.clone(),
            created_at: issue.created_at,
            state,
            iid: issue.iid.parse().unwrap_or(-1),
            url: issue.web_url.clone(),
            labels,
            milestone: issue
                .milestone
                .as_ref()
                .map(|milestone| milestone.title.clone()),
        }
    }
}
