## Gitlab Time Tracker
 * doesn't really 'track' anything, should be called Time Exporter

## Usage
 * Compile the thing
 * Add Gitlab Personal Access Token `TOKEN=` to .env (see example), or as actual env var, or as argument if you must
    * technically optional but not for HTWK Gitlab
 * Define `PROJECT_ID=` (faster) or `PROJECT_PATH=` (slower) (see `.env.example` or `-h`)
 * `./gitlab_timetracker -h` (or `cargo run -- -h`) for usage

## Examples
 * List all time bookings and export to CSV

 `./gitlab_timetracker -e data.csv`
 * List all for a single Gitlab user ID, merge (--deduplicate) multiple bookings for the same issue

 `./gitlab_timetracker -u vorname.nachname -d`
 * List all issues that have `milestone` AND `tag1` AND `another tag`, then export to CSV

 `./gitlab_timetracker -m milestone -t tag1 -t 'another tag' -e data.csv`

 * List all issues that have **any** `tag1` or `tag2`

 `./gitlab_timetracker --tags-any -t tag1 -t tag2`

 * List times for issue #12

 `./gitlab_timetracker -n 12`

## -h
```
Gitlab issue time tracking statistics helper using GraphQL

Usage: gitlab_timetracker [OPTIONS] <--project-id <PROJECT_ID>|--project-path <PROJECT_PATH>>

Options:
      --token <TOKEN>                The access token for the Gitlab instance [env: TOKEN=]
  -g, --gql-url <GQL_URL>            The Gitlab instance GraphQL URL [env: GQL_URL=] [default: https://gitlab.dit.htwk-leipzig.de/api/graphql]
  -i, --project-id <PROJECT_ID>      (faster) The numerical project ID, for example '2366' [env: PROJECT_ID=]
  -p, --project-path <PROJECT_PATH>  (slower) The project path as it appears in the project URL, for example "an-organisation/the-project" [env: PROJECT_PATH=]
  -h, --help                         Print help
  -V, --version                      Print version

Data Options:
  -d, --deduplicate        Merge multiple time bookings from one person for the same issue into one time
  -e, --export <file.csv>  Export data to basic CSV (respects other options)

Filter Options:
  -u, --username <USERNAME>    Filter by user
  -t, --tags <TAGS>            Filter by issue tag
      --tags-any               When multiple tags are passed, use logical OR instead of AND (any tag must be present instead of all)
  -m, --milestone <MILESTONE>  Filter by issue milestone
      --issue <ISSUE>          Filter for a single issue number
```