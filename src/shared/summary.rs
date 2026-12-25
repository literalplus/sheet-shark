use std::collections::HashMap;

use serde::Serialize;
use time::{Date, Duration};

use crate::{
    config::{Config, ProjectConfig},
    persist::TimeEntry,
    shared::{
        BREAK_PROJECT_KEY,
        defrag::{self, DefragmentedEntry},
    },
};

#[derive(Serialize)]
pub struct ProjectSummary {
    pub config: Option<ProjectConfig>,
    pub ticket_sums: HashMap<String, Duration>,
    pub first_start: Option<String>,
}

impl ProjectSummary {
    pub fn display_name(&self) -> &str {
        self.config
            .as_ref()
            .map(|c| c.internal_name.as_str())
            .unwrap_or("❔")
    }
}

#[derive(Serialize, Debug, Clone)]
pub struct Break {
    pub start_time: String,
    pub duration_mins: u32,
}

#[derive(Serialize)]
pub struct TimesheetSummary {
    pub projects: HashMap<String, ProjectSummary>,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub breaks: Vec<Break>,
}

#[derive(Serialize)]
pub struct SummaryJson {
    #[serde(flatten)]
    pub summary: TimesheetSummary,
    pub defragmented: Vec<DefragmentedEntry>,
}

impl TimesheetSummary {
    pub fn new(entries: Vec<TimeEntry>, day: Date) -> Self {
        let config = Config::get_quick();
        let mut projects: HashMap<String, ProjectSummary> = HashMap::new();

        let mut start_time: Option<String> = None;
        let mut end_time: Option<String> = None;
        let mut breaks: Vec<Break> = Vec::new();

        for entry in entries.iter() {
            let duration = Duration::minutes(entry.duration_mins as i64);
            if duration.is_zero() {
                continue;
            }

            let project_key = &entry.project_key;
            let ticket = entry.ticket_key.as_deref().unwrap_or("-").to_string();

            // Track breaks
            if project_key == BREAK_PROJECT_KEY {
                breaks.push(Break {
                    start_time: entry.start_time.clone(),
                    duration_mins: entry.duration_mins as u32,
                });
                continue;
            }

            let project_summary = projects
                .entry(project_key.clone())
                .or_insert_with(|| Self::create_project_summary(project_key, &config, day));

            // Track the earliest start time for this project
            if let Some(current_first) = &project_summary.first_start {
                if &entry.start_time < current_first {
                    project_summary.first_start = Some(entry.start_time.clone());
                }
            } else {
                project_summary.first_start = Some(entry.start_time.clone());
            }

            let ticket_sum_key =
                if project_summary.config.as_ref().is_some_and(|config| {
                    config.mode == crate::config::ProjectMode::KeyCommaComment
                }) {
                    let comment =
                        if entry.description.starts_with('.') || entry.description.ends_with('.') {
                            String::new()
                        } else {
                            entry.description.clone()
                        };
                    if comment.is_empty() {
                        ticket
                    } else {
                        format!("{ticket}, {comment}")
                    }
                } else {
                    ticket
                };
            *project_summary
                .ticket_sums
                .entry(ticket_sum_key)
                .or_insert(Duration::ZERO) += duration;
        }

        // Calculate start and end times from non-zero duration entries
        let working_entries: Vec<_> = entries
            .iter()
            .filter(|entry| entry.duration_mins > 0)
            .collect();

        if !working_entries.is_empty() {
            // Find earliest start time
            start_time = working_entries
                .iter()
                .map(|entry| &entry.start_time)
                .min()
                .cloned();

            // Find latest end time (start_time + duration)
            end_time = working_entries
                .iter()
                .filter_map(|entry| {
                    // Parse start_time and add duration to get end_time
                    let start_parts: Vec<&str> = entry.start_time.split(':').collect();
                    if start_parts.len() == 2 {
                        if let (Ok(hours), Ok(minutes)) =
                            (start_parts[0].parse::<u32>(), start_parts[1].parse::<u32>())
                        {
                            let start_minutes = hours * 60 + minutes;
                            let end_minutes = start_minutes + entry.duration_mins as u32;
                            let end_hours = end_minutes / 60;
                            let end_mins = end_minutes % 60;
                            Some(format!("{end_hours:02}:{end_mins:02}"))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                })
                .max();
        }

        Self {
            projects,
            start_time,
            end_time,
            breaks,
        }
    }

    fn create_project_summary(project_key: &str, config: &Config, day: Date) -> ProjectSummary {
        let project_config = config.project_for_day(project_key, day);

        ProjectSummary {
            config: project_config,
            ticket_sums: HashMap::new(),
            first_start: None,
        }
    }

    pub fn calculate_total_duration(&self) -> Duration {
        self.projects
            .iter()
            .filter(|(project_key, _)| project_key != &BREAK_PROJECT_KEY)
            .flat_map(|(_, project_summary)| project_summary.ticket_sums.values())
            .sum()
    }

    pub fn calculate_break_duration(&self) -> Duration {
        self.breaks
            .iter()
            .map(|b| Duration::minutes(b.duration_mins as i64))
            .sum()
    }
}

impl SummaryJson {
    /// Creates a SummaryJson from entries, calculating both the summary and defragmented timeline
    pub fn from_entries(entries: Vec<TimeEntry>, day: Date) -> Self {
        let summary = TimesheetSummary::new(entries, day);
        let defragmented = defrag::calculate(&summary);

        Self {
            summary,
            defragmented,
        }
    }
}
