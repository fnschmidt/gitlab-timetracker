use chrono::{DateTime, Utc};

use crate::{
    issues::{group_issues, project_issues},
    time_spent::{self, IssueState, TimeSpentTimelogsNodesIssue},
};

#[derive(Debug, PartialEq)]
pub enum IssueType {
    Task,
    Issue,
    Unhandled(String),
}

#[derive(Debug)]
pub struct RelatedIssue {
    pub id: String,
    pub title: String,
    pub url: String,
}

#[derive(Debug)]
pub struct AsIssueFilter {
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub state: IssueState,
    pub id: String,
    pub iid: i32,
    pub url: String,
    pub labels: Vec<String>,
    pub milestone: Option<String>,
    pub issue_type: IssueType,
    pub blocked_by: Vec<RelatedIssue>,
    pub related_to: Vec<RelatedIssue>,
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
            id: issue.id.clone(),
            url: issue.web_url.clone(),
            labels,
            milestone: issue
                .milestone
                .as_ref()
                .map(|milestone| milestone.title.clone()),
            issue_type: match issue.type_.as_ref().unwrap() {
                time_spent::IssueType::ISSUE => IssueType::Issue,
                time_spent::IssueType::TASK => IssueType::Task,
                other => IssueType::Unhandled(format!("{:?}", other)),
            },
            // todo maybe - there isn't any use case for relationships between issues from time bookings
            blocked_by: vec![],
            related_to: vec![],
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

        let mut blocked_by = vec![];
        let mut related_to = vec![];

        #[allow(deprecated)]
        let value = issue
            .linked_work_items
            .as_ref()
            .and_then(|linked| linked.nodes.as_ref())
            .map(|opt_iter| opt_iter.iter().flatten());

        if let Some(map) = value {
            for m in map {
                if let Some(item) = &m.work_item {
                    match m.link_type.as_str() {
                        "is_blocked_by" => blocked_by.push(RelatedIssue {
                            id: item.id.clone(),
                            title: item.title.clone(),
                            url: item.web_url.clone().unwrap_or_default(),
                        }),
                        // "blocks" => blocks_ids.push(item.id.clone()),
                        "blocks" => (),
                        "relates_to" => related_to.push(RelatedIssue {
                            id: item.id.clone(),
                            title: item.title.clone(),
                            url: item.web_url.clone().unwrap_or_default(),
                        }),
                        x => panic!("unknown linkedWorkItems type {x}"),
                    }
                }
            }
        }

        AsIssueFilter {
            title: issue.title.clone(),
            created_at: issue.created_at,
            state,
            iid: issue.iid.parse().unwrap_or(-1),
            id: issue.id.clone(),
            url: issue.web_url.clone(),
            labels,
            milestone: issue
                .milestone
                .as_ref()
                .map(|milestone| milestone.title.clone()),
            issue_type: match issue.type_.as_ref().unwrap() {
                group_issues::IssueType::ISSUE => IssueType::Issue,
                group_issues::IssueType::TASK => IssueType::Task,
                other => IssueType::Unhandled(format!("{:?}", other)),
            },
            blocked_by,
            related_to,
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

        let mut blocked_by = vec![];
        let mut related_to = vec![];

        #[allow(deprecated)]
        let value = issue
            .linked_work_items
            .as_ref()
            .and_then(|linked| linked.nodes.as_ref())
            .map(|opt_iter| opt_iter.iter().flatten());

        if let Some(map) = value {
            for m in map {
                if let Some(item) = &m.work_item {
                    match m.link_type.as_str() {
                        "is_blocked_by" => blocked_by.push(RelatedIssue {
                            id: item.id.clone(),
                            title: item.title.clone(),
                            url: item.web_url.clone().unwrap_or_default(),
                        }),
                        // "blocks" => blocks_ids.push(item.id.clone()),
                        "blocks" => (),
                        "relates_to" => related_to.push(RelatedIssue {
                            id: item.id.clone(),
                            title: item.title.clone(),
                            url: item.web_url.clone().unwrap_or_default(),
                        }),
                        x => panic!("unknown linkedWorkItems type {x}"),
                    }
                }
            }
        }

        AsIssueFilter {
            title: issue.title.clone(),
            created_at: issue.created_at,
            state,
            iid: issue.iid.parse().unwrap_or(-1),
            id: issue.id.clone(),
            url: issue.web_url.clone(),
            labels,
            milestone: issue
                .milestone
                .as_ref()
                .map(|milestone| milestone.title.clone()),
            issue_type: match issue.type_.as_ref().unwrap() {
                project_issues::IssueType::ISSUE => IssueType::Issue,
                project_issues::IssueType::TASK => IssueType::Task,
                other => IssueType::Unhandled(format!("{:?}", other)),
            },
            blocked_by,
            related_to,
        }
    }
}
