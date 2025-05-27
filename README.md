## Gitlab Time Tracker
 * doesn't really 'track' anything, should be called Time Exporter

## Usage
 * Compile the thing
 * Add Gitlab Personal Access Token `TOKEN=` to .env (see example), or as actual env var, or as argument if you must
    * technically optional but not for HTWK gitlab
 * Define `PROJECT_PATH=` (see example or `-h`)
 * `./gitlab_timetracker -h` (or `cargo run -- -h`) for usage

## Examples
 * List all time bookings

 `./gitlab_timetracker`
 * List all for a single Gitlab user ID, merge (--deduplicate) multiple bookings for the same issue

 `./gitlab_timetracker -u vorname.nachname -d`
 * List all issues that have `milestone` AND (`tag1` OR `tag2`) and export to CSV

 `./gitlab_timetracker -m milestone -t Sprint\ 1 -t Sprint\ 2 -e data.csv`

## -h
```
Gitlab issue time tracking statistics helper using GraphQL

Usage: gitlab_timetracker [OPTIONS] --project-path <PROJECT_PATH>

Options:
      --token <TOKEN>                The access token for the Gitlab instance [env: TOKEN=glpat-Sdyx-FcJ7j2YymYpNHaT]
  -g, --gql-url <GQL_URL>            The Gitlab instance GraphQL URL [env: GQL_URL=] [default: https://gitlab.dit.htwk-leipzig.de/api/graphql]
  -p, --project-path <PROJECT_PATH>  The project path as it appears in the project URL, for example "an-organisation/the-project" [env:
                                     PROJECT_PATH=projekt2025-k-proaktive-services-mit-mein.kiel/mein-kiel-proaktiv]
  -u, --username <USERNAME>          Only show booked times for the given username
  -d, --deduplicate                  Combine multiple time bookings from one person for the same issue into one time
  -e, --export <file.csv>            Export data to basic CSV (respects other options)
  -t, --tag <TAG>                    Filter by issue tag
  -m, --milestone <MILESTONE>        Filter by issue milestone
  -h, --help                         Print help
  -V, --version                      Print version
```