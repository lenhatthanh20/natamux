//! What the maker of a task reads when a stage will not get the task's model.

use natamux_core::stages::terminal_lane::stage_agent;
use natamux_proto::stages::schema::Step;
use natamux_proto::tasks::task::Task;
use natamux_stages::actions::run_by_agent;

use crate::agents::runner::task_model;
use crate::stages::picked_agent::DEFAULT_AGENT;

/// None when the task has no model, or every stage an agent works on gets it. `trusted`: a start
/// in an untrusted project leaves out the words of its stages, and so their `--model`.
pub fn model_note(task: &Task, steps: &[Step], trusted: bool) -> Option<String> {
    let model = task.model.as_deref()?;
    // The first agent to start becomes the task's, also when none is named yet.
    let usual = task.agent.as_deref().unwrap_or(DEFAULT_AGENT);
    let started = Task {
        agent: Some(usual.into()),
        ..task.clone()
    };
    let ignored: Vec<&str> = steps
        .iter()
        .flat_map(Step::stages)
        .filter(|stage| run_by_agent(stage))
        .filter(|stage| {
            let own = stage_agent(stage);
            let agent = own.agent.as_deref().unwrap_or(usual);
            let args = own.args.as_deref().filter(|_| trusted);
            task_model(&started, agent, args).is_none()
        })
        .map(|stage| stage.id.as_str())
        .collect();
    (!ignored.is_empty()).then(|| {
        format!(
            "The model {model} is not used in these stages: {}. A stage's own model or agent \
             wins, and some agents take no --model.",
            ignored.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    use natamux_proto::stages::schema::{Gate, Stage, StageKind};

    use super::*;

    fn stage(id: &str, agent: Option<&str>, args: Option<&str>) -> Step {
        let mut stage = Stage::new(id, StageKind::Agent, Gate::Auto);
        stage.agent = agent.map(String::from);
        stage.args = args.map(String::from);
        Step::Stage(stage)
    }

    fn task(agent: Option<&str>, model: Option<&str>) -> Task {
        Task {
            agent: agent.map(String::from),
            model: model.map(String::from),
            ..Task::default()
        }
    }

    fn steps() -> Vec<Step> {
        vec![
            stage("plan", None, Some("--verbose")),
            stage("implement", None, Some("--model fable")),
            stage("check", Some("codex"), None),
            Step::Stage(Stage::new("look", StageKind::Review, Gate::Manual)),
        ]
    }

    fn note(stages: &str) -> Option<String> {
        Some(format!(
            "The model opus is not used in these stages: {stages}. A stage's own model or agent \
             wins, and some agents take no --model."
        ))
    }

    #[test]
    fn names_the_stages_with_their_own_model_or_agent() {
        for agent in [Some("claude-code"), None] {
            let task = task(agent, Some("opus"));
            assert_eq!(
                model_note(&task, &steps(), true),
                note("implement, check"),
                "{agent:?}"
            );
        }
    }

    #[test]
    fn counts_no_stage_words_of_an_untrusted_project() {
        let task = task(Some("claude-code"), Some("opus"));
        assert_eq!(model_note(&task, &steps(), false), note("check"));
    }

    #[test]
    fn names_every_stage_of_an_agent_that_takes_no_model() {
        let steps = [stage("plan", None, None), stage("implement", None, None)];
        let task = task(Some("amp"), Some("opus"));
        assert_eq!(model_note(&task, &steps, true), note("plan, implement"));
    }

    #[test]
    fn says_nothing_when_every_stage_gets_the_model_or_there_is_none() {
        let plain = [stage("implement", None, None)];
        let with = task(Some("claude-code"), Some("opus"));
        assert_eq!(model_note(&with, &plain, true), None);
        assert_eq!(model_note(&task(None, None), &steps(), true), None);
    }
}
