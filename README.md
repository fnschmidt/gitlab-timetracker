## Gitlab Time Tracker
 * doesn't really 'track' anything, should be called Time Exporter

## Usage
 * Compile the thing
 * Add Gitlab Personal Access Token `TOKEN=` to .env (see example), or as actual env var, or as argument if you must
    * technically optional but not for HTWK Gitlab
 * Define `PROJECT_ID=` (see `.env.example` or `-h`)
 * `./gitlab_timetracker -h` (or `cargo run -- -h`) for usage

## Examples
 * List all time bookings and export to CSV

 `./gitlab_timetracker -e data.csv`
 * Export all times in AsciiDoctor table format since date. Supports issue groups/categories
 * ⚠️⚠️⚠️ issue categories are hardcoded in `adoc_aggregator.rs` ⚠️⚠️⚠️

 `./gitlab_timetracker --since 2025-10-12 -a > data.adoc`

 * List all for a single Gitlab user ID, merge (--deduplicate) multiple bookings for the same issue

 `./gitlab_timetracker -u vorname.nachname -d`
 * List all issues that have `milestone` AND `tag1` AND `another tag`, then export to CSV

 `./gitlab_timetracker -m milestone -t tag1 -t 'another tag' -e data.csv`

 * List all issues that have **any** `tag1` or `tag2`

 `./gitlab_timetracker --tags-any -t tag1 -t tag2`

 * List times for issue #12

 `./gitlab_timetracker -n 12`

 * List issues since may 30 '25 11:00

 `./gitlab_timetracker --since 2025-05-30\ 11:00`

 * List which issues have or dont have bookings

 `./gitlab_timetracker --issues --since 2025-05-30 -u vorname.nachname`

## -h
```
Gitlab issue time tracking statistics helper using GraphQL

Usage: gitlab_timetracker [OPTIONS] <--project-id <PROJECT_ID>|--group-id <GROUP_ID>>

Options:
      --token <TOKEN>            The access token for the Gitlab instance [env: TOKEN=]
      --gql-url <GQL_URL>        The Gitlab instance GraphQL URL [env: GQL_URL=] [default: https://gitlab.dit.htwk-leipzig.de/api/graphql]
  -p, --project-id <PROJECT_ID>  {either} The numerical project ID, for example '2366' [env: PROJECT_ID=]
  -g, --group-id <GROUP_ID>      {either} The numerical group ID, for example '4586' [env: GROUP_ID=]
  -h, --help                     Print help
  -V, --version                  Print version

Data Options:
  -d, --deduplicate        Merge multiple time bookings from one person for the same issue into one time [env: DEDUPLICATE=]
  -e, --export <file.csv>  Export data to basic CSV (respects other options) [env: EXPORT=]

Filter Options:
  -u, --username <USERNAME>    Filter by user [env: USERNAME=]
  -t, --tags <TAGS>            Filter by issue tag [env: TAGS=]
      --tags-any               When multiple tags are passed, use logical OR instead of AND (any tag must be present instead of all) [env: TAGS_ANY=]
  -m, --milestone <MILESTONE>  Filter by issue milestone [env: MILESTONE=]
  -n, --issue <ISSUE>          Filter for a single issue [n]umber [env: ISSUE=]
  -s, --since <SINCE>          Only include issues created since this date/time (interpreted as local time) [env: SINCE=]

Other:
      --show-url  Show URL for each issue [env: SHOW_URL=]
      --issues    List which issues have or don't have bookings (respects filter options) [env: ISSUES=]
```