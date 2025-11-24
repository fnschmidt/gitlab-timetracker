use std::{
    collections::BTreeSet,
    fs::File,
    hash::{Hash, Hasher},
    io::{self, Write},
};

use anyhow::Result;
use fnv::FnvHasher;
use futures::{StreamExt, TryStreamExt};
use graphql_client::{GraphQLQuery, Response};
use reqwest::Client;

use crate::types::{AsIssueFilter, IssueType};

type WorkItemID = String;
#[derive(GraphQLQuery)]
#[graphql(
    schema_path = "schema.json",
    query_path = "src/workitems.graphql",
    response_derives = "Debug"
)]
pub struct GetWorkItemWithChildren;

pub async fn generate_puml_graph(
    client: &Client,
    gql_url: &str,
    issues: &[AsIssueFilter],
    export_path: Option<String>,
) -> Result<()> {
    let mut wtr: Box<dyn Write> = match export_path {
        Some(path) => Box::new(File::create(path)?),
        None => Box::new(io::stdout()),
    };

    let mut child_to_parent: Vec<(String, (String, String))> = Vec::new();

    let tasks = issues
        .iter()
        .filter(|issue| issue.issue_type == IssueType::Task);

    eprintln!("Lade Task-Parents...");

    let parent_mappings = futures::stream::iter(tasks)
        .map(|task| async move {
            get_workitem_parent(client, gql_url, &task.id)
                .await
                .map(|parent_opt| {
                    parent_opt
                        .map(|(parent_id, parent_title)| (task.id.clone(), parent_id, parent_title))
                })
        })
        .buffer_unordered(4)
        .try_collect::<Vec<Option<(String, String, String)>>>()
        .await?;

    for (task_id, parent_id, parent_title) in parent_mappings.into_iter().flatten() {
        child_to_parent.push((task_id, (parent_id.sanitize_id(), parent_title.clone())));
    }

    let mut plantuml_text = r##"@startdot
digraph G {
  layout=twopi;
  overlap=false;
  splines=true;
  nodesep=0.6; ranksep=1.0;
  node [shape=box, style="rounded,filled"];

"##
    .to_string();

    // create issue nodes
    for issue in issues {
        // quick&dirty
        let proj_url = &issue.url.split('/').take(5).collect::<String>();
        let color = string_to_rgb(proj_url);
        let fontcolor = if hex_to_luminance(&color) < 128.0 {
            "#FFFFFF"
        } else {
            "#000000"
        };

        plantuml_text += &format!(
            "  {} [label=\"{}\", fillcolor=\"{}\", fontcolor=\"{}\"];\n",
            issue.id.sanitize_id(),
            issue.title.sanitize_title(),
            color,
            fontcolor
        );
    }

    plantuml_text += "\n";

    // draw child task relationships
    for (child, parent) in child_to_parent {
        plantuml_text += &format!(
            "  {} -> {} [label=\"Child of\", weight=10, dir=back];\n",
            parent.0.sanitize_id(),
            child.sanitize_id()
        );
    }

    plantuml_text += "\n";

    // relates-to is reflexive, we dont need A-B and B-A lines.
    // therefore, keep track of already drawn relationships
    let mut drawn_relationships = BTreeSet::new();

    // draw related-to/blocked-by/blocks relationships
    for issue in issues {
        for blocked_by in &issue.blocked_by_ids {
            plantuml_text += &format!(
                "  {} -> {} [label=\"Blocks\", weight=10, dir=back];\n",
                issue.id.sanitize_id(),
                blocked_by.sanitize_id()
            );
        }
        // for blocked_by in issue.blocked_by_ids {

        // }
        for relates_to in &issue.related_ids {
            let issue_id_normalized = issue.id.sanitize_id();
            let relates_to_normalized = relates_to.sanitize_id();

            let canonical = canonical_pair(&issue_id_normalized, &relates_to_normalized);

            // check if canonical form was drawn once already
            if !drawn_relationships.insert(canonical) {
                continue;
            }

            plantuml_text += &format!(
                "  {} -> {} [label=\"Relates to\", weight=10, dir=none];\n",
                issue_id_normalized, relates_to_normalized
            );
        }
    }

    plantuml_text += "\n}\n@enddot";

    writeln!(wtr, "{}", plantuml_text)?;

    Ok(())
}

// used so that issue A-B and B-A relations are the same and can be deduplicated
fn canonical_pair(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

async fn get_workitem_parent(
    client: &Client,
    gql_url: &str,
    id: &str,
) -> Result<Option<(String, String)>> {
    let wi_variables = get_work_item_with_children::Variables {
        work_item_id: id.to_string(),
    };
    let request_body = GetWorkItemWithChildren::build_query(wi_variables);
    let response = client
        .post(gql_url)
        .json(&request_body)
        .send()
        .await?
        .error_for_status()?
        .json::<Response<get_work_item_with_children::ResponseData>>()
        .await?;

    // workItem it workitems.graphql is marked deprecated even though it isn't (it is experimental)
    // therefore data.work_item is wrongly marked as deprecated
    #[allow(deprecated)]
    if let Some(widgets) = response
        .data
        .as_ref()
        .and_then(|data| data.work_item.as_ref())
        .and_then(|wrkitems| wrkitems.widgets.as_ref())
    {
        let hierarchy = widgets.iter().find_map(|c| {
            if let get_work_item_with_children::GetWorkItemWithChildrenWorkItemWidgets::WorkItemWidgetHierarchy(h) = c {
                Some(h)
            } else {
                None
            }
        });
        if let Some(children_wi) = hierarchy
            && let Some(parent) = children_wi.parent.as_ref()
        {
            return Ok(Some((parent.id.clone(), parent.title.clone())));
        }
    };

    Ok(None)
}

pub fn string_to_rgb(input: &str) -> String {
    // Create a hasher
    let mut hasher = FnvHasher::default();

    // Hash the input string
    input.hash(&mut hasher);
    let hash = hasher.finish();

    // Extract RGB components from the hash
    let r = (hash & 0xFF) as u8;
    let g = ((hash >> 8) & 0xFF) as u8;
    let b = ((hash >> 16) & 0xFF) as u8;

    format!("#{:02X}{:02X}{:02X}", r, g, b)
}

pub fn hex_to_luminance(hex: &str) -> f32 {
    let (r, g, b) = hex_to_rgb(hex);

    0.299 * r + 0.587 * g + 0.114 * b
}

fn hex_to_rgb(hex: &str) -> (f32, f32, f32) {
    let hex = hex.trim_start_matches('#');
    let r = u8::from_str_radix(&hex[0..2], 16).expect("Invalid hex color") as f32;
    let g = u8::from_str_radix(&hex[2..4], 16).expect("Invalid hex color") as f32;
    let b = u8::from_str_radix(&hex[4..6], 16).expect("Invalid hex color") as f32;
    (r, g, b)
}

trait GraphvizEscape {
    fn sanitize_id(&self) -> String;
    fn sanitize_title(&self) -> String;
}

impl GraphvizEscape for String {
    fn sanitize_id(&self) -> String {
        self.replace("gid://", "")
            .replace('/', "_")
            .replace("WorkItem", "Issue")
    }
    fn sanitize_title(&self) -> String {
        self.replace("\"", "'")
    }
}
