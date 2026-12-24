mod agent_stage;

use std::time::Duration;

use agent_stage::{AgentStage, LIMITS_NO_TURN_REACHES, drafts_told_in, message, rest_of_the_turn};
use artel_agents::{AgentRouter, Casting, RouterError, SessionLimits, SessionSetup};
use artel_core::settings::SharedSettings;
use artel_proto::EventKind;

const AGENTS_WITHOUT_A_SCENARIO_AND_ROLES: &str = r#"
[agents.missing]
kind = "acp"
command = ["/nonexistent/agent-program"]

[agents.remote-model]
kind = "model"
endpoint = "http://localhost:1/v1"

[roles]
implement = ["missing", "refusing", "working", "spare"]
review = { candidates = ["working", "spare"], not_same_as = "implement" }
check = { candidates = ["refusing", "working", "spare"], not_same_as = "implement" }
triage = ["remote-model", "working"]
"#;

fn settings_of(stage: &AgentStage) -> SharedSettings {
    stage.settings(&format!(
        "{}{}{}{AGENTS_WITHOUT_A_SCENARIO_AND_ROLES}",
        stage.description_of("refusing", "unknown_action"),
        stage.description_of("working", "single_turn"),
        stage.description_of("spare", "single_turn"),
    ))
}

fn names_of_candidates(router: &AgentRouter<'_>, role: &str, casting: &Casting) -> Vec<String> {
    router
        .candidates(role, casting)
        .unwrap()
        .into_iter()
        .map(|candidate| candidate.name().to_owned())
        .collect()
}

fn casting_with_implement_played_by(agent: &str) -> Casting {
    Casting {
        agents_of_roles: [("implement".to_owned(), agent.to_owned())].into(),
        ..Casting::default()
    }
}

#[test]
fn candidates_of_a_role_come_in_the_order_of_the_settings() {
    let stage = AgentStage::new();
    let settings = settings_of(&stage);
    let router = AgentRouter::new(settings.roles());

    let candidates = names_of_candidates(&router, "implement", &Casting::default());

    assert_eq!(candidates, ["missing", "refusing", "working", "spare"]);
}

#[tokio::test]
async fn a_candidate_that_did_not_start_is_rejected_and_the_next_one_is_engaged() {
    let stage = AgentStage::new();
    let settings = settings_of(&stage);
    let router = AgentRouter::new(settings.roles());

    let mut engagement = router
        .engage("implement", &Casting::default(), async |agent| {
            stage.launch(agent).await
        })
        .await
        .unwrap_or_else(|failure| panic!("no agent was engaged: {failure:?}"));
    engagement.engaged.prompt(1, "Answer").unwrap();
    let turn = rest_of_the_turn(&mut engagement.engaged).await;

    let rejected_agents: Vec<(Option<String>, EventKind)> = engagement
        .rejections
        .iter()
        .map(|rejection| {
            let draft = rejection.draft();
            (draft.occurrence.agent, draft.occurrence.kind)
        })
        .collect();
    let reasons: Vec<&str> = engagement
        .rejections
        .iter()
        .map(|rejection| rejection.reason.as_str())
        .collect();
    assert_eq!(engagement.agent.name(), "working");
    assert_eq!(
        rejected_agents,
        [
            (
                Some("missing".to_owned()),
                EventKind::AgentRejected {
                    reason: reasons[0].to_owned()
                }
            ),
            (
                Some("refusing".to_owned()),
                EventKind::AgentRejected {
                    reason: reasons[1].to_owned()
                }
            ),
        ]
    );
    assert!(
        reasons[0].contains("/nonexistent/agent-program"),
        "unexpected reason: {}",
        reasons[0]
    );
    assert!(
        !reasons[1].contains("teleport"),
        "the reason repeats what the agent printed: {}",
        reasons[1]
    );
    let printed_by_agents: Vec<Option<String>> = engagement
        .rejections
        .iter()
        .map(|rejection| rejection.draft().body)
        .collect();
    let [None, Some(printed_by_the_refusing)] = &printed_by_agents[..] else {
        panic!("only the agent that started could print: {printed_by_agents:?}");
    };
    assert!(
        printed_by_the_refusing.contains("teleport"),
        "unexpected output: {printed_by_the_refusing}"
    );
    assert_eq!(drafts_told_in(&turn), vec![message(1, "The only turn")]);
}

#[tokio::test]
async fn a_candidate_that_stays_silent_while_opening_gives_way_to_the_next_one() {
    let stage = AgentStage::new();
    let settings = stage.settings(&format!(
        "{}{}",
        stage.description_of("working", "single_turn"),
        r#"
[agents.silent]
kind = "acp"
command = ["sleep", "600"]
env = ["PATH"]

[roles]
implement = ["silent", "working"]
"#
    ));
    let router = AgentRouter::new(settings.roles());
    let setup = SessionSetup {
        limits: SessionLimits {
            opening: Duration::from_secs(3),
            ..LIMITS_NO_TURN_REACHES
        },
        ..stage.setup()
    };

    let engagement = router
        .engage("implement", &Casting::default(), async |agent| {
            Ok(stage.try_to_open(agent, setup.clone()).await?)
        })
        .await
        .unwrap_or_else(|failure| panic!("no agent was engaged: {failure:?}"));

    let [rejection] = &engagement.rejections[..] else {
        panic!("one candidate was silent: {:?}", engagement.rejections);
    };
    assert_eq!(engagement.agent.name(), "working");
    assert_eq!(rejection.agent, "silent");
    assert!(
        rejection.reason.contains("was not open within 3s"),
        "unexpected reason: {}",
        rejection.reason
    );
}

#[tokio::test]
async fn a_role_does_not_take_the_agent_of_the_role_it_must_differ_from() {
    let stage = AgentStage::new();
    let settings = settings_of(&stage);
    let router = AgentRouter::new(settings.roles());
    let casting = casting_with_implement_played_by("working");

    let candidates_while_implement_is_vacant =
        names_of_candidates(&router, "review", &Casting::default());
    let engagement = router
        .engage("review", &casting, async |agent| stage.launch(agent).await)
        .await
        .unwrap_or_else(|failure| panic!("no agent was engaged: {failure:?}"));

    assert_eq!(candidates_while_implement_is_vacant, ["working", "spare"]);
    assert_eq!(names_of_candidates(&router, "review", &casting), ["spare"]);
    assert_eq!(engagement.agent.name(), "spare");
    assert!(engagement.rejections.is_empty());
}

#[tokio::test]
async fn inside_a_step_only_its_agent_is_tried() {
    let stage = AgentStage::new();
    let settings = settings_of(&stage);
    let router = AgentRouter::new(settings.roles());
    let casting = Casting {
        agent_of_the_step: Some("refusing".to_owned()),
        ..Casting::default()
    };
    let mut launched = Vec::new();

    let outcome = router
        .engage("implement", &casting, async |agent| {
            launched.push(agent.name().to_owned());
            stage.launch(agent).await
        })
        .await;

    let Err(RouterError::NoAgentEngaged { role, rejections }) = outcome else {
        panic!("an agent was engaged in place of the agent of the step");
    };
    assert_eq!(role, "implement");
    assert_eq!(launched, ["refusing"]);
    assert_eq!(
        rejections
            .iter()
            .map(|rejection| rejection.agent.as_str())
            .collect::<Vec<_>>(),
        ["refusing"]
    );
}

#[test]
fn refused_agents_are_passed_over_beside_the_agent_of_the_other_role() {
    let stage = AgentStage::new();
    let settings = settings_of(&stage);
    let router = AgentRouter::new(settings.roles());
    let casting = Casting {
        refused_agents: vec!["refusing".to_owned()],
        ..casting_with_implement_played_by("working")
    };

    let candidates = names_of_candidates(&router, "check", &casting);

    assert_eq!(candidates, ["spare"]);
}

#[test]
fn agent_of_the_step_is_kept_whoever_was_refused_but_not_beside_itself_in_the_other_role() {
    let stage = AgentStage::new();
    let settings = settings_of(&stage);
    let router = AgentRouter::new(settings.roles());
    let casting_of_a_begun_step = |agent_of_implement| Casting {
        agent_of_the_step: Some("working".to_owned()),
        refused_agents: vec!["refusing".to_owned(), "working".to_owned()],
        ..casting_with_implement_played_by(agent_of_implement)
    };

    let kept = names_of_candidates(&router, "check", &casting_of_a_begun_step("spare"));
    let taken_by_the_other_role =
        names_of_candidates(&router, "check", &casting_of_a_begun_step("working"));

    assert_eq!(kept, ["working"]);
    assert_eq!(taken_by_the_other_role, Vec::<String>::new());
}

#[test]
fn agent_of_the_step_that_left_the_role_does_not_hold_the_step() {
    let stage = AgentStage::new();
    let settings = settings_of(&stage);
    let router = AgentRouter::new(settings.roles());
    let casting = Casting {
        agent_of_the_step: Some("missing".to_owned()),
        refused_agents: vec!["refusing".to_owned()],
        ..Casting::default()
    };

    let candidates = names_of_candidates(&router, "check", &casting);

    assert_eq!(candidates, ["working", "spare"]);
}

#[tokio::test]
async fn a_candidate_of_kind_model_is_rejected_without_a_launch() {
    let stage = AgentStage::new();
    let settings = settings_of(&stage);
    let router = AgentRouter::new(settings.roles());
    let mut launched = Vec::new();

    let engagement = router
        .engage("triage", &Casting::default(), async |agent| {
            launched.push(agent.name().to_owned());
            stage.launch(agent).await
        })
        .await
        .unwrap_or_else(|failure| panic!("no agent was engaged: {failure:?}"));

    assert_eq!(launched, ["working"]);
    assert_eq!(engagement.agent.name(), "working");
    assert_eq!(
        engagement
            .rejections
            .iter()
            .map(|rejection| (rejection.agent.as_str(), rejection.reason.as_str()))
            .collect::<Vec<_>>(),
        [(
            "remote-model",
            "an agent of kind `model` does not run a step"
        )]
    );
}

#[test]
fn a_role_that_is_not_declared_has_no_candidates() {
    let stage = AgentStage::new();
    let settings = settings_of(&stage);
    let router = AgentRouter::new(settings.roles());

    let outcome = router.candidates("deploy", &Casting::default());

    assert!(
        matches!(&outcome, Err(RouterError::UnknownRole { role }) if role == "deploy"),
        "unexpected outcome: {outcome:?}"
    );
}
