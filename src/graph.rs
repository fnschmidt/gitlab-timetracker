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

use crate::{
    ExcludeRelation,
    time_bookings::secs_to_h_min,
    time_spent::TimeSpentTimelogsNodes,
    types::{AsIssueFilter, IssueType, RelatedIssue},
};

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
    instance: &str,
    issues: &[AsIssueFilter],
    times: &[TimeSpentTimelogsNodes],
    export_path: Option<String>,
    exclude_relations: &[ExcludeRelation],
) -> Result<()> {
    let mut wtr: Box<dyn Write> = match export_path {
        Some(path) => Box::new(File::create(path)?),
        None => Box::new(io::stdout()),
    };

    let mut child_to_parent: Vec<(String, RelatedIssue)> = Vec::new();
    let mut project_list: BTreeSet<String> = BTreeSet::new();
    let mut project_unknown_present = false;

    let tasks = issues
        .iter()
        .filter(|issue| issue.issue_type == IssueType::Task);

    if !exclude_relations.contains(&ExcludeRelation::Child) {
        eprintln!("Lade Task-Parents...");

        let parent_mappings = futures::stream::iter(tasks)
            .map(|task| async move {
                get_workitem_parent(client, instance, &task.id)
                    .await
                    .map(|parent_opt| parent_opt.map(|parent| (task.id.clone(), parent)))
            })
            .buffer_unordered(4)
            .try_collect::<Vec<Option<(String, RelatedIssue)>>>()
            .await?;

        for (task_id, parent) in parent_mappings.into_iter().flatten() {
            child_to_parent.push((
                task_id,
                RelatedIssue {
                    id: parent.id.sanitize_id(),
                    title: parent.title,
                    url: parent.url, // url: parent
                },
            ));
        }
    };

    // draw plantuml header
    let mut plantuml_text = r##"@startdot
digraph G {
  layout=neato;
  mode=ipsep;
  overlap=prism;
  splines=true;
  labelloc="t"; // color to project legend at top left (actual legend defined at bottom)
  labeljust="l";
  margin="0.3,0.3";

  node [shape=box, style="rounded,filled"];

"##
    .to_string();

    let mut existing_nodes = BTreeSet::new();

    // create issue nodes (for all issues directly in filter criteria)
    for issue in issues {
        let children_times_sum = child_to_parent
            .iter()
            .filter(|c2p| c2p.1.id.sanitize_id() == issue.id.sanitize_id())
            .map(|c2p| &c2p.0)
            .map(|cid| {
                times
                    .iter()
                    .find(|t| t.issue.as_ref().is_some_and(|i| i.id == *cid))
                    .and_then(|t| t.issue.as_ref().map(|i| i.total_time_spent))
                    .unwrap_or_default()
            })
            .sum::<i64>();

        existing_nodes.insert(issue.id.sanitize_id());

        let proj_url = &issue
            .url
            .split("/-/")
            .next()
            .and_then(|bef| bef.rsplit('/').next())
            .unwrap();

        project_list.insert(proj_url.to_string());
        create_graphviz_node(
            &issue.id,
            &issue.title,
            Some(proj_url),
            &issue.url,
            times,
            children_times_sum,
            &mut plantuml_text,
        );
    }

    plantuml_text += "\n";

    // draw child task relationships
    for (child, parent) in child_to_parent {
        if existing_nodes.insert(parent.id.sanitize_id()) {
            // if the parent is not in the filter criteria (eg. filtering for Sprint 4, but parent is Sprint 3),
            // create a node and set the flag used in the legend
            project_unknown_present = true;
            create_graphviz_node(
                &parent.id,
                &parent.title,
                None,
                &parent.url,
                times,
                0,
                &mut plantuml_text,
            );
        }

        plantuml_text += &format!(
            "  {} -> {} [label=\"Child of\", weight=10, dir=back];\n",
            parent.id.sanitize_id(),
            child.sanitize_id()
        );
    }

    plantuml_text += "\n";

    // relates-to is symmetric, we dont need A-B and B-A lines.
    // therefore, keep track of already drawn relationships
    let mut drawn_relationships = BTreeSet::new();

    // draw related-to/blocked-by/blocks relationships
    for issue in issues {
        if !exclude_relations.contains(&ExcludeRelation::Blocks) {
            for blocked_by in &issue.blocked_by {
                if existing_nodes.insert(blocked_by.id.sanitize_id()) {
                    project_unknown_present = true;
                    create_graphviz_node(
                        &blocked_by.id,
                        &blocked_by.title,
                        None,
                        &blocked_by.url,
                        times,
                        0,
                        &mut plantuml_text,
                    );
                }

                plantuml_text += &format!(
                    "  {} -> {} [label=\"Blocks\", weight=10, dir=back];\n",
                    issue.id.sanitize_id(),
                    blocked_by.id.sanitize_id()
                );
            }
        }

        if !exclude_relations.contains(&ExcludeRelation::Relates) {
            for relates_to in &issue.related_to {
                if existing_nodes.insert(relates_to.id.sanitize_id()) {
                    project_unknown_present = true;
                    create_graphviz_node(
                        &relates_to.id,
                        &relates_to.title,
                        None,
                        &relates_to.url,
                        times,
                        0,
                        &mut plantuml_text,
                    );
                }

                let issue_id_normalized = issue.id.sanitize_id();
                let relates_to_normalized = relates_to.id.sanitize_id();

                let canonical = canonical_pair(&issue_id_normalized, &relates_to_normalized);

                // check if canonical form was drawn once already
                if drawn_relationships.insert(canonical) {
                    plantuml_text += &format!(
                        "  {} -> {} [label=\"Relates to\", weight=10, dir=none];\n",
                        issue_id_normalized, relates_to_normalized
                    );
                }
            }
        }
    }

    // draw legend (color to project name)
    if !project_list.is_empty() {
        plantuml_text += r##"  label=<
    <TABLE BORDER="0" CELLBORDER="1" CELLPADDING="4" COLOR="#AAAAAA">
        <TR><TD COLSPAN="2"><B>Legende</B></TD></TR>"##;
        plantuml_text += "\n";

        if project_unknown_present {
            plantuml_text += "        <TR><TD WIDTH=\"14\" HEIGHT=\"14\" BGCOLOR=\"#000000\"></TD><TD>Projekt außerhalb des Filters</TD></TR>\n";
        }

        for p in project_list {
            plantuml_text += &format!(
                "        <TR><TD WIDTH=\"14\" HEIGHT=\"14\" BGCOLOR=\"{}\"></TD><TD>{}</TD></TR>\n",
                string_to_rgb(&p),
                p
            );
        }
        plantuml_text += "    </TABLE>\n  >;";
    }

    plantuml_text += "\n}\n@enddot";

    writeln!(wtr, "{}", plantuml_text)?;
    Ok(())
}

fn create_graphviz_node(
    id: &str,
    title: &str,
    proj_url: Option<&str>,
    issue_url: &str,
    times: &[TimeSpentTimelogsNodes],
    children_time_sum: i64,
    plantuml_text: &mut String,
) {
    let issue_time = times
        .iter()
        .filter(|t| t.issue.as_ref().is_some_and(|i| i.web_url == issue_url))
        .fold(0, |acc, t| acc + t.time_spent);
    // assert_eq!(
    //     issue_time,
    //     times
    //         .iter()
    //         .find(|t| t.issue.as_ref().is_some_and(|i|  i.web_url == issue_url))
    //         .map(|t| t.issue.as_ref().unwrap().total_time_spent)
    //         .unwrap_or_default()
    // );

    let color = match proj_url {
        Some(purl) => &string_to_rgb(purl),
        None => "#000000",
    };

    let fontcolor = if hex_to_luminance(color) < 128.0 {
        "#FFFFFF"
    } else {
        "#000000"
    };

    *plantuml_text += &format!(
        "  {} [label=\"{}{}{}\", fillcolor=\"{}\", fontcolor=\"{}\", URL=\"{}\", target=\"_blank\"];\n",
        id.sanitize_id(),
        title.sanitize_title(),
        if issue_time > 0 {
            format!("\\n({})", secs_to_h_min(issue_time).input)
        } else {
            "".to_string()
        },
        if children_time_sum > 0 {
            format!(
                "\\n(Plus Children: {})",
                secs_to_h_min(issue_time + children_time_sum).input
            )
        } else {
            "".to_string()
        },
        color,
        fontcolor,
        issue_url
    );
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
    instance: &str,
    id: &str,
) -> Result<Option<RelatedIssue>> {
    let wi_variables = get_work_item_with_children::Variables {
        work_item_id: id.to_string(),
    };
    let request_body = GetWorkItemWithChildren::build_query(wi_variables);
    let response = client
        .post(format!("{instance}/api/graphql"))
        .json(&request_body)
        .send()
        .await?
        .error_for_status()?
        .json::<Response<get_work_item_with_children::ResponseData>>()
        .await?;

    // workItem in workitems.graphql is marked deprecated even though it isn't (it is experimental)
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
            return Ok(Some(RelatedIssue {
                id: parent.id.clone(),
                title: parent.title.clone(),
                url: parent.web_url.clone().unwrap_or_default(),
            }));
        }
    };

    Ok(None)
}

pub fn string_to_rgb(input: &str) -> String {
    // Create a hasher
    let mut hasher = FnvHasher::default();

    let salted = format!("abcd{}wxyz", input); // make our repo names have nice colors

    // Hash the input string
    salted.hash(&mut hasher);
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

impl GraphvizEscape for str {
    fn sanitize_id(&self) -> String {
        self.replace("gid://", "")
            .replace('/', "_")
            .replace("WorkItem", "Issue")
    }
    fn sanitize_title(&self) -> String {
        self.replace("\"", "'")
    }
}
