use chrono::{DateTime, Utc};

use crate::time_spent::IssueState;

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

// Single macro to generate identical From<&T> impls for different input types
// The logical structure is the same, only the source enum paths and optional link mapping differ.
macro_rules! impl_as_issue_filter_from {
    (
        for $src:path,
        state_enum = $state:path,
        issue_type_enum = $itype:path,
    ) => {
        impl From<&$src> for AsIssueFilter {
            fn from(issue: &$src) -> Self {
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

                type __State = $state;
                let state = match &issue.state {
                    __State::opened => IssueState::opened,
                    __State::closed => IssueState::closed,
                    __State::locked => IssueState::locked,
                    __State::all => IssueState::all,
                    __State::Other(s) => IssueState::Other(s.to_string()),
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
                        <$itype>::ISSUE => IssueType::Issue,
                        <$itype>::TASK => IssueType::Task,
                        other => IssueType::Unhandled(format!("{:?}", other)),
                    },
                    blocked_by,
                    related_to,
                }
            }
        }
    };
}

impl_as_issue_filter_from!(
    for crate::time_spent::TimeSpentTimelogsNodesIssue,
    state_enum = crate::time_spent::IssueState,
    issue_type_enum = crate::time_spent::IssueType,
);

impl_as_issue_filter_from!(
    for crate::issues::group_issues::IssueField,
    state_enum = crate::issues::group_issues::IssueState,
    issue_type_enum = crate::issues::group_issues::IssueType,
);

impl_as_issue_filter_from!(
    for crate::issues::project_issues::IssueField,
    state_enum = crate::issues::project_issues::IssueState,
    issue_type_enum = crate::issues::project_issues::IssueType,
);
