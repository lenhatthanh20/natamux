use super::*;
use crate::agents::agent_choices::{AGENT_CHOICES, agent_icon_path};

fn repo(id: &str, name: &str) -> Repo {
    Repo {
        id: id.to_owned(),
        name: name.to_owned(),
        path: format!("/work/{name}"),
        worktrees_dir: None,
    }
}

#[test]
fn project_line_is_none_without_a_project() {
    assert_eq!(project_line(&[]), None);
}

#[test]
fn project_line_names_one_project() {
    assert_eq!(
        project_line(&[repo("r1", "web")]).as_deref(),
        Some("web is ready.")
    );
}

#[test]
fn project_line_counts_the_others() {
    let repos = [repo("r1", "web"), repo("r2", "api"), repo("r3", "cli")];
    assert_eq!(
        project_line(&repos).as_deref(),
        Some("web and 2 more are ready.")
    );
}

#[test]
fn settings_target_is_the_first_id() {
    assert_eq!(
        settings_target(&[repo("r1", "web"), repo("r2", "api")]),
        Some("r1")
    );
    assert_eq!(settings_target(&[]), None);
}

#[test]
fn welcome_agents_are_the_first_agent_choices_with_icons() {
    // The first agents of the list, the ones with hooks.
    for (id, choice) in WELCOME_AGENTS.iter().zip(AGENT_CHOICES.iter()) {
        assert_eq!(*id, choice.id);
        for light in [false, true] {
            assert!(
                agent_icon_path(Some(id), light).is_some(),
                "{id} has no icon"
            );
        }
    }
}

#[test]
fn texts_are_as_specified() {
    assert_eq!(added_text("web"), "Added web.");
    assert_eq!(NO_PROJECT_TIP, "Add a project first");
    assert_eq!(
        SUBTITLE,
        "Run coding agents side by side. Three steps to start."
    );
    assert_eq!(
        SIGN_IN_BODY,
        "Natamux runs your agents in its terminals. Open any terminal, start the agent you use \
         and sign in once, as it asks. Supported agents:"
    );
    assert_eq!(AGENTS_DOCS_LINK, "How to sign in to each agent");
    assert_eq!(AGENTS_DOCS_URL, "https://natamux.dev/docs/agents/");
    assert!(crate::app::links::is_safe_link(AGENTS_DOCS_URL));
}
